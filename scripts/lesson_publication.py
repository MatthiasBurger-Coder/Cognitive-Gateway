"""Private operator broker for a single bilateral, reference-only lesson."""
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from client_activation import Drift, canonical as trusted_path, private, require, sha, workspace
from edit_consultation import launch
from local_admission import locked_store, read_admission
from project_snapshot import canonical, digest

# The only payloads a consumer can receive, regardless of source content.
ABSTRACTION = {
    "failure": "missing_regression_check",
    "preconditions": "a_related_module_changes",
    "remedy": "consider_the_applicable_project_test_job",
    "limitations": "verify_local_applicability_and_permissions_first",
}
SIDES = ("publish", "consume")


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs))
    return result


def read(path):
    return json.loads(read_admission(trusted_path(path)), object_pairs_hook=unique)


def verify(key, value, signature):
    require(re.fullmatch("[a-f0-9]{64}", key) and re.fullmatch("[a-f0-9]{128}", signature))
    with tempfile.TemporaryDirectory(dir="/tmp") as directory:
        root = Path(directory)
        # RFC 8410 SubjectPublicKeyInfo for an Ed25519 public key.
        (root / "key").write_bytes(bytes.fromhex("302a300506032b6570032100" + key))
        (root / "message").write_bytes(canonical(value))
        (root / "signature").write_bytes(bytes.fromhex(signature))
        subprocess.run(["/usr/bin/openssl", "pkeyutl", "-verify", "-rawin", "-pubin",
                        "-inkey", "key", "-keyform", "DER", "-in", "message", "-sigfile", "signature"],
                       cwd=root, env={}, capture_output=True, timeout=5, check=True)


def actor(side):
    row = side["workspace"]
    require(row["scope"] == "project" and row["enabled"] is True and row["trusted"] is True)
    current = workspace({k: row[k] for k in ("path", "scope", "kind", "trusted", "enabled")})
    require(current == row)
    mapping, = [m for m in read(side["admission"])["mappings"] if m["repository"] == row["path"]]
    sessions = mapping["sessions"]
    require(sessions["enabled"] is True and mapping["principal"] in sessions["issuers"])
    require(sessions["experience_review"]["policy"] == side["policy"])
    pin = dict(owner=mapping["principal"], scope=mapping["canonical_scope"], policy=side["policy"],
               binding=digest([row, mapping["scope"], mapping["session_id"], mapping["revision"]]))
    return pin, mapping


def grants(profile, publication):
    require(profile["enabled"] is True and profile["purpose"] == "pre_edit_test_selection")
    require(profile["abstraction"] == ABSTRACTION and profile["consume"]["allowed"] == [ABSTRACTION["failure"]])
    version = profile["version"]
    require(type(version) is int and 0 < version <= 2**31 - 1)
    source, mapping = actor(profile["publish"])
    destination, _ = actor(profile["consume"])
    require(source["scope"] != destination["scope"] and source["owner"] != destination["owner"])
    require(profile["publish"]["workspace"]["identity"] != profile["consume"]["workspace"]["identity"])
    require(profile["publish"]["key"] != profile["consume"]["key"])
    common = dict(contract="cg.publication.v1", publication=publication, version=version,
                  purpose=profile["purpose"], abstraction=ABSTRACTION)
    statements = {}
    for side, identity in zip(SIDES, (source, destination)):
        endpoint = profile[side]
        require(type(endpoint["expires"]) is int and int(time.time()) < endpoint["expires"])
        statements[side] = dict(common, action=side, authority=identity, expires=endpoint["expires"])
    statements["publish"].update(source=profile["reference"], audience=digest(destination),
                                 verifier=profile["binary_digest"])
    return statements, mapping


def current_source(profile, mapping):
    # No consumer-selected retrieval input. Inspect exactly one publisher pin.
    source = profile["publish"]
    root = Path(source["workspace"]["path"])
    binary = trusted_path(profile["cg_local"])
    require(sha(binary) == profile["binary_digest"])
    require(all(not binary.is_relative_to(Path(profile[side]["workspace"]["path"])) for side in SIDES))
    request = dict(session_id=profile["reference"]["session"], issuer=mapping["principal"],
                   decision="inspect-experience")
    cmd = launch(dict(client="codex", version="0.180.0", admission=source["admission"]), mapping, root, str(binary))
    result = subprocess.run([*cmd, "--operation", "session.authority", "--request", "/dev/stdin"],
                            cwd=root, input=canonical(request), capture_output=True, env={}, timeout=30, check=True)
    require(len(result.stdout) < 1048576)
    reply = json.loads(result.stdout, object_pairs_hook=unique)
    report = reply["result"]
    require(reply["status"] == "ok" and report["eligible"] is True and report["conflicts"] == [])
    require(report["lesson_reference"] == profile["reference"])
    lesson = report["lesson"]
    require(lesson["id"] == profile["reference"]["lesson"] and lesson["scope"] == mapping["canonical_scope"]
            and lesson["policy"] == source["policy"] and bool(lesson["add_test"]["test"]))


def withdrawal(publication, side):
    require(side in SIDES)
    return dict(contract="cg.publication.v1", publication=publication, action="withdraw", side=side)


def run(path, operation, publication=None, authorization=None):
    """Only 'lookup' output crosses the broker boundary. Never serve stored advice."""
    profile = read(path)
    ledger = private(profile["ledger"])
    with locked_store(ledger, writer=True) as commit:
        if operation == "reserve":
            publication = secrets.token_hex(16)
            statements, _ = grants(profile, publication)
            require(not (ledger / publication).exists())
            record = dict(binding=digest(statements), keys={s: profile[s]["key"] for s in SIDES},
                          withdrawn=False)
            commit(publication, canonical(record))
            return statements
        require(re.fullmatch("[a-f0-9]{32}", publication))
        record = read(ledger / publication)
        if operation == "revoke":
            auth = read(authorization)
            side = auth["side"]
            verify(record["keys"][side], withdrawal(publication, side), auth["signature"])
            record["withdrawn"] = True
            commit(publication, canonical(record))
            return {"withdrawn": True}
        require(operation == "lookup" and record["withdrawn"] is False)
        require(Path.cwd() == Path(profile["consume"]["workspace"]["path"]))
        statements, mapping = grants(profile, publication)
        require(digest(statements) == record["binding"])
        for side in SIDES:
            require(profile[side]["key"] == record["keys"][side])
            verify(record["keys"][side], statements[side], profile[side]["signature"])
        current_source(profile, mapping)
        # Expiry or a replaced owner, profile, workspace or rule during source verification denies delivery.
        require(read(path) == profile and grants(profile, publication)[0] == statements)
        require(read(ledger / publication) == record)
        return dict(publication=publication, version=profile["version"], advice=ABSTRACTION.copy())


def lookup(path, publication):
    try:
        return run(path, "lookup", publication)
    except (Drift, KeyError, OSError, TypeError, ValueError, subprocess.SubprocessError):
        return {"advice": None}


if __name__ == "__main__":
    try:
        op, profile_path, *args = sys.argv[1:]
        if op == "lookup":
            answer = lookup(profile_path, *args)
        else:
            require(op in ("reserve", "revoke"))
            answer = run(profile_path, op, *args)
        print(canonical(answer).decode())
    except (Drift, KeyError, OSError, TypeError, ValueError, subprocess.SubprocessError):
        raise SystemExit("CG_PUBLICATION_DENIED")
