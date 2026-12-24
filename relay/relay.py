"""Translates Claude Code's Messages requests into OpenAI Responses requests.

Started by cc-anymodel as a child of the process that becomes `claude`. Reads
one JSON line from stdin (upstream, key, token, parent), prints the port once it
accepts requests, and exits when that parent is gone, however it ended.
"""

import json
import os
import socket
import sys
import threading
import time


def exit_with(parent):
    while os.getppid() == parent:
        time.sleep(0.5)
    os._exit(0)


def stop_when_out_of_credit(app):
    """Claude Code retries a 429 for minutes. When the credit is used up that
    never helps, so such an answer goes out as 402, which it reports at once."""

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

    # Secrets arrive on stdin so that they show up in neither `ps` nor a file.
    os.environ.update(
        CC_ANYMODEL_KEY=given["key"],
        CC_ANYMODEL_UPSTREAM=given["upstream"],
        LITELLM_MASTER_KEY=given["token"],
        CONFIG_FILE_PATH=os.path.join(
            os.path.dirname(os.path.abspath(__file__)), "config.yaml"
        ),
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
            if self.started:
                print(listener.getsockname()[1], file=port_out, flush=True)
                port_out.close()

    Server(
        uvicorn.Config(
            stop_when_out_of_credit(app), log_level="error", access_log=False
        )
    ).run([listener])


main()
