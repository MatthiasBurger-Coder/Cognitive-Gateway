"""Exercise installed edit callbacks with fixed loopback replies and disposable files."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import uuid


PI_EXTENSION = """
import fs from 'node:fs';
export default function(pi) {
  pi.on('tool_call', event => {
    const before = fs.readFileSync('target.txt', 'utf8');
    fs.appendFileSync('events', JSON.stringify([event.toolName, before]) + '\\n');
    if (fs.existsSync('deny')) return {block: true, reason: 'ordering probe'};
  });
}
"""

CODEX_HOOK = """
import json, sys
from pathlib import Path
event = json.load(sys.stdin)
with open('events', 'a') as log:
    print(json.dumps([event['tool_name'], Path('target.txt').read_text()]), file=log)
if Path('deny').exists():
    print('ordering probe', file=sys.stderr)
    sys.exit(2)
"""


def configure(client, binary, root, url, enabled):
    if client == "pi":
        provider = dict(baseUrl=url, api="openai-completions", apiKey="fixture",
                        models=[dict(id="fixture", name="fixture")])
        (root / "models.json").write_text(json.dumps(dict(providers=dict(local=provider))))
        (root / "probe.ts").write_text(PI_EXTENSION)
        return [binary, "--no-session", "--no-extensions", "--no-mcp", "--no-skills",
                "--no-prompt-templates", "--no-themes", "--no-context-files",
                "--provider", "local", "--model", "fixture", "--tools", "edit,write,bash",
                *(["-e", str(root / "probe.ts")] if enabled else []), "-p", "Probe"]
    catalog = json.loads((Path.home() / ".codex/models_cache.json").read_bytes())
    model = next((m for m in catalog["models"]
                  if m.get("apply_patch_tool_type") == "freeform"
                  and m.get("shell_type") == "unified_exec"), None)
    if not model:
        raise SystemExit("Codex needs a cached freeform patch and unified exec model")
    (root / "models.json").write_text(json.dumps(dict(models=[model])))
    (root / "config.toml").write_text(f"""
