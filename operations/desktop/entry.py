"""Compose adapter for a single trusted Cognitive Gateway checkout."""
import contextlib
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
import secrets
import shutil
import sqlite3
import subprocess
import sys
import time

ROOT = Path("/workspace")
HOME = Path("/home/cg")
READY = HOME / "ready"
INSTANCE = HOME / "instance"
ADMISSION = HOME / "admission.json"
SCRIPTS = ROOT / "scripts"
stage = "startup"


def report_stage(name):
    global stage
    stage = name


def require(condition):
    if not condition:
        raise ValueError("invalid deployment or decision")


def revision():
    return subprocess.check_output(["git", "rev-parse", "--verify", "HEAD"]).decode().strip()


def desktop_tools(root=ROOT):
    names = json.loads((root / "operations/codex/desktop-tools.json").read_text())
    catalog = json.loads((root / "schemas/codex/v1/catalog.json").read_text())
    available = {tool["name"] for tool in catalog["tools"]
                 if tool["classification"] == "inspect" and tool["availability"] == "defined"
                 and tool["annotations"]["readOnlyHint"] and not tool["annotations"]["destructiveHint"]}
    require(isinstance(names, list) and len(names) == len(set(names)) == 5
            and set(names) <= available)
    return names


def install(role):
    workspace = os.environ["CG_WORKSPACE"]
    require(re.fullmatch("[a-z][a-z0-9-]{1,39}", workspace))
    client = "pi" if role == "pi" else "codex"
    binding = client + "-" + workspace
    session = "owner-" + binding
    head = revision()
    mapping = dict(repository=str(ROOT), principal="operator", session_id=session,
                   canonical_scope=binding, revision="mapping-" + head[:16], resources=[],
                   scope=dict(workspace_id=workspace, project_id="main", binding_id=binding))
    if role in ("codex", "pi"):
        import install_codex_inspections as inspections
        tools = desktop_tools(ROOT)
        # Pin the client's own plan before the publisher adds Git facts and
        # calculates the revision over the complete admission.
        profile = inspections.build(mapping, inspections.hook.DEFAULT,
                                    inspections.catalog_snapshot(), Path("/usr/local/bin/cg"),
                                    desktop_client=client)
        mapping, = profile["mappings"]
    seed = HOME / "seed.json"
    seed.write_text(json.dumps(dict(schema_version=1, mappings=[mapping])))
    subprocess.run(["python3", "-B", SCRIPTS / "publish-local-project-facts.py",
                    "--repository", ROOT, "--revision", head, "--session", session,
                    "--admission", seed, "--output", ADMISSION], check=True,
                   stdout=subprocess.DEVNULL)
    ordinary = role == "hooks" and os.environ.get("CG_DESKTOP_ORDINARY") == "1"
    if ordinary:
        # The advisory installer resolves artifact aliases only from the base
        # admission. Publish the exact default inspection's typed resources.
        import install_codex_inspections as inspections
        document = json.loads(ADMISSION.read_text())
        base, = document["mappings"]
        profile = inspections.build(base, inspections.hook.DEFAULT,
                                    inspections.catalog_snapshot(), Path("/usr/local/bin/cg"))
        base["resources"].extend(profile["mappings"][0]["resources"])
        ADMISSION.write_text(json.dumps(document))
    args = ["--client-name", "pi" if client == "pi" else "codex-mcp-client",
            "--client-version", "1.10.0" if client == "pi" else os.environ["CG_CODEX_VERSION"],
            "--principal", "operator", "--workspace", workspace, "--project", "main",
            "--binding", binding, "--admission", str(ADMISSION), "--cwd", str(ROOT),
            "--repository", str(ROOT), "--session", session]
    subprocess.run(["/usr/local/bin/cg-local", "--check", *args], env={}, check=True,
                   stdout=subprocess.DEVNULL)
    launch = ["-i", "/usr/local/bin/cg-mcp", *args]
    if client == "pi":
        server = {
            "enabled": True, "type": "stdio", "command": "/usr/bin/env", "args": launch,
            "exposure": "hidden",
            "toolExposure": dict.fromkeys(tools, "codemode"),
        }
        config = {"mcpServers": {"cognitive_gateway": server}}
        directory = HOME / ".pi/agent"
        directory.mkdir(parents=True)
        (directory / "mcp.json").write_text(json.dumps(config))
    else:
        (ROOT / ".codex/config.toml").write_text(
            '[mcp_servers.cognitive_gateway]\ncommand = "/usr/bin/env"\nargs = '
            + json.dumps(launch) + "\n"
            + ("enabled_tools = " + json.dumps(tools) + "\n" if role == "codex" else ""))
        if role in ("hooks", "verify"):
            subprocess.run(["python3", "-B", SCRIPTS / "install_codex_inspections.py"],
                           check=True, stdout=subprocess.DEVNULL)
        if ordinary:
            directory = HOME / "ordinary"
            (directory / "state").mkdir(parents=True)
            shutil.copyfile("/qualified/registry.json", directory / "state/registry.json")
            shutil.copyfile("/run/secrets/model_token", directory / "token")
            shutil.copyfile("/usr/local/bin/cg-prompt", directory / "cg-prompt")
            (directory / "cg-prompt").chmod(0o700)
            subprocess.run(["python3", "-B", SCRIPTS / "install_codex_ordinary.py",
                            "--all-ordinary"], check=True, stdout=subprocess.DEVNULL)
    require(revision() == head)
    if role == "hooks":
        # A restored decision volume can retain replay denials, but can never
        # grant a permit from a previous service instance.
        INSTANCE.write_text(secrets.token_hex(32))
    READY.write_text(head)
    return launch


