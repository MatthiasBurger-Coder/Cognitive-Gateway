"""Run a native Codex denial probe in an isolated Linux network and temporary home."""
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

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from client_activation import environment, inventory, require

Receiver = runpy.run_path(str(ROOT / "tests/scripts/qualify-ordinary-input.py"))["Receiver"]


def configure(work, home, binary, env, port):
    subprocess.run(["git", "init", "-q"], env=env, cwd=work, check=True)
    (work / "scripts").mkdir()
    for name in ("codex_gateway_hook.py", "codex_hook_supervisor.py", "codex_hook_supervisor.sh",
                 "diagnose_codex_inspections.py", "profile_renewal.py"):
        shutil.copyfile(ROOT / "scripts" / name, work / "scripts" / name)
    config = work / ".codex"
    config.mkdir()
    registration = config / "hooks.json"
    shutil.copyfile(ROOT / ".codex/hooks.json", registration)
    admission = home / "admission.json"
    mapping = dict(repository=str(work), principal="fixture", session_id="s",
                   scope=dict(project_id="p", workspace_id="w", binding_id="b"))
    admission.write_text(json.dumps(dict(mappings=[mapping])))
    args = ["-i", "/nonexistent/cg-mcp", "--admission", str(admission),
            "--cwd", str(work), "--repository", str(work), "--session", "s",
            "--project", "p", "--workspace", "w", "--binding", "b", "--principal", "fixture"]
    (config / "config.toml").write_text(
        '[mcp_servers.cognitive_gateway]\nenabled=false\ncommand="/usr/bin/env"\nargs='
        + json.dumps(args) + "\n")
    settings = home / "config.toml"
    settings.write_text(f"""
model_provider="capture"
model="gpt-5"
[features]
plugins=false
[analytics]
enabled=false
[model_providers.capture]
name="capture"
base_url="http://127.0.0.1:{port}/v1"
wire_api="responses"
request_max_retries=0
stream_max_retries=0
[projects.{json.dumps(str(work))}]
trust_level="trusted"
""")
    expected = json.loads(registration.read_text())["hooks"]
    commands = {v[0]["hooks"][0]["command"] for v in expected.values()}
    observed = inventory(binary, work, env)
    require(len(observed) == 2 and {h["command"] for h in observed} == commands, "hook inventory")
    for item in observed:
        require(Path(item["sourcePath"]) == registration and item["enabled"], "fixture scope")
        with settings.open("a") as out:
            print(f'[hooks.state.{json.dumps(item["key"])}]', file=out)
            print(f'trusted_hash={json.dumps(item["currentHash"])}\nenabled=true', file=out)
    verified = inventory(binary, work, env)
    require(len(verified) == 2 and all(h["trustStatus"] == "trusted" for h in verified),
            "fixture hook trust")
    return admission


def probe(binary, work, home, server):
    env = environment(home)
    version = subprocess.check_output([binary, "--version"], env=env, cwd=home, text=True).strip()
    require(version == "codex-cli 0.180.0", "client version")
    admission = configure(work, home, binary, env, server.server_port)
    server.requests, server.home, server.case = [], home, "thread"
    hook = runpy.run_path(str(work / "scripts/codex_gateway_hook.py"))
    options = hook["launcher"]()[2]

    def submit(prompt):
        server.requests.clear()
        return subprocess.run([binary, "exec", "--ephemeral", "--sandbox", "read-only", "-"],
                              cwd=work, env=env, input=prompt, text=True,
                              capture_output=True, timeout=30)

    diagnostics = home / "diagnostics"
    diagnostics.mkdir(mode=0o700)
    count = 0
    for reason in ("no active installation", "another revision present"):
        try:
            hook["inspection_profile"](options, hook["DEFAULT"])
        except hook["Blocked"] as error:
            require(reason in str(error), "unexpected fixture denial")
        else:
            raise AssertionError("fixture cannot authorize inspections")
        for repeat in range(2):
            reply = submit("CG: Abhängigkeiten")
            require(reply.returncode == 0, "unexpected denied-turn client exit")
            require(any("UserPromptSubmit" in line and "blocked" in line.casefold().split()
                        for line in reply.stderr.splitlines()), "missing client denial signal")
            count += 1
            markers = list((work / "target/codex-gateway").glob("*"))
            require(len(markers) == count, "missing fresh turn marker")
            require(not server.requests, "blocked turn reached receiver")
            observation = subprocess.run(
                [sys.executable, "-IB", "scripts/diagnose_codex_inspections.py",
                 hook["DEFAULT"].capability, "--diagnostics", diagnostics],
                cwd=work, env=env, capture_output=True, text=True, timeout=10)
            require(observation.returncode == 2 and not observation.stderr, "operator status")
            if repeat:
                require(not observation.stdout, "duplicate warning")
            else:
                require(reason in observation.stdout and str(work) not in observation.stdout
                        and "fixture" not in observation.stdout, "bounded warning")
            print(version, reason, "turn markers", count, "requests", len(server.requests),
                  "exit", reply.returncode, "warnings", len(observation.stdout.splitlines()))
        if count == 2:
            old = hook["profile_root"](options) / ("a" * 32)
            old.mkdir(parents=True)
            (old / (hook["DEFAULT"].capability + ".json")).write_text("{}")
            admission.write_text(admission.read_text() + " ")
    prompt = "Record this fixture message."
    reply = submit(prompt)
    require(reply.returncode == 0 and len(server.requests) == 1, "ordinary delivery")
    items = server.requests[0][1]
    require(any(i.get("role") == "user" and prompt in json.dumps(i) for i in items)
            and "CG inspection approved" not in json.dumps(items), "ordinary isolation")
    print("Ordinary prompt delivered once without inspection approval")


def main():
    require({name for _, name in socket.if_nameindex()} == {"lo"}, "loopback only")
    with tempfile.TemporaryDirectory(dir=Path.home()) as tmp, HTTPServer(("127.0.0.1", 0), Receiver) as server:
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
