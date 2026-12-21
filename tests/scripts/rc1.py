"""RC1 inventory, regression runner and release decision. Run from repository root."""
import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
from datetime import datetime, timezone, date
from pathlib import Path

AUDIT = "8ad086774783fefe33e7c9bd0ad2447061810851"
APP = "crates/gateway-application/src/"
DAEMON = "crates/gateway-daemon/src/"
MODEL = "services/local-model/service.py:"
PROJECT = "MatthiasBurger-Coder/Cognitive-Gateway"
REPO = "https://github.com/" + PROJECT
# Issue, priority, boundary, audit location, fix, suite, mandatory test, residual risk.
MATRIX = [
    (307, 0, "Secrets", APP+"codex/security.rs:7", "a218c18", "application",
     "hardening_corpus_covers_variations_malformed_payloads_and_aggregate_limits", "Novel credential encodings"),
    (308, 0, "Permissions", DAEMON+"bin/cg-mcp.rs:32", "528203c", "daemon",
     "private_input_rejects_foreign_owner_and_unsafe_modes", "Unsupported ACL platforms"),
    (309, 0, "Consent", APP+"sessions/authority.rs:27", "677fe0e", "session_contracts",
     "consent_verification_rejects_tampering_expiry_foreign_authority_and_replay", "Compromised signing authority"),
    (310, 1, "Runtime", DAEMON+"local_inference.rs:54", "c254c5d", "daemon",
     "isolated_curl_transport", "Explicit proxy trust"),
    (311, 1, "Runtime", DAEMON+"local_inference.rs:80", "ae5101b", "local_inference",
     "bounded_inference_under_load", "Capacity exhaustion within limits"),
    (312, 1, "DB", DAEMON+"cognitive_store.rs:29", "9226317", "daemon",
     "network_defaults_to_verified_tls", "Operator CA rotation"),
    (313, 1, "DB", DAEMON+"cognitive_store.rs:35", "e9e3ebc", "quality",
     "test-database-migrations.py", "Migration role custody"),
    (314, 1, "Identity", APP+"connector_manifest.rs:261", "f4836a8", "connector_manifest",
     "authenticated_manifest_evidence_rejects_rewrites_replay_and_retired_keys", "Shared key custody and same-domain rollback"),
    (315, 1, "Transport", DAEMON+"local_mcp/transport.rs:121", "a8bfe30", "daemon",
     "only_a_strictly_pre_deadline_ack_is_accepted", "Unknown delivery needs reconciliation"),
    (316, 2, "Transport", DAEMON+"local_mcp/mod.rs:18", "cf97e8c", "daemon",
     "complete_oversized_frames_and_oversized_writes_are_denied_before_io", "Deployment frame sizing"),
    (317, 1, "Runtime", DAEMON+"bounded_process.rs:77", "051cf42", "daemon",
     "unavailable_user_namespace_prevents_bootstrap", "Host namespace policy"),
    (318, 2, "Architecture", "crates/gateway-registry/src/lib.rs:905", "d2aeac2", "dependencies",
     "test_catalog_adapter_is_dev_only_and_core_has_no_direct_io", "New adapter dependencies"),
    (319, 2, "Architecture", APP+"parallel_execution.rs:800", "7434f08", "context_application",
     "replay_folds_reverse_completion_and_retries_only_transient_failure", "Executor capacity"),
    (320, 3, "Architecture", "crates/gateway-workflow/src/lib.rs:4", "d32e5be", "dependencies",
     "test_retired_workflow_crate_cannot_return_as_member_or_dependency", "Downstream API migration"),
    (321, 3, "Architecture", ".gitattributes:1", "2d9fd08", "format",
     "test_mixed_index_hidden_by_clean_worktree", "Local hook bypass"),
    (322, 0, "Release", ".github/workflows/rust.yml:1", "HEAD", "rc1",
     "test_false_green", "Repository review and CI trust"),
    (365, 1, "Model exposure/auth", MODEL+"420", None, "probe", "bind", "Remote unauthenticated inference"),
    (365, 1, "Model concurrency", MODEL+"420", None, "probe", "threads", "Unbounded request threads"),
    (365, 1, "Registry contention", MODEL+"385", None, "probe", "lock", "Inference under exclusive lock"),
    (365, 1, "HTTP status", MODEL+"390", None, "probe", "status", "Server faults reported as client errors"),
    (381, 2, "Toolchain", "README.md:29,Cargo.toml:18", "HEAD", "rc1", "test_toolchain_contract", "Toolchain or lockfile drift"),
]


