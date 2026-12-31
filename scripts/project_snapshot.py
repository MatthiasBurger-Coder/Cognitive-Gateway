"""Task-scoped Git facts. Persist only structural projections, never source text."""

from contextlib import contextmanager
from contextvars import ContextVar
import configparser
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib
from typing import Protocol

from local_admission import read_admission


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def digest(value):
    return hashlib.sha256(canonical(value)).hexdigest()


_system_git = ContextVar("system_git", default=False)


@contextmanager
def system_git():
    """Limit automatic Linux discovery to the host Git and disposable environment."""
    token = _system_git.set(True)
    try:
        yield
    finally:
        _system_git.reset(token)


def git(repository, *args, stdin=None):
    if _system_git.get():
        executable = "/usr/bin/git"
        env = dict(PATH="/usr/bin:/bin", GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1",
                   GIT_ALLOW_PROTOCOL="", GIT_TERMINAL_PROMPT="0")
    else:
        # Resolve relative PATH entries before entering the checkout.
        git_path = shutil.which("git")
        if not git_path:
            raise FileNotFoundError("git")
        executable = os.path.abspath(git_path)
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env["GIT_NO_LAZY_FETCH"] = "1"
    return subprocess.check_output(
        [executable, "--no-replace-objects", "-c", "core.fsmonitor=false",
         "-c", "core.hooksPath=/dev/null", *args],
        cwd=repository, env=env, input=stdin, stderr=subprocess.DEVNULL, timeout=10 if _system_git.get() else None,
    )


class Unavailable(ValueError):
    pass


def clean_head(repo, *, git=git):
    head = git(repo, "rev-parse", "--verify", "HEAD^{commit}").decode().strip()
    index = git(repo, "ls-files", "-v", "--stage", "-z").split(b"\0")
    paths = []
    for row in filter(None, index):
        # Skip-worktree, assume-unchanged and nested Git repositories hide changes.
        if not row.startswith(b"H ") or row.startswith(b"H 160000 "):
            raise Unavailable("unknown")
        paths.append(row.split(b"\t", 1)[1])
    # A global driver (e.g. Git LFS on hosted runners) can be installed but idle.
    # Inspect attributes without invoking drivers, then disable them during status.
    attrs = git(repo, "check-attr", "-z", "--stdin", "filter", stdin=b"\0".join(paths))
    if any(value not in (b"unspecified", b"unset") for value in attrs.split(b"\0")[2::3]):
        raise Unavailable("unknown")
    overrides = []
    for key in git(repo, "config", "--name-only", "--list", "-z").split(b"\0"):
        if re.fullmatch(rb"filter\..+\.(clean|process)", key):
            overrides.extend(["-c", os.fsdecode(key) + "="])
    if git(repo, *overrides, "--no-optional-locks", "status", "--porcelain=v1", "-z",
           "--untracked-files=normal", "--ignore-submodules=none"):
        raise Unavailable("dirty")
    return head


class ProjectKnowledge(Protocol):
    scope: str

    def previous(self) -> dict | None: ...
    def stage(self, snapshot: dict) -> str: ...
    def activate(self, key: str) -> None: ...


def scope_key(repository, mapping):
    common = git(repository, "rev-parse", "--path-format=absolute", "--git-common-dir")
    return digest({
        "format": 1,
        "repository": str(Path(os.fsdecode(common.rstrip(b"\n"))).resolve(strict=True)),
        "worktree": str(repository),
        "scope": mapping["scope"],
        "session": mapping["session_id"],
        "principal": mapping["principal"],
        "canonical_scope": mapping["canonical_scope"],
    })


class FileKnowledge(ProjectKnowledge):
    def __init__(self, directory, publish, repository, mapping):
        self.directory = directory
        self.publish = publish
        self.scope = scope_key(repository, mapping)
        self.pointer = self.scope + ".current"

    def previous(self):
        try:
            key = read_admission(self.directory / self.pointer)
        except FileNotFoundError:
            return None
        if not re.fullmatch("[0-9a-f]{64}", key):
            raise Unavailable("unknown")
        snapshot = json.loads(read_admission(self.directory / (key + ".json")))
        if digest(snapshot) != key or snapshot["scope"] != self.scope:
            raise Unavailable("unknown")
        return snapshot

    def stage(self, snapshot):
        key = digest(snapshot)
        self.publish(key + ".json", canonical(snapshot))
        return key

    def activate(self, key):
        self.publish(self.pointer, key.encode())


WORKSPACE = "Cargo.toml"
MEMBER = r"crates/gateway-[a-z][a-z0-9-]{0,48}"
TEST = rf"{MEMBER}/tests/[a-z][a-z0-9_]{{0,79}}\.rs"
APP = "crates/gateway-application/Cargo.toml"
GUARD_TEST = "tests/architecture/test_dependencies.py"
KINDS = ("dependencies", "dev-dependencies", "build-dependencies")


EXCLUDED = re.compile(
    r"(?:^|[/_-])(?:(?:generated|secrets?|credentials?|tokens?|password|api[_-]?key)(?:[_.-]|$)"
    r"|sk[-_]|gh[pousr]_|github_pat_|npm_|hf_|(?:akia|asia)[a-z0-9]{16})", re.I)


