"""Private admission files for the Linux project-facts tools (ADR-023)."""

from contextlib import contextmanager
import os
from pathlib import Path
import re
import secrets
import stat
import sys


def _metadata(fd):
    # Check the opened mount, including bind mounts, without resolving the path.
    info = Path(f"/proc/self/fdinfo/{fd}").read_text()
    mount = next((line.split()[1] for line in info.splitlines() if line.startswith("mnt_id:")), None)
    with open("/proc/self/mountinfo", encoding="utf-8", errors="replace") as mounts:
        for line in mounts:
            if line.split()[0] == mount and line.partition(" - ")[2].split()[0] != "9p":
                return os.fstat(fd)
    raise PermissionError("admission requires a verifiable native Linux mount")


@contextmanager
def _parent(path):
    if sys.platform != "linux" or not path.name or ".." in path.parts:
        raise PermissionError("use a Linux admission path without parent traversal")
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
    parts = path.absolute().parent.parts[1:]
    fd = os.open("/", flags)
    try:
        for index in range(len(parts) + 1):
            meta = _metadata(fd)
            last = index == len(parts)
            sticky = not last and meta.st_uid == 0 and meta.st_mode & stat.S_ISVTX
            if meta.st_uid not in (0, os.geteuid()) or (meta.st_mode & 0o022 and not sticky):
                raise PermissionError("untrusted admission directory owner or permissions")
            if last:
                yield fd
                return
            child = os.open(parts[index], flags, dir_fd=fd)
            os.close(fd)
            fd = child
    finally:
        os.close(fd)


@contextmanager
def _private(path, create):
    with _parent(path) as parent:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL if create else os.O_RDONLY
        fd = os.open(path.name, flags | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY,
                     0o600, dir_fd=parent)
        try:
            meta = _metadata(fd)
            if (not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.geteuid()
                    or stat.S_IMODE(meta.st_mode) not in (0o400, 0o600)):
                raise PermissionError("admission requires a service-owned regular file with mode 0600 or 0400")
            with os.fdopen(fd, "wb" if create else "rb", closefd=False) as stream:
                yield stream
        finally:
            os.close(fd)


def read_admission(path):
    with _private(path, False) as stream:
        data = stream.read(1_048_576)
        if len(data) >= 1_048_576:
            raise ValueError("admission exceeds size limit")
        return data.decode("utf-8")


def write_candidate(path, payload):
    with _private(path, True) as stream:
        stream.write(payload.encode("utf-8"))


@contextmanager
def task_candidate(path):
    """Expose the complete admission without overwriting an existing path."""
    name = os.path.basename(path)
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,254}", name):
        raise ValueError("expected a simple task admission filename")
    with _parent(path) as parent:
        temp = ".task-" + secrets.token_hex(16)
        fd = os.open(temp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600, dir_fd=parent)
        try:
            with os.fdopen(fd, "wb") as stream:
                yield stream
            os.link(temp, name, src_dir_fd=parent, dst_dir_fd=parent)
        finally:
            os.unlink(temp, dir_fd=parent)


@contextmanager
def locked_store(directory, *, writer):
    """Serialize publishers on the trusted directory, without a lock-file race."""
    import fcntl

    with _parent(directory / "index") as parent:
        if writer:
            fcntl.flock(parent, fcntl.LOCK_EX)

        def publish(name, data):
            if len(data) >= 1_048_576 or Path(name).name != name:
                raise ValueError("invalid snapshot file")
            temp = ".stage-" + secrets.token_hex(16)
            fd = os.open(temp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600, dir_fd=parent)
            try:
                with os.fdopen(fd, "wb") as stream:
                    stream.write(data)
                    stream.flush()
                    os.fsync(stream.fileno())
                os.replace(temp, name, src_dir_fd=parent, dst_dir_fd=parent)
                os.fsync(parent)
            finally:
                try:
                    os.unlink(temp, dir_fd=parent)
                except FileNotFoundError:
                    pass

        yield publish