def msrv():
    return tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["rust-version"]


def toolchain_contract(root=Path(".")):
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    version = workspace["package"]["rust-version"]
    readme = (root / "README.md").read_text(encoding="utf-8")
    if re.findall(r"With Rust ([\d.]+) or newer", readme) != [version]:
        return False
    toolchain = tomllib.loads((root / "rust-toolchain.toml").read_text(encoding="utf-8"))
    if toolchain["toolchain"]["channel"] != version:
        return False
    builder = (root / "Dockerfile").read_text(encoding="utf-8").splitlines()[0]
    if builder != f"FROM rust:{version}-slim AS builder":
        return False
    for member in workspace["members"]:
        manifest = tomllib.loads((root / member / "Cargo.toml").read_text(encoding="utf-8"))
        if manifest["package"].get("rust-version") != {"workspace": True}:
            return False
    return True


def probes():
    source = Path("services/local-model/service.py").read_text(encoding="utf-8")
    return {
        "bind": "0.0.0.0" in source,
        "threads": "ThreadingHTTPServer((" in source,
        "lock": "with Registry().locked() as registry:\n                self.respond(200, operation(registry))" in source,
        "status": "OSError) as error:\n            self.respond(400" in source,
    }


def command(suite, names):
    if suite in ("dependencies", "format", "rc1"):
        return [sys.executable, "-m", "unittest", "discover", "-v", "-s", "tests/architecture",
                "-p", f"test_{suite}.py"]
    # Run the full v1 corpus alongside the required HARD-08 evidence test.
    if suite == "connector_manifest":
        return ["cargo", "test", "--locked", "-p", "gateway-application", "--test", suite]
    package = "daemon" if suite in ("daemon", "local_inference") else "application"
    target = ["--lib"] if suite == package else ["--test", suite]
    return ["cargo", "test", "--locked", "-p", "gateway-"+package, *target, "--", *names]


def passed(output, name):
    return bool(re.search(rf"^(?:test (?:\w+::)*{name}|{name} \([^\n]+\)) \.\.\. ok$",
                          output, re.MULTILINE))


