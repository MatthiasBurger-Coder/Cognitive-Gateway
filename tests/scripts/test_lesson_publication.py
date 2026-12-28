"""Synthetic bilateral grants. No live project settings or owner keys."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import lesson_publication as pub


def private(path, data):
    path.write_bytes(pub.canonical(data))
    path.chmod(0o600)
    return str(path)


def project(base, name):
    root = base / name
    root.mkdir()
    (root / ".git").mkdir()
    mapping = dict(principal=name+"-owner", session_id="operator", canonical_scope=name+"-scope",
                   repository=str(root), revision="r1",
                   scope=dict(workspace_id=name, project_id=name, binding_id="b"),
                   sessions=dict(enabled=True, issuers=[name+"-owner"], experience_review=dict(policy="a"*64)))
    return private(base / (name+".json"), dict(mappings=[mapping]))


class Fixture:
    def __init__(self, base, source, binary, reference):
        self.base = base
        self.path = base / "route"
        ledger = base / "ledger"
        ledger.mkdir(mode=0o700)
        self.profile = dict(enabled=True, version=1, purpose="pre_edit_test_selection", ledger=str(ledger),
                            cg_local=str(binary), binary_digest=pub.sha(binary),
                            abstraction=pub.ABSTRACTION.copy(), reference=reference)
        for side, path in zip(pub.SIDES, (source, project(base, "destination"))):
            key = base / (side+".pem")
            subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", key], check=True)
            public = subprocess.check_output(["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"])
            mapping, = pub.read(path)["mappings"]
            row = pub.workspace(dict(path=mapping["repository"], kind="gateway", scope="project",
                                     enabled=True, trusted=True))
            self.profile[side] = dict(workspace=row, admission=str(path), key=public[-32:].hex(),
                                      expires=int(time.time())+600, policy="a"*64)
        self.profile["consume"]["allowed"] = ["missing_regression_check"]
        self.destination = base / "destination"
        private(self.path, self.profile)
        self.statements = pub.run(self.path, "reserve")
        self.identity = self.statements["publish"]["publication"]

    def sign(self, side, value):
        target = private(self.base / "sign", value)
        return subprocess.check_output(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey",
                                        self.base / (side+".pem"), "-in", target]).hex()

    def authorize(self, *sides):
        for side in sides:
            self.profile[side]["signature"] = self.sign(side, self.statements[side])
        private(self.path, self.profile)

    def revoke(self, side):
        signed = self.sign(side, pub.withdrawal(self.identity, side))
        auth = private(self.base / "auth", dict(side=side, signature=signed))
        pub.run(self.path, "revoke", self.identity, auth)

    def lookup(self, cwd=None, identity=None):
        private(self.path, self.profile)
        return call(self.path, identity or self.identity, cwd or self.destination)


def call(path, identity, cwd):
    reply = subprocess.run([sys.executable, "-IB", pub.__file__, "lookup", path, identity], cwd=cwd,
                           capture_output=True, timeout=40, check=True)
    assert not reply.stderr
    return json.loads(reply.stdout)


def real_probe(admission, binaries, expected):
    """Reuse the PostgreSQL chain fixture's live source and actual cg-local."""
    base = Path(admission).parent / "publication"
    if not base.exists():
        if not expected:
            return
        base.mkdir(mode=0o700)
        binary = (Path(binaries) / "cg-local").resolve()
        source, = pub.read(admission)["mappings"]
        root = Path(source["repository"])
        args = pub.launch(dict(client="codex", version="0.180.0", admission=admission), source, root, str(binary))
        request = dict(session_id="second", issuer=source["principal"], decision="inspect-experience")
        result = subprocess.check_output([*args, "--operation", "session.authority", "--request", "/dev/stdin"],
                                         input=pub.canonical(request), cwd=root)
        fixture = Fixture(base, admission, binary, json.loads(result)["result"]["lesson_reference"])
        fixture.authorize(*pub.SIDES)
    key, = (base / "ledger").iterdir()
    actual = call(base / "route", key.name, base / "destination")
    assert actual["advice"] == (pub.ABSTRACTION if expected else None), actual


@unittest.skipUnless(sys.platform == "linux", "private Linux admission")
class Publication(unittest.TestCase):
    def fixture(self):
        base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        source = project(base, "sensitive-project")
        binary = base / "cg-local"
        binary.write_text("""#!/usr/bin/python3 -I
import pathlib, json, sys
base = pathlib.Path(__file__).parent
assert json.load(sys.stdin)["session_id"] == "private-session"
(base / "read").touch()
print((base / "reply").read_text())
""")
        binary.chmod(0o700)
        reference = dict(session="private-session", lesson="private-lesson", pin=dict(eligibility_version=2))
        result = dict(eligible=True, conflicts=[], lesson_reference=reference,
                      lesson=dict(id="private-lesson", scope="sensitive-project-scope", policy="a"*64,
                                  run="private-run", add_test=dict(test="private-code"), prompt="private prompt"))
        private(base / "reply", dict(status="ok", result=result))
        return Fixture(base, source, binary, reference)

    def test_independent_authority_and_revocation_survive_restart(self):
        for side in pub.SIDES:
            f = self.fixture()
            self.assertIsNone(f.lookup()["advice"])
            f.authorize(side)
            self.assertIsNone(f.lookup()["advice"])
            self.assertFalse((f.base / "read").exists())
            f.authorize(*pub.SIDES)
            self.assertIsNone(f.lookup(cwd=f.base)["advice"])
            self.assertIsNone(f.lookup(identity="private-session")["advice"])
            cached = f.lookup()
            self.assertEqual(cached, dict(publication=f.identity, version=1, advice=pub.ABSTRACTION))
            self.assertNotIn("sensitive-project", str(f.statements["consume"]))
            f.revoke(side)
            f.authorize(*pub.SIDES)
            self.assertIsNone(f.lookup(identity=cached["publication"])["advice"])

    def test_disable_ambiguity_policy_drift_and_stale_parent(self):
        f = self.fixture()
        f.authorize(*pub.SIDES)
        self.assertIsNotNone(f.lookup()["advice"])
        for section, key, value in [(f.profile, "enabled", False), (f.profile, "version", 2),
                                    (f.profile["consume"], "allowed", []),
                                    (f.profile["consume"], "allowed", ["missing_regression_check"]*2),
                                    (f.profile["publish"], "expires", 1),
                                    (f.profile["consume"], "policy", "conflict"),
                                    (f.profile["abstraction"], "remedy", "private prompt")]:
            old, section[key] = section[key], value
            self.assertIsNone(f.lookup()["advice"])
            section[key] = old
        reply = pub.read(f.base / "reply")
        reply["result"]["lesson_reference"]["pin"]["eligibility_version"] += 1
        private(f.base / "reply", reply)
        self.assertIsNone(f.lookup()["advice"])


if __name__ == "__main__":
    unittest.main()
