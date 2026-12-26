"""Inside the private Linux namespaces. No repository or provider credential access."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

HOME = Path("/home/client")
HOOK = "/usr/bin/python3 -IB /cg/edit_client.py codex"


def exchange(kind, data):
    with socket.socket(socket.AF_UNIX) as channel:
        channel.settimeout(120)
        channel.connect("/cg/gate")
        channel.sendall(kind + data)
        channel.shutdown(socket.SHUT_WR)
        with channel.makefile("rb") as stream:
            reply = stream.read(8388609)
        if not reply.startswith(b"+") or len(reply) > 8388608:
            raise ValueError("Host refused request")
        return reply[1:]


class Relay(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        try:
            length = int(self.headers["Content-Length"])
            if self.path != self.server.route or not 0 < length <= 4194304:
                raise ValueError
            result = exchange(b"S", self.rfile.read(length))
        except (ValueError, KeyError, TypeError, OSError):
            self.send_error(403)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(result)))
        self.end_headers()
        self.wfile.write(result)


def trust_managed_hooks():
    # Only the two generated entries in this empty, disposable CODEX_HOME.
    frames = [{"id": 1, "method": "initialize", "params": {
        "clientInfo": {"name": "cg_edit", "version": "1"}, "capabilities": {"experimentalApi": True}}},
        {"method": "initialized"}, {"id": 2, "method": "hooks/list", "params": {"cwds": ["/work"]}}]
    with subprocess.Popen(["/cli", "app-server"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as server:
        try:
            for frame in frames:
                print(json.dumps(frame), file=server.stdin, flush=True)
                if "id" in frame:
                    reply = next(msg for msg in map(json.loads, server.stdout) if msg.get("id") == frame["id"])
            item, = reply["result"]["data"]
        finally:
            server.terminate()
    hooks = item["hooks"]
    if len(hooks) != 2 or {h["eventName"] for h in hooks} != {"userPromptSubmit", "preToolUse"}:
        raise ValueError("Unexpected hooks")
    with (HOME / "config.toml").open("a") as out:
        for hook in hooks:
            if hook["command"] != HOOK or hook["sourcePath"] != str(HOME / "hooks.json"):
                raise ValueError("Unexpected hook origin")
            print(f'[hooks.state.{json.dumps(hook["key"])}]', file=out)
            print(f'trusted_hash = {json.dumps(hook["currentHash"])}\nenabled = true', file=out)


def configure(client, model, url):
    if client == "pi":
        provider = dict(baseUrl=url, api="openai-completions", apiKey="local",
                        models=[dict(id=model, name=model)])
        (HOME / "models.json").write_text(json.dumps(dict(providers=dict(local=provider))))
        (HOME / "settings.json").write_text(json.dumps(dict(defaultProvider="local", defaultModel=model)))
        os.environ.update(PI_OFFLINE="1", PI_CODING_AGENT_DIR=str(HOME),
                          CG_EDIT_BRIDGE="/cg/edit_client.py", CG_EDIT_PROFILE="/cg/managed")
        return
    os.environ["CODEX_HOME"] = str(HOME)
    (HOME / "config.toml").write_text(f"""
model_provider = "guarded"
model = {json.dumps(model)}
model_catalog_json = "/cg/models.json"
approval_policy = "never"
[sandbox_workspace_write]
exclude_slash_tmp = true
[features]
plugins = false
[analytics]
enabled = false
[model_providers.guarded]
name = "guarded"
base_url = "{url}"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
[projects."/work"]
trust_level = "trusted"
""")
    hooks = {name: [dict(hooks=[dict(type="command", command=HOOK, timeout=6)])]
             for name in ("PreToolUse", "UserPromptSubmit")}
    (HOME / "hooks.json").write_text(json.dumps(dict(hooks=hooks)))
    trust_managed_hooks()


def client_command(client):
    if client == "pi":
        return ["/usr/bin/node", "/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js",
                "--no-session", "--no-extensions", "--no-mcp", "--no-skills",
                "--no-prompt-templates", "--no-themes", "--no-context-files",
                "--tools", "edit,write", "-e", "/cg/cg-edit.ts", "-p"]
    if client != "codex":
        raise ValueError("Unsupported client")
    return ["/cli", "exec", "--ephemeral", "--skip-git-repo-check", "--sandbox", "workspace-write"]


def run(client):
    request = json.load(sys.stdin)
    with HTTPServer(("127.0.0.1", 0), Relay) as relay:
        relay.route = "/v1/responses" if client == "codex" else "/v1/chat/completions"
        cmd = client_command(client)
        configure(client, request["model"], f"http://127.0.0.1:{relay.server_port}/v1")
        threading.Thread(target=relay.serve_forever, daemon=True).start()
        # Both CLIs support piped prompts. Keep user data out of the argument vector.
        return subprocess.run(cmd, input=request["prompt"].encode("utf-8")).returncode


if __name__ == "__main__":
    if sys.argv[1] == "run":
        sys.exit(run(sys.argv[2]))
    try:
        sys.stdout.buffer.write(exchange(b"H", sys.stdin.buffer.read(1048577)))
    except (OSError, ValueError):
        print("CG host stopped this turn.", file=sys.stderr)
        sys.exit(2)
