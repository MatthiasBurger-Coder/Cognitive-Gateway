"""Exercise visible summary independently of the Codex loopback model input."""
import hashlib
import inspect
import io
from http.server import HTTPServer
import json
from pathlib import Path
import runpy
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

fixture = runpy.run_path(str(Path(__file__).with_name("probe-inspection-denial.py")))
require = fixture["require"]
SCRIPTS = fixture["ROOT"] / "scripts"
dashboard = runpy.run_path(str(SCRIPTS / "dashboard.py"))
LABELS = {"validated": "Task validated.", "clarification": "Clarification needed.",
          "unavailable": "Task analysis unavailable."}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fixture_worker(case, envelope, expected_prompt):
    """Simulate both worker operations, including a round trip of the exact fixture."""
    import json
    import os
    from pathlib import Path
    import sys

    directory = Path(__file__).parent
    operation = sys.argv[2]
    with (directory / "calls").open("a") as log:
        print(operation, file=log)
    payload = json.load(sys.stdin)
    mapping = json.loads(Path(sys.argv[sys.argv.index("--admission") + 1]).read_bytes())["mappings"][0]
    turn = mapping["natural_language"]["ordinary_turn"]
    scope = mapping["scope"]
    if case == "validated":
        envelope["binding"].update(scope, request_id="ordinary-" + os.environ["CG_PROMPT_REQUEST"],
                                   turn_id=turn["turn_id"], source_digest=turn["input"])
    elif case == "clarification":
        envelope = dict(version="1.0", outcome=dict(status="clarification", reason="ambiguous_target"))
    else:
        sys.exit(1)
    if operation == "prompt.describe" and payload == expected_prompt:
        result = dict(canonical_ir=envelope)
    elif operation == "prompt.verify-delivery" and case == "validated":
        result = dict(verified=payload == dict(prompt=expected_prompt, envelope=envelope))
    else:
        sys.exit(2)
    print(json.dumps(dict(status="ok", version="1.0", scope=scope, result=result)))


def ordinary_fixture(work, admission, case):
    hook = runpy.run_path(str(work / "scripts/codex_gateway_hook.py"))
    directory = admission.parent / "ordinary"
    directory.mkdir(mode=0o700)
    document = json.loads(admission.read_bytes())
    document["mappings"][0]["natural_language"] = dict(
        ordinary_model=dict(port=18093),
        capture=dict(expires_at=4_000_000_000, binding=dict(scope="project-x")))
    overlay = directory / "admission.json"
    overlay.write_text(json.dumps(document))
    marker = directory / "enabled.json"
    marker.write_text(json.dumps(dict(
        launch=hook["launcher"]()[2], admission_sha256=digest(admission),
        overlay_sha256=digest(overlay), prompt_scope="all-ordinary")))
    token = directory / "token"
    token.touch()
    for path in (admission, overlay, marker, token):
        path.chmod(0o600)
    worker = directory / "cg-prompt"
    envelope = json.loads((fixture["ROOT"] / "tests/fixtures/ordinary-prompt-v1/validated.json").read_bytes())
    worker.write_text("#!/usr/bin/python3 -I\n" + inspect.getsource(fixture_worker)
                      + f"\nfixture_worker({case!r}, {envelope!r}, {PROMPT!r})\n")
    worker.chmod(0o700)
    return directory


PROMPT = "Record this fixture message."


class Receiver(fixture["Receiver"]):
    """Retry one real transport failure or continue an empty local MCP inventory."""
    def do_POST(self):
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        data = json.loads(raw)
        items = data["input"]
        # Exclude automatic thread titles from the user-turn observations.
        if any(tool.get("name") == "exec_command" for tool in data.get("tools", [])):
            self.server.turns.append(items)
            if len(self.server.turns) == 1:
                if self.server.scenario == "retry":
                    self.send_error(503)
                    return
                if self.server.scenario == "continuation":
                    call = dict(type="function_call", id="fc_fixture", call_id="call_fixture",
                                name="list_mcp_resources", arguments="{}")
                    self.send_response(200)
                    self.send_header("Content-Type", "text/event-stream")
                    self.end_headers()
                    for event in (
                        dict(type="response.created", response=dict(id="resp_tool")),
                        dict(type="response.output_item.done", output_index=0, item=call),
                        dict(type="response.completed", response=dict(id="resp_tool", output=[call])),
                    ):
                        self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())
                    return
        self.rfile = io.BytesIO(raw)
        super().do_POST()