model_provider = "fixture"
model = "{model['slug']}"
model_catalog_json = "{root.as_posix()}/models.json"
approval_policy = "never"
[features]
plugins = false
[analytics]
enabled = false
[windows]
sandbox = "unelevated"
[model_providers.fixture]
name = "fixture"
base_url = "{url}"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
[projects.{json.dumps(str(root.parent / "work"))}]
trust_level = "trusted"
""")
    if enabled:
        (root / "probe.py").write_text(CODEX_HOOK)
        command = f'python -I "{root.as_posix()}/probe.py"'
        hook = dict(type="command", command=command)
        (root / "hooks.json").write_text(json.dumps(
            dict(hooks=dict(PreToolUse=[dict(hooks=[hook])]))))
    return [binary, "exec", "--ephemeral", "--skip-git-repo-check",
            "--sandbox", "workspace-write", *(["--dangerously-bypass-hook-trust"] if enabled else []), "Probe"]


def replies(client, tool, index):
    call = f"call_{index}"
    if client == "pi":
        args = {
            "write": dict(path="target.txt", content="after\n"),
            "edit": dict(path="target.txt", oldText="before", newText="after"),
            "bash": dict(command="echo after > target.txt"),
        }
        delta = dict(role="assistant", content="Done")
        if tool:
            func = dict(name=tool, arguments=json.dumps(args[tool]))
            delta = dict(role="assistant", tool_calls=[
                dict(index=0, id=call, type="function", function=func)])
        yield dict(id=call, choices=[dict(index=0, delta=delta,
                                         finish_reason="tool_calls" if tool else "stop")])
        return
    if tool == "apply_patch":
        patch = "*** Begin Patch\n*** Update File: target.txt\n@@\n-before\n+after\n*** End Patch"
        item = dict(type="custom_tool_call", name=tool, call_id=call, input=patch)
    elif tool:
        item = dict(type="function_call", name=tool, call_id=call,
                    arguments=json.dumps(dict(cmd="echo after > target.txt")))
    else:
        item = dict(type="message", role="assistant", id="msg_done",
                    content=[dict(type="output_text", text="Done")])
    yield dict(type="response.created", response=dict(id=call))
    yield dict(type="response.output_item.done", output_index=0, item=item)
    yield dict(type="response.completed", response=dict(id=call, output=[item]))


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        server = self.server
        path = "/v1/responses" if server.client == "codex" else "/v1/chat/completions"
        if self.path != server.prefix + path or not server.steps:
            self.send_error(400)
            return
        self.rfile.read(int(self.headers["Content-Length"]))
        # A new request follows the previous tool result. Observe the actual
        # bytes before resetting the same target for the next operation.
        server.observe()
        tool, mode = server.steps.pop(0)
        if tool:
            server.target.write_bytes(b"before\n")
            deny = server.work / "deny"
            if mode == "deny":
                deny.touch()
            else:
                deny.unlink(missing_ok=True)
            server.pending = (tool, mode)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in replies(server.client, tool, len(server.steps)):
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())
        if server.client == "pi":
            self.wfile.write(b"data: [DONE]\n\n")


class Probe(HTTPServer):
    pending = None

    def observe(self):
        if not self.pending:
            return
        tool, mode = self.pending
        log = self.work / "events"
        events = [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []
        log.unlink(missing_ok=True)
        result = self.target.read_text()
        print(self.client, tool, mode, events, repr(result), flush=True)
        expected = "before\n" if mode == "deny" else "after\n"
        name = "Bash" if tool == "exec_command" else tool
        expected_events = [] if mode == "absent" else [[name, "before\n"]]
        if result != expected or events != expected_events:
            self.failures.append((tool, mode))
        self.pending = None


@contextmanager
def workspace():
    # Windows 0700 temp directories exclude the workspace sandbox identity.
    path = Path.home().resolve() / ("cg-probe-" + uuid.uuid4().hex)
    path.mkdir()
    try:
        yield str(path)
    finally:
        if path.resolve() != path or path.parent != Path.home().resolve():
            raise RuntimeError("Unexpected probe path")
        shutil.rmtree(path)


def run(client, binary, enabled):
    with workspace() as tmp, Probe(("127.0.0.1", 0), Provider) as server:
        root = Path(tmp) / "home"
        root.mkdir()
        server.client = client
        server.work = root.parent / "work"
        server.work.mkdir()
        server.target = server.work / "target.txt"
        server.failures = []
        tools = ["apply_patch", "exec_command"] if client == "codex" else ["edit", "write", "bash"]
        modes = ["deny", "allow"] if enabled else ["absent"]
        server.steps = [(tool, mode) for tool in tools for mode in modes] + [(None, None)]
        server.prefix = "/" + uuid.uuid4().hex
        url = f"http://127.0.0.1:{server.server_port}{server.prefix}/v1"
        command = configure(client, binary, root, url, enabled)
        env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "TEMP", "TMP", "COMSPEC",
                                         "PATHEXT", "LOCALAPPDATA") if k in os.environ}
        env["PATH"] = str(Path(sys.executable).parent) + os.pathsep + env["PATH"]
        env.update(HOME=tmp, USERPROFILE=tmp, CODEX_HOME=str(root), PI_CODING_AGENT_DIR=str(root),
                   PI_OFFLINE="1", NO_PROXY="127.0.0.1")
        thread = threading.Thread(target=server.serve_forever, args=(0.05,))
        thread.start()
        try:
            proc = subprocess.run(command, cwd=server.work, env=env, stdin=subprocess.DEVNULL,
                                  capture_output=True, timeout=60)
        finally:
            server.shutdown()
            thread.join()
        if proc.returncode or server.steps or server.pending or server.failures:
            print(proc.stderr.decode(errors="replace")[-1700:])
            raise SystemExit(f"Incomplete probe: remaining={server.steps}, failures={server.failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", choices=["pi", "codex"])
    parser.add_argument("binary", help="Installed CLI executable")
    args = parser.parse_args()
    executable = shutil.which(args.binary)
    if not executable:
        parser.error("CLI not found")
    executable = str(Path(executable).absolute())
    for active in (True, False):
        run(args.client, executable, active)