def tree_changes(repo, head, previous):
    paths = ("--", WORKSPACE, "crates", GUARD_TEST)
    if previous:
        raw = git(repo, "diff-tree", "-r", "-z", "--raw", "--no-abbrev", "--no-renames",
                  previous["revision"], head, *paths)
        records = iter(raw.split(b"\0"))
        for meta in records:
            if meta:
                _, mode, _, oid, _ = meta.split()
                yield mode, oid, next(records)
    else:
        for record in git(repo, "ls-tree", "-rz", head, *paths).split(b"\0"):
            if record:
                meta, path = record.split(b"\t", 1)
                mode, _, oid = meta.split()
                yield mode, oid, path


def inventory(repo, head, previous):
    files = previous["files"].copy() if previous else {}
    for mode, oid, raw in tree_changes(repo, head, previous):
        path = os.fsdecode(raw)
        if path not in (WORKSPACE, GUARD_TEST) and not re.fullmatch(rf"{MEMBER}/Cargo.toml|{TEST}", path):
            continue
        if EXCLUDED.search(path):
            continue
        if mode == b"000000":
            files.pop(path, None)
            continue
        if mode not in (b"100644", b"100755"):
            raise Unavailable("unknown")
        files[path] = oid.decode()
    return files


def manifest(repo, oid):
    if int(git(repo, "cat-file", "-s", oid)) > 262144:
        raise Unavailable("unknown")
    return tomllib.loads(git(repo, "cat-file", "blob", oid).decode())


def resolve_dependency(name, spec, workspace):
    shared = isinstance(spec, dict) and spec.get("workspace")
    if shared:
        spec = workspace["dependencies"][name]
    package = spec.get("package", name) if isinstance(spec, dict) else name
    for identifier in (package, name):
        if not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]{0,63}", identifier) or EXCLUDED.search(identifier):
            raise Unavailable("unknown")
    return spec, package, shared


def dependencies(data, workspace):
    for table in [data, *data.get("target", {}).values()]:
        for kind in KINDS:
            for name, spec in table.get(kind, {}).items():
                spec, package, shared = resolve_dependency(name, spec, workspace)
                yield table is data, kind, name, spec, package, shared


def reusable(previous, member, files, changed_workspace):
    path = member + "/Cargo.toml"
    if not previous or member not in previous["edges"] or previous["files"].get(path) != files[path]:
        return False
    if changed_workspace is None:
        return True
    pins = previous["inherited"][member]
    return all(digest(changed_workspace["dependencies"][k]) == v for k, v in pins.items())


TSW_ROOTS = ("modules/tsw_core/tests", "modules/tsw_native_linux/tests")


def tsw_snapshot(repo, scope, head):
    """Rebuild from the approved committed layout. Never import project code."""
    files = {}
    counts = dict.fromkeys(TSW_ROOTS, 0)
    raw = git(repo, "ls-tree", "-rz", head, "--", "pyproject.toml", "pytest.ini", *TSW_ROOTS)
    for row in filter(None, raw.split(b"\0")):
        meta, name = row.split(b"\t", 1)
        mode, _, oid = meta.split()
        path = os.fsdecode(name)
        if path not in ("pyproject.toml", "pytest.ini"):
            root = path.split("/tests/", 1)[0] + "/tests"
            if root not in counts or EXCLUDED.search(path):
                continue
            relative = path[len(root) + 1:]
            if not re.fullmatch(r"(?:[a-z][a-z0-9_]{0,79}/){0,12}test_[a-z0-9_]{1,100}\.py", relative):
                continue
            if any(part in ("bin", "lib", "venv") for part in relative.split("/")):
                continue
            counts[root] += 1
        if mode not in (b"100644", b"100755") or len(files) >= 4096:
            raise Unavailable("unknown")
        files[path] = oid.decode()
    if not all(counts.values()) or not {"pyproject.toml", "pytest.ini"} <= files.keys():
        raise Unavailable("unknown")
    project = manifest(repo, files["pyproject.toml"])
    try:
        packages = project["tool"]["setuptools"]["package-dir"]
        name = project["project"]["name"]
    except (KeyError, TypeError) as exc:
        raise Unavailable("unknown") from exc
    if (name != "tiny-swarm-world" or not isinstance(packages, dict)
            or packages.get("tsw_core") != "modules/tsw_core"
            or packages.get("tiny_swarm_world") != "modules/tsw_core/src"):
        raise Unavailable("unknown")
    config = configparser.ConfigParser(interpolation=None)
    if int(git(repo, "cat-file", "-s", files["pytest.ini"])) > 65536:
        raise Unavailable("unknown")
    try:
        config.read_string(git(repo, "cat-file", "blob", files["pytest.ini"]).decode())
    except configparser.Error as exc:
        raise Unavailable("unknown") from exc
    if config.defaults() or config.get("pytest", "testpaths", fallback="").split() != list(TSW_ROOTS):
        raise Unavailable("unknown")
    return dict(layout="tsw", scope=scope, revision=head, source_digest=digest(files),
                files=files, test_roots=counts)