def terminal(binary, work, home, env, server):
    session = home / "session"
    session.mkdir(mode=0o700)
    env.update(SCREENDIR=str(session), LANG="C.UTF-8")

    def screen(*args):
        subprocess.run(["screen", *args], cwd=work, env=env, check=True, timeout=5,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    screen("-dmS", "summary", "-c", "/dev/null", binary, "--no-daemon", "--no-alt-screen",
           "--sandbox", "read-only", PROMPT)
    try:
        until = time.monotonic() + 12
        dump = home / "screen"
        while time.monotonic() < until:
            time.sleep(0.25)
            screen("-S", "summary", "-X", "hardcopy", str(dump))
            time.sleep(0.1)
            if dump.exists():
                view = dump.read_text(errors="replace")
                if server.turns and "Recorded." in view:
                    return view
        raise AssertionError("terminal completion missing")
    finally:
        screen("-S", "summary", "-X", "quit")


def probe(binary, work, home, server, case):
    env = fixture["environment"](home)
    version = subprocess.check_output([binary, "--version"], env=env, cwd=home, text=True).strip()
    require(version == "codex-cli 0.180.0", "client version")
    admission = fixture["configure"](work, home, binary, env, server.server_port)
    directory = ordinary_fixture(work, admission, case)
    shutil.copyfile(SCRIPTS / "dashboard_events.py", work / "scripts/dashboard_events.py")
    monitor = home / "monitor"
    subprocess.run([sys.executable, "-IB", SCRIPTS / "dashboard.py", "--init-live", work, monitor],
                   env=env, check=True, timeout=5)
    env["CG_DASHBOARD_DIR"] = str(monitor)
    server.requests, server.home, server.case = [], home, "thread"
    server.turns, server.scenario = [], case
    if case == "foreign":
        base = json.loads(admission.read_bytes())
        base["mappings"][0]["scope"]["workspace_id"] = "elsewhere"
        admission.write_text(json.dumps(base))
    if case == "restricted":
        marker = directory / "enabled.json"
        policy = json.loads(marker.read_bytes())
        del policy["prompt_scope"]
        marker.write_text(json.dumps(policy))
    if case == "disabled":
        env["CG_CODEX_SUMMARY"] = "0"
    if case == "retry":
        settings = home / "config.toml"
        settings.write_text(settings.read_text().replace("request_max_retries=0", "request_max_retries=1"))
    view = terminal(binary, work, home, env, server)
    enrolled = case not in ("foreign", "restricted")
    status = case if case in LABELS else "unavailable"
    rows = dashboard["snapshot"](monitor, dashboard["digest"](str(work)))["live"]
    require([(r["source"], r["stage"]) for r in rows] ==
            ([("hook", "submitted"), ("hook", status)] if enrolled else []), "monitor stages")
    require(len({r["turn"] for r in rows}) == int(enrolled), "monitor turn")
    notice = "CG | " + LABELS[status]
    if enrolled:
        notice += " Turn " + rows[0]["turn"][:12] + "."
    notice += " Fact lookup unknown."
    visible = view.count(notice)
    require("No match." not in view and view.count("Fact lookup unknown.") == visible,
            "unexpected lookup claim")
    log = directory / "calls"
    calls = log.read_text().splitlines() if log.exists() else []
    print(version, case, "notice", visible, "worker calls", len(calls), "turn requests", len(server.turns))
    expected = ["prompt.describe"] if enrolled else []
    if case == "validated":
        expected.append("prompt.verify-delivery")
    require(calls == expected, "unexpected worker operations")
    require("artifact-1" not in view and "ambiguous_target" not in view, "private detail displayed")
    require(visible == view.count("CG |") == int(enrolled and case != "disabled"),
            "unexpected visible notice count")
    require(len(server.turns) == (2 if case in ("retry", "continuation") else 1), "request count")
    if case == "continuation":
        require(any(i.get("type") == "function_call_output" and i.get("call_id") == "call_fixture"
                    for i in server.turns[-1]), "missing tool continuation")
    for items in server.turns:
        require("CG |" not in json.dumps(items), "notice leaked into context")
        context = json.dumps(items)
        require("Fact lookup unknown." not in context, "lookup notice leaked into context")
        for outcome, marker in (("validated", "task-inspect"), ("clarification", "ambiguous_target"),
                                ("unavailable", "service_unavailable")):
            require((marker in context) == (enrolled and status == outcome), "context")
        require(sum(part.get("text") == PROMPT for item in items if item.get("role") == "user"
                    for part in item["content"]) == 1,
                "original prompt")


def main():
    require({name for _, name in socket.if_nameindex()} == {"lo"}, "loopback only")
    for case in ("validated", "clarification", "visible", "disabled", "foreign", "restricted",
                 "retry", "continuation"):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp, HTTPServer(
                ("127.0.0.1", 0), Receiver) as server:
            home, work = Path(tmp) / "home", Path(tmp) / "work"
            home.mkdir(mode=0o700)
            work.mkdir(mode=0o700)
            thread = threading.Thread(target=server.serve_forever, args=(0.05,))
            thread.start()
            try:
                probe(Path(sys.argv[1]).resolve(strict=True), work, home, server, case)
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    main()
