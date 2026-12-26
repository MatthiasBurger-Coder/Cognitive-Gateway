"""Opt-in loopback Ollama smoke test using only a disposable synthetic checkout."""
import argparse
from contextlib import chdir
import http.client
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import sys
import tempfile
import threading

from test_edit_consultation import ROOT, TARGET, fixture, write

sys.path.insert(0, str(ROOT / "scripts"))
import guarded_edit as guard


class CodexTrial(BaseHTTPRequestHandler):
    """Test-only Responses to Ollama conversion for one freeform patch."""
    def log_message(self, *_):
        pass

    def do_POST(self):
        if self.path != "/v1/responses":
            return self.send_error(404)
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = []
        for item in request["input"]:
            if item["type"] == "additional_tools":
                continue
            if item["type"] == "message":
                content = "\n".join(part["text"] for part in item["content"])
                role = item["role"]
                messages.append(dict(role="system" if role == "developer" else role, content=content))
            elif item["type"] == "custom_tool_call":
                messages.append(dict(role="assistant", content=item["input"]))
            elif item["type"] == "custom_tool_call_output":
                messages.append(dict(role="tool", content=str(item["output"])))
            else:
                return self.send_error(400)
        fields = {key: {"type": "string"} for key in ("path", "old", "new")}
        fn = dict(name="apply_patch", description="Replace one line, excluding newlines.",
                  parameters=dict(type="object", properties=fields, required=list(fields)))
        data = dict(model="qwen3:1.7b", messages=messages, stream=False, think=False,
                    options=dict(temperature=0, num_predict=512), tools=[dict(type="function", function=fn)])
        conn = http.client.HTTPConnection("127.0.0.1", self.server.port, timeout=80)
        try:
            conn.request("POST", "/api/chat", json.dumps(data), {"Content-Type": "application/json"})
            response = conn.getresponse()
            result = json.loads(response.read(1048576))
        finally:
            conn.close()
        if response.status != 200 or result.get("done_reason") != "stop":
            return self.send_error(502)
        reply = result["message"]
        if reply.get("tool_calls"):
            call, = reply["tool_calls"]
            fn = call["function"]
            args = fn["arguments"]
            if (fn["name"] != "apply_patch" or set(args) != set(fields)
                    or any(type(v) is not str or v.splitlines() != [v] for v in args.values())):
                return self.send_error(502)
            command = ("*** Begin Patch\n*** Update File: {path}\n@@\n-{old}\n+{new}\n*** End Patch").format(**args)
            wire = guard.encode_solver("codex", fn["name"], {"command": command})
        else:
            wire = guard.encode_solver("codex", None, reply["content"])
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(wire)))
        self.end_headers()
        self.wfile.write(wire)


def trial(client, base, port):
    root, profile = fixture(base, client)
    profile.update(port=port, cli=os.environ["CG_" + client.upper() + "_CLI"], model="qwen3:1.7b",
                   excerpts=[dict(target=TARGET, first=1, last=1)])
    prompt = f"Use the edit tool exactly once with path {TARGET}, oldText before and newText after."
    if client == "codex":
        models = json.loads((Path.home() / ".codex/models_cache.json").read_bytes())["models"]
        profile["model"] = next(m["slug"] for m in models if m.get("apply_patch_tool_type") == "freeform"
                                and m.get("shell_type") == "unified_exec")
        prompt = f"Use apply_patch exactly once with path {TARGET}, old before and new after."
    config = base / "profile.json"
    write(config, profile)

    def review(diff):
        return ((root / TARGET).read_bytes() == b"before\n" and
                diff == f"--- a/{TARGET}\n+++ b/{TARGET}\n@@ -1 +1 @@\n-before\n+after\n")

    with chdir(root):
        applied = guard.run(config, "/no_think " + prompt + " Do not read files. After success reply Done.", review)
        if not applied or (root / TARGET).read_bytes() != b"after\n":
            raise ValueError("No matching edit")
    print(client, "qwen3:1.7b verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("client", choices=["pi", "codex"])
    parser.add_argument("port", type=int)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as name:
        if args.client == "pi":
            trial(args.client, Path(name), args.port)
        else:
            with HTTPServer(("127.0.0.1", 0), CodexTrial) as server:
                server.port = args.port
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    trial(args.client, Path(name), server.server_port)
                finally:
                    server.shutdown()
                    thread.join()
