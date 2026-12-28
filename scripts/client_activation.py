"""Opt-in client activation. The caller owns a private installation directory."""
import argparse
from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import subprocess
import sys
import tempfile
import threading

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import workspace_discovery as discovery


VERSIONS = {"codex": "0.180.0", "pi": "1.10.0"}
HOOKS = ("UserPromptSubmit", "PreToolUse")
HELPER = Path(__file__).with_name("activation_hook.py")
PI_EXTENSION = Path(__file__).with_name("activation_pi.ts")


class Drift(Exception):
    pass


def require(condition, reason="invalid_configuration"):
    if not condition:
        raise Drift(reason)


def canonical(path):
    path = Path(path)
    require(path.is_absolute() and path.resolve(strict=True) == path, "untrusted_path")
    return path


def private(path):
    path = canonical(path)
    require(path.is_dir(), "untrusted_home")
    if os.name == "nt":
        # Windows mode bits cannot express write access by another identity.
        check = """
$ErrorActionPreference = 'Stop'
$acl = Get-Acl -LiteralPath $env:CG_PRIVATE_DIRECTORY
$sid = [Security.Principal.SecurityIdentifier]
$owner = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($acl.GetOwner($sid).Value -ne $owner) { exit 2 }
foreach ($rule in $acl.GetAccessRules($true, $true, $sid)) {
    if ($rule.AccessControlType -eq 'Allow' -and
        $rule.IdentityReference.Value -notin @($owner, 'S-1-3-4', 'S-1-5-18', 'S-1-5-32-544') -and
        ([int]$rule.FileSystemRights -band 0xD0156)) { exit 2 }
}
"""
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        # Windows PowerShell creates AppData when given a clean USERPROFILE.
        with tempfile.TemporaryDirectory() as scratch:
            result = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", check],
                                    cwd=scratch, env=dict(environment(scratch), CG_PRIVATE_DIRECTORY=str(path)),
                                    capture_output=True, timeout=10)
        require(not result.returncode, "untrusted_home")
    else:
        require(path.stat().st_uid == os.getuid() and not path.stat().st_mode & 0o077, "untrusted_home")
    return path


