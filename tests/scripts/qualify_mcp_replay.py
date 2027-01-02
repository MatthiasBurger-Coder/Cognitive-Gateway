#!/usr/bin/env python3
"""Native Linux replay of the built MCP and forensic executables (#395)."""
import hashlib
import json
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from qualify_forensic import enroll, invoke, save
from qualify_mcp_trace import response

LIFECYCLE = Path("tests/fixtures/local-mcp/lifecycle.jsonl")
SITUATION = Path("tests/fixtures/codex-v1/inline.situation.inspect.request.json")
BUILD = ("cargo build --offline --locked --jobs 1 --profile test "
         "--config profile.test.package.gateway-daemon.opt-level=0 "
         "-p gateway-daemon --bin cg-mcp --bin cg-forensic --message-format=json")
BLOCKED = ["session_execution_and_consent", "connector_timeout_and_unknown",
           "active_cancellation_and_recovery", "model_failure", "independent_effect",
           "natural_language_handoff", "installed_client"]


def require(condition):
    if not condition:
        raise ValueError("replay mismatch")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def revision():
    require(not subprocess.check_output(["git", "status", "--porcelain"]))
    return subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()


def install(root):
    build = subprocess.run(BUILD.split(), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                           check=True, timeout=1200)
    hashes = {}
    for line in build.stdout.splitlines():
        item = json.loads(line)
        if item.get("executable") and item["target"]["name"] in ("cg-mcp", "cg-forensic"):
            name = item["target"]["name"]
            path = root / name
            shutil.copyfile(item["executable"], path)
            path.chmod(0o700)
            with path.open("rb") as stream:
                hashes[name] = hashlib.file_digest(stream, "sha256").hexdigest()
    require(len(hashes) == 2)
    return hashes


def fixture(scope, admission):
    frames = [json.loads(line) for line in LIFECYCLE.read_bytes().splitlines()]
    frames[0]["params"]["clientInfo"]["version"] = "1"
    frames[5]["params"]["arguments"]["scope"] = scope
    # Match the admitted local read in gateway-daemon/tests/codex_isolation.rs.
    request = json.loads(SITUATION.read_bytes())
    document = request["input"]["situation"]["document"]
    encoded = json.dumps(document, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    ref = dict(id="situation-a", contract="cg.situation", contract_version="1.0",
               revision="7", digest="sha256:" + digest(encoded.encode()))
    resource = dict(schema_version="1.0", scope=scope, reference=ref, document=document,
                    provenance=[dict(reference=ref, source_id="source-a", source_revision="source-7",
                                     freshness="stale", sensitivity="CONFIDENTIAL", lineage=[])])
    config = json.loads(admission.read_bytes())
    config["mappings"][0]["resources"] = [resource]
    save(admission, config)
    request["input"]["situation"] = dict(kind="reference", reference=ref)
    for index, project, mode in [(6, "p", "DEVELOPMENT"), (7, "p", "HARDENING"),
                                 (8, "foreign", "DEVELOPMENT")]:
        args = dict(request, scope=dict(scope, project_id=project),
                    execution=dict(request["execution"], operating_mode=mode))
        frames.append(dict(jsonrpc="2.0", id=index, method="tools/call",
                           params=dict(name="cg_situation_inspect_v1", arguments=args)))
    return frames


def exchange(args, frames):
    replies = []
    with tempfile.TemporaryFile() as logs, subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=logs,
        env={}, bufsize=0,
    ) as child:
        try:
            for frame in frames:
                data = json.dumps(frame).encode() + b"\n"
                require(child.stdin.write(data) == len(data))
                if "id" not in frame:
                    continue
                reply = json.loads(response(child.stdout, 1_048_576))
                require(reply["jsonrpc"] == "2.0" and reply["id"] == frame["id"])
                replies.append(reply["result"])
            child.stdin.close()
            require(child.wait(timeout=5) == 0 and not child.stdout.read(1))
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
        require(logs.tell() <= 1_048_576)
        logs.seek(0)
        return replies, [json.loads(line) for line in logs]


def check_spans(request, names, outcome):
    require(not any(request[k] for k in ("incomplete", "duplicate", "conflict")))
    events = request["events"]
    operations = names.split()
    require(operations.count("delivery") == 1 and len(events) == 2 * len(operations))
    parents = {
        "delivery": None,
        "worker": "delivery",
        "handle": "worker" if "worker" in operations else "delivery",
        "dispatch": "handle",
        "tool": "handle",
        "facade": "tool",
        "output_check": "tool",
    }
    stack, opened = [], []
    for sequence, row in enumerate(events, 1):
        require(row["context"] == request["context"] and row["sequence"] == sequence)
        if row["outcome"] is None:
            require(row["elapsed_us"] is None and row["span"] == sequence)
            require(row["parent"] == (stack[-1]["span"] if stack else None))
            require(row["operation"] in parents)
            require(parents[row["operation"]] == (stack[-1]["operation"] if stack else None))
            opened.append(row["operation"])
            stack.append(row)
        else:
            require(stack)
            start = stack.pop()
            require(all(start[k] == row[k] for k in ("operation", "parent", "span")))
            require(type(row["elapsed_us"]) is int and row["elapsed_us"] >= 0)
            expected = "returned" if row["operation"] == "output_check" else outcome
            require(row["outcome"] == expected)
    require(not stack and opened == operations)
    first = next((e["sequence"] for e in events if e["outcome"] not in (None, "returned")), None)
    require(request["first_failure"] == first)


