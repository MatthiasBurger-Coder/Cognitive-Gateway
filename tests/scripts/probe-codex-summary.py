"""Exercise visible summary independently of the Codex loopback model input."""
import hashlib
import io
from http.server import HTTPServer
import json
from pathlib import Path
import runpy
import socket
import subprocess
import sys
import tempfile
import threading
import time

fixture = runpy.run_path(str(Path(__file__).with_name("probe-inspection-denial.py")))
require = fixture["require"]
NOTICE = "CG | Task analysis unavailable."


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def ordinary_fixture(work, admission):
    hook = runpy.run_path(str(work / "scripts/codex_gateway_hook.py"))
    directory = admission.parent / "ordinary"
    directory.mkdir(mode=0o700)
    document = json.loads(admission.read_bytes())
    document["mappings"][0]["natural_language"] = dict(
        ordinary_model=dict(port=18093), capture=dict(expires_at=4_000_000_000))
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
    worker.write_text('#!/bin/sh\ncat >/dev/null\necho x >> "${0%/*}/calls"\nexit 1\n')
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
    directory = ordinary_fixture(work, admission)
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
    visible = view.count(NOTICE)
    log = directory / "calls"
    calls = log.read_text().count("x") if log.exists() else 0
    print(version, case, "notice", visible, "worker calls", calls, "turn requests", len(server.turns))
    enrolled = case not in ("foreign", "restricted")
    require(calls == int(enrolled), "unexpected worker count")
    require(visible == view.count("CG |") == int(enrolled and case != "disabled"),
            "unexpected visible notice count")
    require(len(server.turns) == (2 if case in ("retry", "continuation") else 1), "request count")
    if case == "continuation":
        require(any(i.get("type") == "function_call_output" and i.get("call_id") == "call_fixture"
                    for i in server.turns[-1]), "missing tool continuation")
    for items in server.turns:
        require("CG |" not in json.dumps(items), "notice leaked into context")
        require(("service_unavailable" in json.dumps(items)) == enrolled, "context")
        require(sum(part.get("text") == PROMPT for item in items if item.get("role") == "user"
                    for part in item["content"]) == 1,
                "original prompt")


def main():
    require({name for _, name in socket.if_nameindex()} == {"lo"}, "loopback only")
    for case in ("visible", "disabled", "foreign", "restricted", "retry", "continuation"):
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
