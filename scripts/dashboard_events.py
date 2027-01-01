"""Linux-only, opt-in telemetry. No prompt, path, excerpt or grant in events."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import stat
import tempfile
import time

LIMIT = 512
STATES = {"submitted", "validated", "clarification", "unsupported", "rejected",
          "unavailable", "timeout", "denied", "hit", "no_match", "presented",
          "verification_suggested", "verified", "failed", "reconnected"}


def digest(*values):
    return hashlib.sha256(json.dumps(values, separators=(",", ":")).encode()).hexdigest()


def private_directory(path):
    if not path.is_absolute() or path.resolve(strict=True) != path:
        raise PermissionError
    s = path.stat()
    if not stat.S_ISDIR(s.st_mode) or s.st_uid != os.getuid() or s.st_mode & 0o077:
        raise PermissionError
    return path


def read_private(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        s = os.fstat(fd)
        if (not stat.S_ISREG(s.st_mode) or s.st_uid != os.getuid()
                or s.st_mode & 0o077 or s.st_nlink != 1):
            raise PermissionError
        data = stream.read(2_097_153)
        if len(data) > 2_097_152:
            raise ValueError
        return json.loads(data)


def journal(directory):
    try:
        return read_private(directory / "events.json")
    except FileNotFoundError:
        return []


def record(root, session, turn, source, states, started):
    """Return a short correlation reference only after a successful local write."""
    if not os.environ.get("CG_DASHBOARD_DIR"):
        return None
    directory = private_directory(Path(os.environ["CG_DASHBOARD_DIR"]))
    scope = digest(str(root))
    access = read_private(directory / "access.json")
    if (access["scope"] != scope or "live" not in access["views"]
            or access["expires"] <= time.time()):
        return None
    key = digest(scope, session, turn)
    now = int(time.time())
    rows = [{"scope": scope, "session": digest(scope, session), "turn": key,
             "source": source, "stage": stage, "at": int(started) if stage == "submitted" else now}
            for stage in states if stage in STATES]
    fd = os.open(directory / ".lock", os.O_CREAT | os.O_NOFOLLOW | os.O_WRONLY | os.O_NONBLOCK, 0o600)
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise PermissionError
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        existing = journal(directory)
        seen = {(r["turn"], r["source"], r["stage"]) for r in existing}
        existing.extend(r for r in rows if (key, source, r["stage"]) not in seen)
        with tempfile.NamedTemporaryFile(dir=directory, delete=False) as out:
            try:
                out.write(json.dumps(existing[-LIMIT:]).encode())
                out.flush()
                os.replace(out.name, directory / "events.json")
            finally:
                Path(out.name).unlink(missing_ok=True)
    finally:
        os.close(fd)
    return key[:12]