def inside(root, cwd):
    path = PureWindowsPath if PureWindowsPath(root).drive else Path
    base, current = path(root), path(cwd)
    return (base.is_absolute() and current.is_relative_to(base)
            and ".." not in current.parts and ".." not in base.parts)


def decide(event, expected, root, database, gateway, deadline, *, revision_id, instance):
    require(event["hook_event_name"] == expected and inside(root, event["cwd"]))
    session, turn = event["session_id"], event["turn_id"]
    require(all(isinstance(x, str) and 0 < len(x.strip()) <= 256 for x in (session, turn)))
    key = hashlib.sha256(json.dumps([root, session]).encode()).hexdigest()
    token = hashlib.sha256(turn.encode()).hexdigest()
    bound = hashlib.sha256(json.dumps([turn, revision_id, instance]).encode()).hexdigest()
    with contextlib.closing(sqlite3.connect(database, timeout=0.5)) as db:
        db.execute("CREATE TABLE IF NOT EXISTS current(session TEXT PRIMARY KEY, turn TEXT, generation TEXT, allowed INTEGER)")
        db.execute("CREATE TABLE IF NOT EXISTS seen(session TEXT, turn TEXT, PRIMARY KEY(session, turn))")
        if expected == "PreToolUse":
            require(db.execute("SELECT allowed FROM current WHERE session=? AND turn=?",
                               (key, bound)).fetchone() == (1,))
            require(time.time() < deadline)
            return
        require(expected == "UserPromptSubmit")
        # Revoke first. Concurrent prompts, failed decisions and replays stay closed.
        generation = secrets.token_hex(16)
        with db:
            db.execute("INSERT OR REPLACE INTO current VALUES (?, ?, ?, 0)", (key, bound, generation))
            fresh = db.execute("INSERT OR IGNORE INTO seen VALUES (?, ?)", (key, token)).rowcount
        require(fresh and time.time() < deadline)
        gateway.handle(event, marker_dir=HOME / "blocked")
        require(time.time() < deadline)
        if not gateway.TRIGGER.match(event["prompt"]):
            with db:
                require(db.execute("UPDATE current SET allowed=1 WHERE session=? AND turn=? AND generation=?",
                                   (key, bound, generation)).rowcount == 1)
                require(time.time() < deadline)


def verify(args):
    import codex_verify
    import codex_gateway_hook as gateway
    report_stage("database")
    config = HOME / ".config/cognitive-gateway"
    config.mkdir(parents=True)
    password = Path("/run/secrets/runtime").read_text().strip()
    require(re.fullmatch("[a-f0-9]{64}", password))
    (config / "postgres-runtime.env").write_text(
        f"CG_POSTGRES_PASSWORD={password}\nCG_POSTGRES_PORT=5432\n")
    # Probe using the admitted scope and restricted role before selecting a suite.
    gateway.lookup("related", "Cargo.toml")
    return codex_verify.main(args, report_stage=report_stage)


def main(args):
    os.umask(0o077)
    sys.path.insert(0, str(SCRIPTS))
    role, *args = args
    if role in ("hook", "mcp"):
        report_stage(role)
        head = revision()
        require(READY.read_text() == head)
        if role == "mcp":
            import tomllib
            config = tomllib.loads((ROOT / ".codex/config.toml").read_text())
            launch = config["mcp_servers"]["cognitive_gateway"]["args"]
            os.execv("/usr/bin/env", ["env", *launch])
        import codex_gateway_hook as gateway
        event = json.load(sys.stdin, object_pairs_hook=gateway.unique_json)
        decide(event, args[0], os.environ["CG_HOST_ROOT"], "/decisions/turns-v1.db",
               gateway, float(args[1]), revision_id=head, instance=INSTANCE.read_text())
        return 0
    require(role in ("hooks", "codex", "pi", "verify"))
    report_stage("admission")
    install(role)
    if role == "pi":
        os.execvp("pi", ["pi", *args])
    if role == "verify":
        return verify(args)
    os.execv("/usr/bin/sleep", ["sleep", "infinity"])


if __name__ == "__main__":
    start = time.monotonic()
    code = 2
    try:
        code = main(sys.argv[1:])
    except Exception:
        print("CG deployment unavailable or decision denied.", file=sys.stderr)
    print(json.dumps(dict(stage=stage, elapsed_ms=int((time.monotonic()-start)*1000),
                          status=code)), file=sys.stderr)
    sys.exit(code)
