"""Lets a coding agent talk to any provider LiteLLM supports: serves the
Messages and Responses APIs on 127.0.0.1 and translates.

Reads one JSON line from stdin:
  routes  what to serve, each with
            model             the model's name, or * for all that no other names
            provider, params  LiteLLM's provider name and extra settings for it
            upstream          endpoint, or null for LiteLLM's own
            key               the provider's API key
  token   what callers must present as their API key
  parent  process to end with; null to end when stdin closes
Prints the port once it accepts requests.
"""

import json
import os
import socket
import sys
import tempfile
import threading
import time


def exit_with(parent):
    if parent is None:
        sys.stdin.read()
    else:
        while os.getppid() == parent:
            time.sleep(0.5)
    os._exit(0)


def config(routes):
    """The proxy's settings, without any secret in them."""
    models = []
    for i, route in enumerate(routes):
        name = route["model"]
        params = {
            **route["params"],
            "model": f"{route['provider']}/{name}",
            "api_key": f"os.environ/ANYMODEL_KEY_{i}",
            "max_retries": 0,
        }
        if route["upstream"]:
            params["api_base"] = route["upstream"]
        models.append({"model_name": name, "litellm_params": params})
    return {
        "model_list": models,
        "general_settings": {"master_key": "os.environ/LITELLM_MASTER_KEY"},
        "litellm_settings": {"drop_params": True},
        # The agent retries by itself.
        "router_settings": {"num_retries": 0},
    }


def stop_when_out_of_credit(app):
    """Agents retry a 429 for minutes. When the credit is used up that
    never helps, so such an answer goes out as 402, which they report at once."""

    async def wrapped(scope, receive, send):
        held = None

        async def forward(message):
            nonlocal held
            if message["type"] == "http.response.start" and message["status"] == 429:
                held = message
                return
            if held:
                body = message.get("body", b"")
                if b"credit_balance_exhausted" in body or b"insufficient_quota" in body:
                    held["status"] = 402
                await send(held)
                held = None
            await send(message)

        await app(scope, receive, forward)

    return wrapped


def main():
    given = json.loads(sys.stdin.readline())
    threading.Thread(target=exit_with, args=(given["parent"],), daemon=True).start()

    # The proxy takes its settings from a file only; JSON is YAML too.
    settings = tempfile.NamedTemporaryFile("w", suffix=".yaml", delete=False)
    with settings:
        json.dump(config(given["routes"]), settings)
    # Secrets arrive on stdin so that they show up in neither `ps` nor a file.
    os.environ.update(
        {f"ANYMODEL_KEY_{i}": r["key"] for i, r in enumerate(given["routes"])},
        LITELLM_MASTER_KEY=given["token"],
        CONFIG_FILE_PATH=settings.name,
        LITELLM_MODE="PRODUCTION",  # do not read a .env file
        LITELLM_LOCAL_MODEL_COST_MAP="True",  # do not fetch the price list
        LITELLM_LOG="ERROR",
        DISABLE_ADMIN_UI="True",
        NO_DOCS="True",
        NO_REDOC="True",
    )
    # LiteLLM may print to stdout; keep the real one for the port alone.
    port_out = os.fdopen(os.dup(1), "w")
    os.dup2(2, 1)

    import uvicorn
    from litellm.proxy.proxy_server import app

    listener = socket.create_server(("127.0.0.1", 0))

    class Server(uvicorn.Server):
        async def startup(self, sockets=None):
            await super().startup(sockets)
            os.unlink(settings.name)
            if self.started:
                print(listener.getsockname()[1], file=port_out, flush=True)
                port_out.close()

    Server(
        uvicorn.Config(
            stop_when_out_of_credit(app), log_level="error", access_log=False
        )
    ).run([listener])


main()
