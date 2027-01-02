"""Local ordinary-profile evidence checks. No inference, approval or publication."""
from contextlib import contextmanager, ExitStack
import fcntl
import hashlib
import json
import os
from pathlib import Path
import stat


WINDOW = 5 * 86400
MODEL = "qwen3-1.7b-ordinary-candidate-v1"
MAX_SOURCE = 4 * 1024 * 1024
SOURCES = {
    "rules": "QUALITY.md",
    "process": "documentation/handbook/05-development/process/verification-state-policy.md",
}


def digest(value):
    encoded = json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(encoded.encode()).hexdigest()


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


@contextmanager
def locked(directory):
    """Serialize maintenance for one private profile directory, never inference."""
    directory = Path(directory)
    require(directory.resolve() == directory, "invalid_directory")
    fd = os.open(directory, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        require(info.st_uid == os.getuid() and not info.st_mode & 0o077, "invalid_directory")
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(fd)


def source_digest(root, relative):
    """Walk from a pinned directory. No symlink traversal, devices or blocking FIFOs."""
    path = Path(relative)
    require(not path.is_absolute() and ".." not in path.parts and path.parts, "invalid_path")
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with ExitStack() as stack:
        def opened(name, mode, parent=None):
            fd = os.open(name, mode, dir_fd=parent)
            stack.callback(os.close, fd)
            return fd

        parent = opened(root, flags | os.O_DIRECTORY)
        for component in path.parts[:-1]:
            parent = opened(component, flags | os.O_DIRECTORY, parent)
        fd = opened(path.name, flags, parent)
        before = os.fstat(fd)
        require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1
                and before.st_mode & 0o444 and 0 < before.st_size <= MAX_SOURCE, "invalid_source")
        hashed = hashlib.sha256()
        size = 0
        while chunk := os.read(fd, 65536):
            size += len(chunk)
            require(size <= MAX_SOURCE, "invalid_source")
            hashed.update(chunk)
        after = os.stat(path.name, dir_fd=parent, follow_symlinks=False)
        current = root / relative
        require(current.resolve(strict=True) == current and os.path.samestat(after, current.stat())
                and os.path.samestat(before, after) and size == before.st_size
                and before.st_ctime_ns == after.st_ctime_ns, "source_changed")
        return hashed.hexdigest()


def evidence(root, mapping):
    """Match both live inputs against the operator's selected admission."""
    try:
        return _evidence(Path(root), mapping)
    except (OSError, KeyError, TypeError, AttributeError, RuntimeError):
        raise ValueError("source_unavailable") from None


def _evidence(root, mapping):
    require(root.is_absolute() and root.resolve(strict=True) == root
            and mapping["repository"] == str(root), "wrong_project")
    scope = mapping["scope"]
    require(all(isinstance(value, str) and value for value in (
        mapping["canonical_scope"], mapping["principal"], mapping["session_id"],
        mapping["revision"], scope["binding_id"], scope["project_id"], scope["workspace_id"],
    )), "invalid_binding")
    pins = {}
    for resource in mapping["resources"]:
        ref = resource["reference"]
        label = ref["id"]
        if label not in SOURCES:
            continue
        doc = resource["document"]
        provenance = resource["provenance"]
        require(label not in pins and resource["scope"] == scope
                and set(doc) == {"path", "sha256"} and doc["path"] == SOURCES[label]
                and ref["contract"] == "cg.evidence" and ref["contract_version"] == "1.0"
                and ref["digest"] == "sha256:" + digest(doc)
                and len(provenance) == 1, "invalid_reference")
        origin = provenance[0]
        require(origin["reference"] == ref and origin["source_id"] == label
                and ref["revision"] and origin["source_revision"] == ref["revision"]
                and origin["freshness"] == "current"
                and origin["sensitivity"] in ("PUBLIC", "NORMAL"), "invalid_provenance")
        require(source_digest(root, SOURCES[label]) == doc["sha256"], "confirmation_required")
        pins[label] = digest(resource)
    require(pins.keys() == SOURCES.keys(), "missing_source")
    return digest(["ordinary-sources-v1", str(root), mapping["canonical_scope"], scope,
                   mapping["principal"], mapping["session_id"], mapping["revision"], pins])


def model_pin(registry, expected):
    """Only the currently qualified semantic interpreter can be considered."""
    entry = registry["profiles"][expected]
    profile = entry["profile"]
    require(registry["aliases"]["semantic-interpreter"] == expected
            and entry["evidence"]["passed"] is True and profile["lifecycle"] == "active"
            and profile["qualification_status"] == "passed"
            and profile["qualification_suite"] == "ordinary-candidate-v1", "unqualified_model")
    return dict(id=expected, version=profile["model_version"],
                artifact_digest=profile["artifact_digest"], template_digest=profile["template_digest"])


def renewal_due(expires_at, now):
    """Eligibility only. Expired generations remain ineligible for delivery."""
    require(type(expires_at) is int and type(now) is int and min(now, expires_at) >= 0,
            "invalid_time")
    return expires_at - now <= WINDOW


def validate(root, directory, mapping, profile, expected):
    """Recheck the same trusted registry and source evidence at the point of use."""
    registry = directory / "state/registry.json"
    require(registry.resolve(strict=True) == registry, "invalid_registry")
    with ExitStack() as stack:
        fd = os.open(registry, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        stack.callback(os.close, fd)
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid()
                and not info.st_mode & 0o077 and info.st_nlink == 1
                and info.st_size < 1048576, "invalid_registry")
        raw = os.read(fd, 1048576)
        require(len(raw) == info.st_size, "invalid_registry")
    def unique(pairs):
        require(len(dict(pairs)) == len(pairs), "invalid_registry")
        return dict(pairs)

    pin = model_pin(json.loads(raw, object_pairs_hook=unique), MODEL)
    require(profile["ordinary_model"]["pin"] == pin, "wrong_model")
    require(evidence(root, mapping) == expected, "confirmation_required")