def reconcile(repo, scope, head, previous, *, allow_tsw=False):
    if previous and previous.get("layout") == "tsw":
        previous = None
    files = inventory(repo, head, previous)
    if WORKSPACE not in files:
        if allow_tsw:
            return tsw_snapshot(repo, scope, head)
        raise Unavailable("unknown")
    old = previous["files"] if previous else {}
    root_changed = old.get(WORKSPACE) != files[WORKSPACE]
    # Inherited dependency aliases can change without a member blob changing.
    workspace = manifest(repo, files[WORKSPACE])["workspace"] if root_changed else None
    members = workspace["members"] if root_changed else previous["members"]
    if not members or len(set(members)) != len(members) or not all(re.fullmatch(MEMBER, m) for m in members):
        raise Unavailable("unknown")
    graph = {}
    inherited = {}
    for member in members:
        path = member + "/Cargo.toml"
        if reusable(previous, member, files, workspace if root_changed else None):
            graph[member] = previous["edges"][member]
            inherited[member] = previous["inherited"][member]
            continue
        data = manifest(repo, files[path])
        if data["package"]["name"] != member.split("/")[1]:
            raise Unavailable("unknown")
        if workspace is None:
            workspace = manifest(repo, files[WORKSPACE])["workspace"]
        declarations = list(dependencies(data, workspace))
        graph[member] = sorted([kind, package] for _, kind, _, _, package, _ in declarations)
        inherited[member] = {name: digest(spec) for _, _, name, spec, _, shared in declarations if shared}
        if path == APP:
            validate_dev_only(data, workspace)
    tests = [p for p in sorted(files) if p == GUARD_TEST or
             (p.endswith(".rs") and p.split("/tests/")[0] in graph)]
    return {"scope": scope, "revision": head, "source_digest": digest(files), "files": files,
            "members": members, "edges": graph, "inherited": inherited, "tests": tests}


def affected_tests(snapshot):
    """Match each crate to its own and downstream crates' integration test roots."""
    graph = snapshot["edges"]
    result = {}
    for member in graph:
        impacted = {member}
        while True:
            consumers = {owner for owner, edges in graph.items()
                         if any("crates/" + package in impacted for _, package in edges)}
            if consumers <= impacted:
                break
            impacted.update(consumers)
        result[member] = sorted(impacted)
    return {"tests": snapshot["tests"], "affected_members": result, "manifest_test": (
        GUARD_TEST if GUARD_TEST in snapshot["tests"] else None)}


MANAGED = {"cg-project-cargo-workspace", "cg-project-cgsl-dev-edge",
           "cg-project-dependencies", "cg-project-tests"}


def projected_facts(snapshot):
    facts = {}

    def add(name, subject, value, path, details):
        facts["cg-project-" + name] = (subject, value, path, details)

    if snapshot.get("layout") == "tsw":
        roots = snapshot["test_roots"]
        add("tests", "workspace.affected_test_count",
            {"kind": "INTEGER", "value": sum(roots.values())}, "pytest.ini", {"test_roots": roots})
        return facts
    members, graph, tests = snapshot["members"], snapshot["edges"], snapshot["tests"]
    add("cargo-workspace", "workspace.cargo_member_count",
        {"kind": "INTEGER", "value": len(members)}, WORKSPACE, members)
    add("dependencies", "workspace.dependency_count",
        {"kind": "INTEGER", "value": sum(map(len, graph.values()))}, WORKSPACE, graph)
    add("tests", "workspace.affected_test_count",
        {"kind": "INTEGER", "value": len(tests)}, WORKSPACE, affected_tests(snapshot))
    if APP.removesuffix("/Cargo.toml") in graph:
        add("cgsl-dev-edge", "architecture.application_cgsl_dev_only",
            {"kind": "BOOLEAN", "value": True}, APP, ["dev-dependencies", "gateway-cgsl"])
    return facts


def validate_dev_only(app, workspace):
    uses = [(direct, kind, name, spec)
            for direct, kind, name, spec, package, _ in dependencies(app, workspace)
            if package == "gateway-cgsl"]
    if uses != [(True, "dev-dependencies", "gateway-cgsl", {"path": "../gateway-cgsl"})]:
        raise Unavailable("unknown")


def task_snapshot(repo, store: ProjectKnowledge, refresh, prepare, *, allow_tsw=False):
    head = clean_head(repo)
    previous = store.previous()
    changed = previous is None or previous["revision"] != head
    if changed and not refresh:
        raise Unavailable("historical" if previous else "unknown")
    snapshot = reconcile(repo, store.scope, head, previous, allow_tsw=allow_tsw) if changed else previous
    if snapshot.get("layout") == "tsw" and not allow_tsw:
        raise Unavailable("unknown")
    prepare(snapshot)
    if changed:
        key = store.stage(snapshot)
    if clean_head(repo) != head:
        raise Unavailable("unknown")
    if changed:
        store.activate(key)
    return snapshot
