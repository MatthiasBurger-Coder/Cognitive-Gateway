"""Run installed Linux clients on disposable Git + MCP data and a loopback solver."""
import io
import json
import os
from pathlib import Path
import runpy
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import uuid
from http.server import BaseHTTPRequestHandler, HTTPServer

from test_edit_consultation import BRIDGE, ROOT, TARGET, fixture, git, write
from edit_notice import WARNING, notices

ORDER = runpy.run_path(str(Path(__file__).with_name("probe-edit-ordering.py")))

# Record only hook order, tool name, original file state and result. Run the
# shipped adapter unchanged, without installing anything into a user's home.
OBSERVER = """
import json, pathlib, subprocess, sys
event = sys.stdin.buffer.read()
data = json.loads(event)
p = subprocess.run([sys.executable, "-IB", BRIDGE, *sys.argv[1:]], input=event, capture_output=True)
with open(LOG, "a") as log:
    print(json.dumps([data["hook_event_name"], data.get("tool_name"), p.returncode,
                      pathlib.Path(TARGET).read_text()]), file=log)
sys.stdout.buffer.write(p.stdout)
sys.stderr.buffer.write(p.stderr)
sys.exit(p.returncode)
"""


class Solver(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        s = self.server
        if not self.path.startswith(s.prefix + "/v1/"):
            self.send_error(404)
            return
        data = self.rfile.read(int(self.headers["Content-Length"]))
        first = not s.calls
        if first and s.scenario:
            expected = (b"cg-project-tests" not in data and
                        (WARNING in s.output.getvalue()) == (s.scenario == "optional"))
        elif first:
            row, = s.base.glob("turn-*")
            stored = json.loads(row.read_bytes())
            context = stored["context"]
            payload = json.loads(context.split("No permissions. ", 1)[1])
            expected = (payload["receipt"] == stored["key"] and payload["task"]["issue"] == "#479"
                        and payload["task"]["client"] == s.client and payload["task"]["targets"] == s.targets
                        and payload["lookup"]["evidence"][0] == "cg-project-tests"
                        and json.dumps(context.strip())[1:-1].encode() in data)
            if s.refresh:
                git(s.base / "work", "switch", "-qc", "new-branch")
                s.profile["mcp"] = str(s.base / "missing-mcp")
                write(s.base / "profile.json", s.profile)
        else:
            expected = None
        s.calls.append((expected, s.target.read_text()))
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        tool = s.tool if first else None
        for event in ORDER["replies"](s.client, tool, len(s.calls)):
            body = json.dumps(event).replace("target.txt", TARGET)
            self.wfile.write(f"data: {body}\n\n".encode())
        if s.client == "pi":
            self.wfile.write(b"data: [DONE]\n\n")


def run(client, binary, tool, deny, refresh=False, scenario=None):
    with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), Solver) as server:
        base = Path(tmp)
        root, profile = fixture(base, client)
        server.scenario = scenario
        server.output = io.StringIO()
        if scenario:
            fault = base / "mcp"
            profile.update(kind="advisory" if scenario != "mandatory" else "gateway",
                           enabled=scenario != "disabled", mcp=str(fault))
            if scenario != "missing":
                fault.write_text("""#!/usr/bin/python3 -I
import json, pathlib, sys, time
mark = pathlib.Path(__file__).with_name("started")
mark.touch()
sys.stdin.readline()
print('{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25"}}', flush=True)
sys.stdin.readline()
if json.loads(sys.stdin.readline())["params"]["name"] == "cg_situation_inspect_v1":
    mark.with_name("dispatched").touch()
    time.sleep(10)
""")
                fault.chmod(0o700)
            write(base / "profile.json", profile)
        if deny and not refresh and tool not in ("bash", "exec_command"):
            profile["targets"] = ["crates/gateway-mini/Cargo.toml"]
            write(base / "profile.json", profile)
        observer = base / "observe.py"
        log = base / "events"
        observer.write_text(f"BRIDGE={str(BRIDGE)!r}\nLOG={str(log)!r}\nTARGET={TARGET!r}\n" + OBSERVER)
        home = base / "client"
        home.mkdir()
        server.client = client
        server.base = base
        server.targets = profile["targets"]
        server.tool = tool
        server.profile = profile
        server.refresh = refresh
        server.target = root / TARGET
        server.calls = []
        server.prefix = "/" + uuid.uuid4().hex
        url = f"http://127.0.0.1:{server.server_port}{server.prefix}/v1"
        cmd = ORDER["configure"](client, binary, home, url, True)
        config = str(base / "profile.json")
        if client == "pi":
            cmd[cmd.index("-e") + 1] = str(ROOT / "examples/pi-local/cg-edit.ts")
        else:
            command = shlex.join([sys.executable, "-IB", str(observer), client, config])
            registration = dict(hooks=[dict(type="command", command=command, timeout=6)])
            (home / "hooks.json").write_text(json.dumps(dict(hooks={
                "UserPromptSubmit": [registration], "PreToolUse": [registration]})))
        env = dict(PATH=os.environ["PATH"], HOME=tmp, CODEX_HOME=str(home), PI_OFFLINE="1",
                   PI_CODING_AGENT_DIR=str(home), NO_PROXY="127.0.0.1",
                   CG_EDIT_BRIDGE=str(observer), CG_EDIT_PROFILE=config)
        thread = threading.Thread(target=server.serve_forever, args=(0.05,))
        thread.start()
        try:
            with notices(base, server.output):
                proc = subprocess.run(cmd, cwd=root, env=env, stdin=subprocess.DEVNULL,
                                      capture_output=True, timeout=45)
        finally:
            server.shutdown()
            thread.join()
        rows = [json.loads(row) for row in log.read_text().splitlines()] if log.exists() else []
        print(client, scenario or ("failed refresh" if refresh else "deny" if deny else "allow"),
              server.calls, rows, flush=True)
        if scenario:
            dispatched = scenario in ("mandatory", "optional")
            if ((base / "started").exists() != dispatched or (base / "dispatched").exists() != dispatched
                    or (WARNING in server.output.getvalue()) != (scenario == "optional")):
                raise SystemExit(f"{client} unexpected dispatch or operator notice")
            if deny:
                # Direct Pi can still call the solver, but neither client may edit.
                if (rows != [["UserPromptSubmit", None, 2, "before\n"]]
                        or server.target.read_text() != "before\n" or list(base.glob("turn-*"))):
                    raise SystemExit(f"{client} failed to block {scenario}")
                return
        expected_tool = "Bash" if tool == "exec_command" else tool
        if (proc.returncode or len(server.calls) != 2 or server.calls[0] != (True, "before\n")
                or len(rows) != 2 or rows[0] != ["UserPromptSubmit", None, 0, "before\n"]
                or rows[1] != ["PreToolUse", expected_tool,
                               2 if deny else 0, "before\n"]
                or (refresh and list(base.glob("turn-*")))
                or server.target.read_text() != ("before\n" if deny else "after\n")):
            raise SystemExit(f"{client} failed ({proc.returncode})")


if __name__ == "__main__":
    for name in sys.argv[1:] or ["pi", "codex"]:
        executable = shutil.which(name)
        if name not in ("codex", "pi") or not executable:
            raise SystemExit("Use pi or codex with the trusted CLI on PATH")
        for operation in (["edit", "write"] if name == "pi" else ["apply_patch"]):
            for blocked in (True, False):
                run(name, executable, operation, blocked)
        run(name, executable, "bash" if name == "pi" else "exec_command", True)
        run(name, executable, "edit" if name == "pi" else "apply_patch", True, refresh=True)
        for scenario in ("disabled", "missing", "mandatory", "optional"):
            run(name, executable, "edit" if name == "pi" else "apply_patch",
                scenario in ("missing", "mandatory"), scenario=scenario)