def sha(path):
    with canonical(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def command(python, helper):
    # Hooks run through a shell. Only absolute operator-owned paths enter it.
    args = [str(python), "-IB", str(helper)]
    if os.name == "nt":
        require(all(re.fullmatch(r"[a-zA-Z0-9 ._:()\\/-]+", arg) for arg in args), "unsafe_path")
        return f'& "{Path(python).as_posix()}" -IB "{helper.as_posix()}"'
    return shlex.join(args)


def hooks(cmd):
    return encode({"hooks": {name: [{"hooks": [{"type": "command", "command": cmd, "timeout": 6}]}]
                              for name in HOOKS}})


def identity(path):
    meta = canonical(path).stat()
    return [meta.st_dev, meta.st_ino]


def workspace(row):
    root = canonical(row["path"])
    require(root.is_dir() and row["kind"] in ("gateway", "advisory")
            and all(type(row[key]) is bool for key in ("trusted", "enabled")))
    scope = row["scope"]
    require(scope == "project" or (scope == "session" and row["kind"] == "advisory"))
    require(set(row) == {"path", "kind", "scope", "trusted", "enabled"})
    marker = root / ".git"
    if scope == "project":
        require(marker.is_dir() or marker.is_file(), "missing_project")
        stamp = identity(marker)
        if sys.platform == "linux" and row["trusted"] and row["enabled"]:
            stamp.append(discovery.pin(root))
        return dict(row, identity=identity(root), marker=stamp)
    require(not os.path.lexists(marker), "project_changed")
    return dict(row, identity=identity(root))


def installation(home, client):
    require(client in VERSIONS)
    return private(home) / ("cg-managed-" + client)


def replace(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        out.write(data)
    os.replace(out.name, path)


def registrations(root, client, python):
    files = {"activation_hook.py": HELPER.read_bytes()}
    if client == "pi":
        files["activation_pi.ts"] = PI_EXTENSION.read_bytes()
        files["extensions.json"] = encode([str(root / "activation_pi.ts")])
    else:
        files["hooks.json"] = hooks(command(python, root / "activation_hook.py"))
    return files


def pins(client, paths):
    result = {k: sha(v) for k, v in paths.items()}
    if client == "pi":
        entry = canonical(paths["client"])
        require(entry.parts[-3:] == ("dist", "bundle", "cli.js"), "invalid_pi_entry")
        # cli.js only loads cli-runtime.js. Pin its executable bundle as well.
        chunks = canonical(entry.parent / "chunks")
        result["runtime"] = sha(entry.with_name("cli-runtime.js"))
        result["chunks"] = {p.name: sha(p) for p in chunks.glob("*.js")}
        require(result["chunks"], "missing_pi_runtime")
    return result


@dataclass(frozen=True)
class Launch:
    """Independent host authority. Registration data never selects a program."""
    paths: dict
    pins: dict


def release(client):
    # Deploy the release together. The sidecar contains digests only.
    root = Path(__file__).resolve().parent
    suffix = ".exe" if os.name == "nt" else ""
    paths = {"client": str(root / "bin" / ("codex" + suffix)),
             "engine": str(root / "bin" / ("cg-edit" + suffix)),
             "python": str(Path(sys.executable).resolve())}
    if client == "pi":
        paths["client"] = str(root / "bin/pi/dist/bundle/cli.js")
        paths["node"] = str(root / "bin" / ("node" + suffix))
    expected = json.loads(canonical(root / "activation-release.json").read_bytes())[client]
    if "turn_engine" in expected:
        paths["turn_engine"] = str(root / "bin" / ("cg-turn" + suffix))
    return Launch(paths, expected)


def verified_paths(client, launch):
    paths = dict(launch.paths)
    required = {"client", "engine", "python"}
    if client == "pi":
        required.add("node")
    if "turn_engine" in launch.pins:
        required.add("turn_engine")
    require(set(paths) == required
            and paths["python"] == str(Path(sys.executable).resolve())
            and pins(client, paths) == launch.pins, "executable_changed")
    return paths


def install(home, client, spec, *, repair=False, launch=None):
    root = installation(home, client)
    require(set(spec) == {"workspaces"})
    launch = release(client) if launch is None else launch
    paths = verified_paths(client, launch)
    entries = [workspace(row) for row in spec["workspaces"]]
    require(len({tuple(row["identity"]) for row in entries}) == len(entries), "duplicate_workspace")
    require(all(not Path(path).is_relative_to(Path(row["path"]))
                for path in paths.values() for row in entries if row["scope"] == "project"),
            "workspace_executable")
    require(all(not root.is_relative_to(Path(row["path"]))
                for row in entries if row["scope"] == "project"), "workspace_installation")
    files = registrations(root, client, paths["python"])
    manifest = dict(format="cg.activation.1", client=client, version=VERSIONS[client],
                    paths=paths, pins=launch.pins, workspaces=entries)
    if root.exists():
        old = read(root, client)
        if not repair:
            verify_files(root, old)
    else:
        root.mkdir(mode=0o700)
    for name, data in files.items():
        replace(root / name, data)
    replace(root / "activation.json", encode(manifest))


def read(root, client):
    data = read_manifest(private(root))
    require(data["format"] == "cg.activation.1" and data["client"] == client)
    return data


def uninstall(home, client):
    root = installation(home, client)
    if not root.exists():
        return
    data = read(root, client)
    managed = [*registrations(root, client, Path(sys.executable).resolve()), "activation.json"]
    require({p.name for p in root.iterdir()} <= set(managed), "unmanaged_files")
    for name in managed:
        (root / name).unlink(missing_ok=True)
    root.rmdir()


def verify_files(root, data):
    for name, expected in registrations(root, data["client"], Path(sys.executable).resolve()).items():
        path = root / name
        require(path.is_file() and canonical(path).read_bytes() == expected, "registration_drift")


def environment(home):
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR") if k in os.environ}
    env.update(HOME=str(home), USERPROFILE=str(home), CODEX_HOME=str(home),
               PATH=os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else "/usr/bin:/bin")
    if os.name == "nt":
        env.update(PATHEXT=".COM;.EXE;.BAT;.CMD", ComSpec=str(Path(env["PATH"]) / "cmd.exe"),
                   TEMP=str(home), TMP=str(home))
    return env


def inventory(exe, work, env):
    frames = [{"id": 1, "method": "initialize", "params": {
        "clientInfo": {"name": "cg_activation", "version": "1"}, "capabilities": {"experimentalApi": True}}},
        {"method": "initialized"}, {"id": 2, "method": "hooks/list", "params": {"cwds": [str(work)]}}]
    with subprocess.Popen([exe, "app-server"], env=env, cwd=work, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
        watchdog = threading.Timer(15, proc.kill)
        watchdog.start()
        try:
            for frame in frames:
                proc.stdin.write(encode(frame) + b"\n")
                proc.stdin.flush()
                if "id" in frame:
                    reply = next(m for m in map(json.loads, proc.stdout) if m.get("id") == frame["id"])
            item, = reply["result"]["data"]
            require(not item["warnings"] and not item["errors"] and Path(item["cwd"]) == work,
                    "invalid_inventory")
            return item["hooks"]
        finally:
            watchdog.cancel()
            proc.terminate()


def codex_profile(root, exe, home, work, env, cmd):
    registration = home / "hooks.json"
    registration.write_bytes((root / "hooks.json").read_bytes())
    settings = home / "config.toml"
    settings.write_text("[features]\nplugins=false\n[analytics]\nenabled=false\n")
    for trusted in (False, True):
        observed = inventory(exe, work, env)
        require(len(observed) == 2 and {h["eventName"] for h in observed} == {"userPromptSubmit", "preToolUse"},
                "registration_count")
        for item in observed:
            require(item["enabled"] and item["command"] == cmd and Path(item["sourcePath"]) == registration
                    and not item["async"] and item["matcher"] is None and item["timeoutSec"] == 6,
                    "registration_drift")
            if trusted:
                require(item["trustStatus"] == "trusted", "untrusted_hook")
            else:
                with settings.open("a", encoding="utf-8") as out:
                    print(f'[hooks.state.{json.dumps(item["key"])}]', file=out)
                    print(f'trusted_hash = {json.dumps(item["currentHash"])}\nenabled = true', file=out)


def pi_profile(root, paths, home, work, env):
    extension = str(root / "activation_pi.ts")
    env.update(PI_OFFLINE="1", PI_CODING_AGENT_DIR=str(home), CG_ACTIVATION_PYTHON=paths["python"],
               CG_ACTIVATION_HELPER=str(root / "activation_hook.py"))
    args = (paths["node"], paths["client"], "--no-session", "--no-extensions", "--no-mcp",
            "--no-skills", "--no-prompt-templates", "--no-themes", "--no-context-files", "-e", extension)
    marker = work / "observed"
    response = subprocess.run([*args, "--mode", "rpc", "--no-tools"], cwd=work,
                              env=dict(env, CG_ACTIVATION_MARKER=str(marker)),
                              input=b'{"id":"probe","type":"get_state"}\n', capture_output=True, timeout=15)
    replies = [r for r in map(json.loads, response.stdout.splitlines()) if r.get("id") == "probe"]
    require(not response.returncode and len(replies) == 1 and replies[0]["success"]
            and marker.is_file() and marker.read_bytes() == b"session_start\n", "extension_drift")
    marker.unlink()
    return args


@dataclass(frozen=True)
class Session:
    client: str
    executable: str
    home: Path
    work: Path
    env: dict
    mode: str
    scope: str
    session: str
    binding: str | None
    command: tuple[str, ...]
    project: dict | str | None
    cwd: Path
    workspace: Path
    root: Path
    policy: str
    turn_engine: str | None

    def current(self):
        data = read_manifest(self.root)
        require(hashlib.sha256(encode(data)).hexdigest() == self.policy, "policy_changed")
        verify_files(self.root, data)
        row = discovery.select(data["workspaces"], canonical(self.cwd))
        require(row and Path(row["path"]) == self.workspace, "workspace_changed")
        require(workspace({k: v for k, v in row.items() if k not in ("identity", "marker")}) == row,
                "workspace_changed")


def read_manifest(root):
    return json.loads(canonical(root / "activation.json").read_bytes())


@contextmanager
def activate(home, client, cwd, *, launch=None):
    root = installation(home, client)
    data = read(root, client)
    cwd = canonical(cwd)
    row = discovery.select(data["workspaces"], cwd)
    require(row is not None, "disabled")

    def validate():
        require(read(root, client) == data, "policy_changed")
        require(discovery.select(data["workspaces"], canonical(cwd)) == row, "workspace_changed")
        require(workspace({k: v for k, v in row.items() if k not in ("identity", "marker")}) == row,
                "workspace_changed")

    validate()
    verify_files(root, data)
    launch = release(client) if launch is None else launch
    paths = verified_paths(client, launch)
    require(data["version"] == VERSIONS[client] and data["paths"] == paths and data["pins"] == launch.pins,
            "executable_changed")
    with tempfile.TemporaryDirectory(dir=home) as tmp:
        base = Path(tmp)
        profile, work = base / "profile", base / "work"
        profile.mkdir()
        work.mkdir()
        env = environment(profile)
        args = (paths["client"],) if client == "codex" else (paths["node"], paths["client"])
        env["PI_OFFLINE"] = "1"
        result = subprocess.run([*args, "--version"], env=env, cwd=work, capture_output=True, timeout=10)
        expected = ("codex-cli " if client == "codex" else "") + data["version"]
        require(not result.returncode and result.stdout.decode().strip() == expected,
                "client_version")
        if client == "pi":
            args = pi_profile(root, paths, profile, work, env)
        else:
            cmd = command(paths["python"], root / "activation_hook.py")
            codex_profile(root, paths["client"], profile, work, env, cmd)
        for event in HOOKS:
            probe = subprocess.run([paths["python"], "-IB", root / "activation_hook.py"],
                                   cwd=work, env=dict(env, CG_ACTIVATION_PROBE="1"),
                                   input=encode(dict(hook_event_name=event)), capture_output=True, timeout=5)
            if probe.returncode:
                raise Drift("launcher_failure", probe.returncode)
            require(json.loads(probe.stdout) == {"observed": event}, "event_probe")
        policy = subprocess.run([paths["engine"], "--resolve"], env=env, cwd=work, timeout=5,
                                input=encode(dict(kind=row["kind"], enabled=True)) + b"\n", capture_output=True)
        require(not policy.returncode, "policy_failed")
        mode = json.loads(policy.stdout)["Ok"]
        require(mode in ("mandatory", "advisory"), "policy_failed")
        binding = hashlib.sha256(encode(row)).hexdigest() if row["scope"] == "project" else None
        project = discovery.discover(home, row, binding, validate) if binding else None
        validate()
        yield Session(client, paths["client"], profile, work, env, mode, row["scope"],
                      secrets.token_hex(16), binding, args, project, cwd, Path(row["path"]), root,
                      hashlib.sha256(encode(data)).hexdigest(), paths.get("turn_engine"))


def preflight(home, client, cwd, *, launch=None):
    try:
        with activate(home, client, cwd, launch=launch) as session:
            return dict(status="registered", mode=session.mode, scope=session.scope, assisted=False,
                        project=session.project)
    except Drift as error:
        if str(error) == "disabled":
            return dict(status="disabled", assisted=False)
        if error.args[0] == "launcher_failure":
            return dict(status="degraded", reason=error.args[0], launcher_exit=error.args[1], assisted=False,
                        recovery="Verify the installed launcher and repair the registration.")
        reason = str(error)
    except (OSError, ValueError, TypeError, KeyError, StopIteration, RuntimeError, subprocess.SubprocessError):
        reason = "startup_failed"
    return dict(status="degraded", reason=reason, assisted=False,
                recovery="Verify the pinned client and workspace. Repair only from reviewed sources.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", choices=VERSIONS)
    parser.add_argument("home", type=Path)
    parser.add_argument("action", choices=("install", "repair", "status", "uninstall"))
    args = parser.parse_args()
    if args.action == "status":
        result = preflight(args.home, args.client, Path.cwd())
        print(json.dumps(result))
        sys.exit(0 if result["status"] == "registered" else 2)
    if args.action == "uninstall":
        uninstall(args.home, args.client)
    else:
        raw = sys.stdin.buffer.read(65537)
        require(len(raw) <= 65536, "spec_too_large")
        install(args.home, args.client, json.loads(raw), repair=args.action == "repair")
