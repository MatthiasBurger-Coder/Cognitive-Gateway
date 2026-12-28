"""Private binary probe inside the synthetic PostgreSQL dependency fixture."""
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_feedback import key
from test_lesson_publication import private, pub, real_probe

path, binaries, phase = sys.argv[1:]
base = Path(path).parent
binary = Path(binaries)
config = pub.read(path)
mapping, = config["mappings"]
scope = mapping["canonical_scope"]
work = Path(mapping["repository"])
policy = mapping["sessions"]["experience_review"]
operator = base / "lifecycle.pem"
user = base / "user.pem"


def run(data, deny=False, command="cg-learning-data"):
    request = private(base / "operation", data)
    result = subprocess.run([binary / command, path, request], cwd=work, capture_output=True, timeout=30)
    assert result.returncode == (2 if deny else 0), (phase, command, result.stderr)
    if deny:
        assert not result.stdout
        return
    return json.loads(result.stdout)


def action(name, deny=False, target=scope, **params):
    return run(dict(scope=target, operation=dict(action=name, **params)), deny)


def signed(statement, signer):
    source = private(base / "confirm", statement)
    signature = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", signer, "-in", source])
    return dict(statement=statement, signature=list(signature))


if phase == "interrupt":
    adapters = "source lesson index feedback cache queue export publication audit backup external".split()
    retention = {name: dict(evidence_owner="operator", exception="pending",
                            physical_purge_by=None if name == "external" else 2000000000) for name in adapters}
    private(base / "old-admission", config)
    policy["lifecycle"] = dict(operator_key=key(operator), retention=retention)
    held = retention.pop("backup")
    private(Path(path), config)
    action("preview", deny=True)
    retention["backup"] = held
    policy["feedback"] = dict(user_key=key(user), styles=["concise"], corrections=False)
    private(Path(path), config)
    real_probe(path, binaries, True)
    preview = run(dict(operation="preview", proposal=dict(purpose="preference", style="concise")), command="cg-feedback")
    queued = dict(operation="apply", **signed(preview, user))
    run(queued, command="cg-feedback")
    private(base / "queued", queued)
    action("preview", deny=True, target="foreign")
    early = action("preview")
    target = early["statement"]["authority"]["target"]
    for adapter in ["cache", "queue", "publication", "backup"]:
        private(base / f".cg-{target}-{adapter}-{'1'*64}", queued if adapter == "queue" else {"pin": adapter})
    action("export", deny=True, manifest=early["manifest"])
    plan = action("preview")
    counts = plan["statement"]["counts"]
    assert counts["source"] == 5 and counts["feedback"] == 1 and counts["index"] == 4, counts
    assert counts["lesson"] >= 4
    assert any(edge["parents"] for edge in plan["statement"]["dependencies"])
    assert plan["statement"]["authority"]["retention"] == retention
    action("export", manifest=plan["manifest"])
    data = pub.read(base / f".cg-{target}-export-{plan['manifest']}")
    assert data["manifest"] == plan["statement"] and data["contract"] == "cg.export.v1"
    assert "concise" in str(data) and "test-only" not in str(data)
    assert "missing_validation" in str(data)
    action("fence", deny=True, **signed(plan["statement"], operator))
    statement = action("preview")["statement"]
    assert statement["counts"]["export"] == 1
    action("fence", deny=True, **signed(statement, user))
    approval = signed(statement, operator)
    private(base / "approved", approval)
    action("resume", deny=True, **approval)
    action("fence", deny=True, target="foreign", **approval)
    ack = action("fence", **approval)
    assert ack["suppressed"] and not ack["managed_cleanup"]
    assert action("fence", **approval) == ack
else:
    approval = pub.read(base / "approved")
    if phase == "restore":
        real_probe(path, binaries, False)
        private(Path(path), pub.read(base / "old-admission"))
        real_probe(path, binaries, False)
        private(Path(path), config)
        cache = base / f".cg-{approval['statement']['authority']['target']}-cache-{'1'*64}"
        private(cache, {"pin": "changed"})
        action("resume", deny=True, **approval)
        assert cache.exists()
        private(cache, {"pin": "cache"})
    receipt = action("resume", **approval)
    assert receipt["physical_purge"] == "pending" and receipt["unknown_horizons"] == 1
    assert receipt["managed_cleanup"] and receipt["suppressed"]
    assert scope not in str(receipt) and "concise" not in str(receipt)
    assert action("resume", **approval) == receipt
    remaining, = base.glob(".cg-*-*-*")
    assert "-backup-" in remaining.name

real_probe(path, binaries, False)
action("preview", deny=True)
run(pub.read(base / "queued"), deny=True, command="cg-feedback")
run(dict(operation="use", purpose="preference", task="later"), deny=True, command="cg-feedback")
print("Confirmed erasure phase", phase)