def replay(root):
    args, scope, task, admission, trace = enroll(root, root, "codex")
    frames = fixture(scope, admission)
    baseline, control = exchange(args[:args.index("--method-log")], frames)
    require(len(control) == len(baseline) and all(
        row.get("event") == "local_call_finished" and "span" not in row for row in control))
    replies, logs = exchange(args, frames)
    require(len(replies) == len(baseline) == 9)
    methods = [row for row in logs if "span" in row]
    deliveries = [row for row in logs if row.get("event") == "local_call_finished"]
    require(len(deliveries) == len(replies) and len(logs) == len(methods) + len(deliveries))
    segment = trace.read_bytes()
    require(not trace.stat().st_mode & 0o077 and len(segment) <= 1_048_576)
    require([json.loads(line) for line in segment.splitlines()] == methods)
    profile = dict(version=1, assignment=task, client="codex", admission=str(admission),
                   workspace=str(root), trace=str(trace), revoked=False,
                   trace_sha256=digest(segment), expires_at=int(time.time()) + 120)

    def project(**changes):
        return invoke(root / "cg-forensic", save(root / "profile", profile | changes))

    case = project()
    repeat = project()
    require(case.returncode == repeat.returncode == 0 and repeat.stdout == case.stdout)
    for wrong in [dict(revoked=True), dict(trace_sha256="0"*64),
                  dict(assignment=dict(task, scope="other")), dict(client="pi")]:
        denied = project(**wrong)
        require(denied.returncode == 2 and not denied.stdout)
    groups = json.loads(case.stdout)["requests"]
    require(len(groups) == 8 and len({r["context"]["instance"] for r in groups}) == 1)
    require(all(r["context"]["attempt"] == task["attempt"] for r in groups))
    require([e for r in groups for e in r["events"]] == methods)
    by_request = {r["context"]["request"]: r for r in groups}
    require(len(by_request) == len(groups))
    checks = []
    seen = set()
    for frame, baseline_reply, reply, delivery, original in zip(
            (f for f in frames if "id" in f), baseline, replies, deliveries, control, strict=True):
        correlation = reply["_meta"].pop("cg/correlation_id")
        require(baseline_reply["_meta"].pop("cg/correlation_id") == original["correlation_id"])
        require(original["failure_class"] == delivery["failure_class"])
        require(original["delivery"] == "accepted")
        require(baseline_reply == reply and delivery["correlation_id"] == correlation)
        require(delivery["delivery"] == "accepted")
        require(re.fullmatch(r"cg-[0-9]+-[0-9]+-[1-9][0-9]*", correlation))
        request = int(correlation.rsplit("-", 1)[1])
        require(request not in seen)
        seen.add(request)
        rpc = frame["id"]
        expected = {4: ("unsupported", "CG_UNSUPPORTED_CAPABILITY", "application", "failed"),
                    6: ("ok", None, "none", "returned"),
                    7: ("denied", "CG_POLICY_DENIED", "policy", "denied"),
                    8: ("denied", "CG_SCOPE_DENIED", "policy", "denied")}
        names = "delivery handle" + (" dispatch" if rpc in (1, 2) else "")
        category, outcome, code = "none", "returned", None
        if rpc in expected:
            status, code, category, outcome = expected[rpc]
            envelope = reply["structuredContent"]
            require(envelope["status"] == status)
            if code:
                require(envelope["diagnostics"][0]["code"] == code)
            names = "delivery worker handle tool facade output_check"
        require(delivery["failure_class"] == category)
        if rpc == 8:
            require(request not in by_request)
        else:
            check_spans(by_request.pop(request), names, outcome)
        checks.append(dict(classification=category, method_trace=rpc != 8, delivery="accepted",
                           expected_code=code, operations=names.split() if rpc != 8 else []))
    require(not by_request)
    return dict(cases=checks, observed_events=len(methods), access_denials=4,
                effect_evidence="not_evaluated", blocked=BLOCKED)


def main():
    require(sys.platform == "linux")
    head = revision()
    with tempfile.TemporaryDirectory(dir=Path.home()) as private:
        root = Path(private)
        hashes = install(root)
        result = replay(root)
        require(revision() == head)
        print(json.dumps(dict(result, revision=head, binaries=hashes, build=BUILD,
                              fixtures={str(f): digest(f.read_bytes()) for f in
                                        [LIFECYCLE, SITUATION, Path("tests/fixtures/declarative-cli/intent.json")]},
                              qualification="local_mcp_fixture_only"), sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit("MCP replay incomplete. Check the trusted build, fixture and lifecycle.")
