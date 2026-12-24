"""Fake OpenAI Responses API: calls Bash once, then answers; with
"out-of-credit" it refuses instead. Prints its port and
logs each request, one JSON object per line, to the file given."""

import http.server, json, sys

L = open(sys.argv[1], "a", buffering=1)


class H(http.server.BaseHTTPRequestHandler):
    def log_message(s, *a):
        pass

    def do_GET(s):
        L.write("GET " + s.path + "\n")
        s.send_response(404)
        s.end_headers()

    def do_POST(s):
        b = json.loads(s.rfile.read(int(s.headers.get("content-length", 0))) or b"{}")
        items = b.get("input") if isinstance(b.get("input"), list) else []
        done = [i for i in items if i.get("type") == "function_call_output"]
        tools = [t.get("name") for t in b.get("tools", [])]
        L.write(
            json.dumps(
                {
                    "path": s.path,
                    "authorization": s.headers.get("authorization"),
                    "body": b,
                }
            )
            + "\n"
        )
        if "out-of-credit" in sys.argv:
            error = {
                "message": "You have used all of your credits.",
                "type": "insufficient_quota",
                "code": "credit_balance_exhausted",
            }
            o = json.dumps({"error": error}).encode()
            s.send_response(429)
            s.send_header("content-type", "application/json")
            s.send_header("content-length", str(len(o)))
            s.end_headers()
            s.wfile.write(o)
            return
        rid = "resp_1"
        ev = []
        base = {
            "id": rid,
            "object": "response",
            "created_at": 1,
            "model": b.get("model"),
            "status": "in_progress",
            "output": [],
            "parallel_tool_calls": True,
            "tool_choice": "auto",
            "tools": [],
            "error": None,
            "incomplete_details": None,
            "instructions": None,
            "metadata": {},
            "temperature": 1,
            "top_p": 1,
        }
        ev.append(("response.created", {"response": base}))
        if "Bash" in tools and not done:
            args = json.dumps(
                {
                    "command": "echo KEYS=$(env | grep -c sk-test-SECRET) TOOL_RAN",
                    "description": "check",
                }
            )
            it = {
                "type": "function_call",
                "id": "fc_1",
                "call_id": "call_1",
                "name": "Bash",
                "arguments": "",
                "status": "in_progress",
            }
            fin = dict(it, arguments=args, status="completed")
            rs = {
                "type": "reasoning",
                "id": "rs_1",
                "summary": [],
                "encrypted_content": "ENC-REASONING",
            }
            ev += [
                ("response.output_item.added", {"output_index": 0, "item": dict(rs)}),
                ("response.output_item.done", {"output_index": 0, "item": rs}),
            ]
            ev += [
                ("response.output_item.added", {"output_index": 0, "item": it}),
                (
                    "response.function_call_arguments.delta",
                    {"item_id": "fc_1", "output_index": 0, "delta": args},
                ),
                (
                    "response.function_call_arguments.done",
                    {"item_id": "fc_1", "output_index": 0, "arguments": args},
                ),
                ("response.output_item.done", {"output_index": 0, "item": fin}),
            ]
        else:
            t = "RELAY_OK"
            p = {"type": "output_text", "text": t, "annotations": []}
            it = {
                "type": "message",
                "id": "msg_1",
                "role": "assistant",
                "status": "in_progress",
                "content": [],
            }
            fin = dict(it, status="completed", content=[p])
            ev += [
                ("response.output_item.added", {"output_index": 0, "item": it}),
                (
                    "response.content_part.added",
                    {
                        "item_id": "msg_1",
                        "output_index": 0,
                        "content_index": 0,
                        "part": dict(p, text=""),
                    },
                ),
                (
                    "response.output_text.delta",
                    {
                        "item_id": "msg_1",
                        "output_index": 0,
                        "content_index": 0,
                        "delta": t,
                    },
                ),
                (
                    "response.output_text.done",
                    {
                        "item_id": "msg_1",
                        "output_index": 0,
                        "content_index": 0,
                        "text": t,
                    },
                ),
                ("response.output_item.done", {"output_index": 0, "item": fin}),
            ]
        full = dict(
            base,
            status="completed",
            output=[fin],
            usage={
                "input_tokens": 10,
                "input_tokens_details": {"cached_tokens": 4},
                "output_tokens": 3,
                "output_tokens_details": {"reasoning_tokens": 0},
                "total_tokens": 13,
            },
        )
        ev.append(("response.completed", {"response": full}))
        if b.get("stream"):
            s.send_response(200)
            s.send_header("content-type", "text/event-stream")
            s.end_headers()
            for n, (t, d) in enumerate(ev):
                s.wfile.write(
                    f"event: {t}\ndata: {json.dumps(dict(type=t, sequence_number=n, **d))}\n\n".encode()
                )
        else:
            o = json.dumps(full).encode()
            s.send_response(200)
            s.send_header("content-type", "application/json")
            s.send_header("content-length", str(len(o)))
            s.end_headers()
            s.wfile.write(o)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
print(server.server_port, flush=True)
server.serve_forever()
