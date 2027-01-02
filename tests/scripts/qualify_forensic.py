"""Linux operator qualification with synthetic assignments, never installed-client evidence."""
import hashlib
import json
import select
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def save(path, value):
    path.write_text(json.dumps(value), encoding="utf-8")
    path.chmod(0o600)
    return path


def invoke(*args, data=b""):
    return subprocess.run(args, input=data, capture_output=True, timeout=10, env={})


def enroll(binaries, root, launcher):
    assignment = dict(
        owner=dict(principal="operator", workspace="w", project="p", binding="b",
                   client_owner="owner"),
        scope="scope", session="task", run="run-task", revision=2, policy="a"*64,
        reader_account=7, verifier_app=15368, check_suite=99, repository=11,
        issue=522, pull=12, base="1"*40, head="2"*40, tree="3"*40, merge="6"*40,
        paths=["file"], workflow=14, workflow_path=".github/workflows/test.yml",
        workflow_blob="4"*40, ci_run=15, attempt=2, jobs=["test", "architecture", "ci"])
    intent = json.loads(Path("tests/fixtures/declarative-cli/intent.json").read_text())
    sessions = dict(enabled=True, issuers=["operator"], store_file=str(root / "unused"),
                    intent=intent, execution=dict(mode="DEVELOPMENT", profile="FULL_PATH"),
                    max_actions=3, max_retries=1, ttl_ms=60000, consent_required=True)
    mapping = dict(repository=str(root), canonical_scope="scope", principal="operator",
                   session_id="owner", revision="r1", resources=[], sessions=sessions,
                   scope=dict(workspace_id="w", project_id="p", binding_id="b"))
    admission = save(root / "admission", dict(schema_version=1, mappings=[mapping]))
    trace = root / launcher
    args = [binaries / "cg-mcp", "--client-name", launcher, "--client-version", "1",
            "--principal", "operator", "--workspace", "w", "--project", "p",
            "--binding", "b", "--admission", admission, "--cwd", root,
            "--repository", root, "--session", "owner", "--method-log", trace,
            "--method-assignment", save(root / "assignment", assignment)]
    return args, mapping["scope"], assignment, admission, trace


def qualify(binaries, root, launcher):
    client = "codex" if launcher == "codex-mcp-client" else launcher
    args, scope, assignment, admission, trace = enroll(binaries, root, launcher)
    # Invalid request before initialization still crosses the worker boundary.
    frame = dict(jsonrpc="2.0", id="canary-id", method="tools/call",
                 params=dict(name="canary-tool", arguments=dict(scope=scope, input="canary-input")))
    with subprocess.Popen(args, env={}, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as proc:
        proc.stdin.write(json.dumps(frame).encode()+b"\n")
        proc.stdin.flush()
        # Closing stdin during handoff would request cancellation.
        if not select.select([proc.stdout], [], [], 5)[0]:
            proc.kill()
            raise TimeoutError("no MCP reply")
        reply = proc.stdout.readline()
        extra, errors = proc.communicate(timeout=5)
        assert proc.returncode == 0 and not extra and "error" in json.loads(reply), proc.returncode
    assert b"canary" not in errors + trace.read_bytes()
    view = dict(version=1, assignment=assignment, client=client, admission=str(admission),
                workspace=str(root), trace=str(trace), revoked=False,
                trace_sha256=hashlib.sha256(trace.read_bytes()).hexdigest(),
                expires_at=int(time.time())+60)

    def project(**changes):
        return invoke(binaries / "cg-forensic", save(root / "profile", view | changes))

    result = project()
    assert result.returncode == 0 and b"canary" not in result.stdout, result.stderr
    assert result.stdout == project().stdout
    case = json.loads(result.stdout)
    request, = case["requests"]
    assert request["first_failure"] and not request["incomplete"]
    assert any(e["operation"] == "worker" for e in request["events"])
    for denied in [project(revoked=True), project(expires_at=0),
                   project(client="pi" if client == "codex" else "codex"),
                   project(trace=str(root / "missing")),
                   project(assignment=assignment | {"scope": "foreign"})]:
        assert denied.returncode == 2 and not denied.stdout
    print(launcher, "fixture", len(request["events"]), "events, first failure",
          request["first_failure"], "access and missing-trace controls passed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    with tempfile.TemporaryDirectory(dir=Path.home()) as private:
        for name in ("pi", "codex", "codex-mcp-client"):
            qualify(Path(sys.argv[1]).resolve(), Path(private), name)