def regressions():
    results = {}
    for suite in sorted({row[5] for row in MATRIX} - {"probe", "quality"}):
        names = [row[6] for row in MATRIX if row[5] == suite]
        try:
            proc = subprocess.run(command(suite, names), stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True, timeout=1200)
        except (OSError, subprocess.TimeoutExpired) as error:
            print(suite, error, flush=True)
            continue
        print(proc.stdout, flush=True)
        for name in names:
            results[name] = proc.returncode == 0 and passed(proc.stdout, name)
    return results


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def approved(key, record):
    """Match the exact exception to an approved review in this repository."""
    match = re.fullmatch(re.escape(REPO) + r"/pull/([1-9]\d*)#pullrequestreview-([1-9]\d*)",
                         record["approval"])
    if not match:
        return False
    pr, review = match.groups()
    path = f"repos/{PROJECT}/pulls/{pr}/reviews/{review}"
    try:
        response = subprocess.run(["gh", "api", path], capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return False
    if response.returncode:
        return False
    data = json.loads(response.stdout)
    line = f"RC1 full {key} {record['expires']} {record['controls']}"
    return (data["state"] == "APPROVED" and data["user"]["login"] == record["owner"]
            and data["submitted_at"][:10] == record["approved"]
            and line in data["body"].splitlines())


def waiver_valid(key, record, owner, today):
    try:
        start = date.fromisoformat(record["approved"])
        end = date.fromisoformat(record["expires"])
        return (isinstance(owner, str) and owner.strip() and record["owner"] == owner and start <= today < end
                and isinstance(record["controls"], str)
                and bool(record["controls"].strip()) and approved(key, record))
    except (ValueError, KeyError, TypeError):
        return False


def implementation(fix):
    commit = git("rev-parse", "--verify", fix+"^{commit}")
    subprocess.run(["git", "merge-base", "--is-ancestor", commit, "HEAD"], check=True)
    return commit


def decide(results, quality, observed, policy, today):
    rows, blockers = [], []
    for issue, priority, boundary, location, fix, suite, test, risk in MATRIX:
        key = f"HARD-{issue-306:02}" if issue <= 322 else ("HARD-18" if issue == 381 else "HARD-17-"+test)
        evidence = results.get(test) is True
        if suite == "quality":
            evidence = quality
        if suite == "probe":
            evidence = observed.get(test) is True
        state = "confirmed" if suite == "probe" and evidence else "reported"
        commit = None
        if fix:
            commit = implementation(fix)
            state = "validated" if evidence and quality else "fixed"
        waiver = policy["waivers"].get(key)
        owner = policy["owners"].get(key)
        accepted = priority == 1 and waiver_valid(key, waiver, owner, today)
        if priority <= 1 and state != "validated" and not accepted:
            blockers.append(key)
        rows.append(dict(id=key, issue=f"{REPO}/issues/{issue}", priority=f"P{priority}",
                         boundary=boundary, source=location, implementation=commit, suite=suite,
                         test=test, evidence=evidence, state=state, residual_risk=risk,
                         owner=owner, waiver=waiver, accepted=accepted))
    if not quality:
        blockers.append("quality")
    return rows, blockers


def toolchain_builds():
    version = msrv()
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return {version: os.environ.get("MSRV_BUILD") == "success",
                "stable": os.environ.get("STABLE_BUILD") == "success"}
    builds = {}
    for channel in (version, "stable"):
        try:
            compiler = subprocess.check_output(["rustc", "+"+channel, "-V"], text=True, timeout=60)
            if compiler.split()[1] != version:
                print(f"Expected Rust {version}, got {compiler.strip()} for {channel}", flush=True)
                builds[channel] = False
                continue
            subprocess.run(["cargo", "+"+channel, "build", "--locked", "--workspace"],
                           timeout=1200, check=True)
            builds[channel] = True
        except (OSError, subprocess.SubprocessError) as error:
            print(error, flush=True)
            builds[channel] = False
    return builds


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--quality", required=True, choices=["success", "failure", "cancelled", "skipped"])
    parser.add_argument("--run", required=True)
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--output", type=Path, default=Path("rc1.json"))
    args = parser.parse_args()
    policy = json.loads(Path("docs/rc1-policy.json").read_text(encoding="utf-8"))
    token = os.environ.pop("GH_TOKEN", None)
    results = regressions()
    builds = toolchain_builds()
    results["test_toolchain_contract"] = (
        results.get("test_toolchain_contract") is True and toolchain_contract()
        and builds.get(msrv()) is True and builds.get("stable") is True
    )
    if token:
        os.environ["GH_TOKEN"] = token
    now = datetime.now(timezone.utc)
    rows, blockers = decide(results, args.quality == "success", probes(), policy, now.date())
    failed = [row["id"] for row in rows if row["suite"] != "probe" and not row["evidence"]]
    report = dict(version=1, profile="full", audit=AUDIT, epic=306, related=[223, 271, 357],
                  mode="release" if args.release else "regression",
                  candidate=git("rev-parse", "HEAD"), run=args.run, timestamp=now.isoformat(),
                  quality=args.quality, toolchain_builds=builds, findings=rows, blockers=blockers, regressions=failed,
                  decision="BLOCK" if blockers or failed else "ELIGIBLE")
    args.output.write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    print(report["decision"], "blockers", blockers, "failed regressions", failed)
    return int(bool(failed or args.quality != "success" or (args.release and blockers)))


if __name__ == "__main__":
    sys.exit(main())
