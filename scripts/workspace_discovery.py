"""First-use projection of an admitted Linux Git workspace through #478."""
import os
from pathlib import Path
import subprocess
import sys

from local_admission import locked_store
import project_snapshot as facts


def select(rows, cwd):
    matches = [r for r in rows if Path(r["path"]) == cwd or
               (r["scope"] == "project" and cwd.is_relative_to(r["path"]))]
    if len(matches) != 1 or not matches[0]["trusted"] or not matches[0]["enabled"]:
        return None
    row, = matches
    root = Path(row["path"])
    if not cwd.is_dir():
        return None
    for directory in (cwd, *cwd.parents):
        if directory == root:
            return row
        # Stay inside the single grant. Even an ignored nested checkout is foreign.
        if directory.name.lower() == ".git" or os.path.lexists(directory / ".git"):
            return None
    return None


def line(path):
    if path.resolve(strict=True) != path or not path.is_file():
        raise facts.Unavailable("unknown")
    with path.open("rb") as stream:
        raw = stream.read(4097)
    if len(raw) > 4096 or raw.count(b"\n") != 1 or not raw.endswith(b"\n"):
        raise facts.Unavailable("unknown")
    return os.fsdecode(raw[:-1])


def repository(root):
    marker = root / ".git"
    if marker.resolve(strict=True) != marker:
        raise facts.Unavailable("unknown")
    if marker.is_dir():
        if os.path.lexists(marker / "commondir"):
            raise facts.Unavailable("unknown")
        return marker
    link = line(marker)
    admin = Path(link.removeprefix("gitdir: "))
    common = admin.parent.parent
    if (not link.startswith("gitdir: ") or not admin.is_absolute() or common.name != ".git"
            or admin.parent.name != "worktrees" or line(admin / "commondir") != "../.."
            or line(admin / "gitdir") != str(marker)):
        raise facts.Unavailable("unknown")
    return common


def pin(root):
    common = repository(root)
    meta = common.stat()
    return facts.digest([str(common), meta.st_dev, meta.st_ino])


def projection(snapshot):
    def sourced(value, path):
        return dict(value=value, source=path, blob=snapshot["files"][path])

    rules = []
    if facts.APP.removesuffix("/Cargo.toml") in snapshot["members"]:
        rules.append(sourced("architecture.application_cgsl_dev_only", facts.APP))
    tests = []
    for path in snapshot["tests"]:
        if path == facts.GUARD_TEST:
            command = ["python3", path]
        else:
            command = ["cargo", "test", "--locked", "-p", Path(path).parts[1], "--test", Path(path).stem]
        tests.append(sourced(command, path))
    return dict(scope=snapshot["scope"], revision=snapshot["revision"],
                stack=sourced("Rust/Cargo", facts.WORKSPACE),
                modules=[sourced(member, member + "/Cargo.toml") for member in snapshot["members"]],
                rules=rules or "unknown", tests=tests or "unknown")


def discover(home, row, binding, validate):
    if sys.platform != "linux":
        return "unknown"
    root = Path(row["path"])
    directory = home / "cg-project-snapshots"
    mapping = dict(scope="project", session_id=binding, principal=str(os.geteuid()),
                   canonical_scope=binding)
    try:
        with facts.system_git():
            validate()
            top, common = facts.git(root, "rev-parse", "--path-format=absolute",
                                    "--show-toplevel", "--git-common-dir").decode().splitlines()
            if top != str(root) or common != str(repository(root)):
                return "unknown"
            facts.git(root, "rev-parse", "--verify", "HEAD^{commit}")
            directory.mkdir(mode=0o700, exist_ok=True)
            with locked_store(directory, writer=True) as publish:
                def checked_publish(name, data):
                    validate()
                    publish(name, data)

                store = facts.FileKnowledge(directory, checked_publish, root, mapping)
                snapshot = facts.task_snapshot(root, store, True, lambda _: validate())
                validate()
                return projection(snapshot)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, IndexError, RuntimeError,
            subprocess.SubprocessError):
        return "unknown"
