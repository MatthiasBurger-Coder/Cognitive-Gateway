"""Exercise visible summary independently of the Codex loopback model input."""
import hashlib
from http.server import HTTPServer
import json
from pathlib import Path
import runpy
import socket
import subprocess
import sys
import tempfile
import threading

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


def probe(binary, work, home, server):
    env = fixture["environment"](home)
    version = subprocess.check_output([binary, "--version"], env=env, cwd=home, text=True).strip()
    require(version == "codex-cli 0.180.0", "client version")
    admission = fixture["configure"](work, home, binary, env, server.server_port)
    directory = ordinary_fixture(work, admission)
    server.requests, server.home, server.case = [], home, "thread"
    prompt = "Record this fixture message."
    expected_calls = 0
    for case in ("visible", "disabled", "foreign"):
        server.requests.clear()
        if case == "foreign":
            admission.write_text(admission.read_text() + " ")
        else:
            expected_calls += 1
        reply = subprocess.run([binary, "exec", "--ephemeral", "--sandbox", "read-only", "-"],
                               cwd=work, env=dict(env, CG_CODEX_SUMMARY="0" if case == "disabled" else "1"),
                               input=prompt, text=True, capture_output=True, timeout=30)
        require(reply.returncode == 0 and len(server.requests) == 1, "ordinary delivery")
        items = server.requests[0][1]
        visible = (reply.stderr + reply.stdout).count(NOTICE)
        calls = (directory / "calls").read_text().count("x")
        print(version, case, "notice", visible, "worker calls", calls,
              "context", "service_unavailable" in json.dumps(items))
        require(calls == expected_calls, "unexpected worker count")
        require(visible == int(case == "visible"), "unexpected visible notice count")
        require(NOTICE not in json.dumps(items), "notice leaked into context")
        require(("service_unavailable" in json.dumps(items)) == (case != "foreign"), "context")
        require(sum(i.get("role") == "user" and prompt in json.dumps(i) for i in items) == 1,
                "original prompt")


def main():
    require({name for _, name in socket.if_nameindex()} == {"lo"}, "loopback only")
    with tempfile.TemporaryDirectory(dir=Path.home()) as tmp, HTTPServer(
            ("127.0.0.1", 0), fixture["Receiver"]) as server:
        home, work = Path(tmp) / "home", Path(tmp) / "work"
        home.mkdir(mode=0o700)
        work.mkdir(mode=0o700)
        thread = threading.Thread(target=server.serve_forever, args=(0.05,))
        thread.start()
        try:
            probe(Path(sys.argv[1]).resolve(strict=True), work, home, server)
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    main()
