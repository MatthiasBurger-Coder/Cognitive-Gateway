# Operational observation inventory

Source and test baseline `9e4a7594bb8b7a9492fe878c24b51e7240a5e75c`.
See [ADR-033](adr/ADR-033-observability.md) for the placement decision.
Use the baseline when following line numbers. No runtime changes in #383.

## Crate graph

Direct normal workspace dependency edges from each `crates/gateway-*/Cargo.toml`.
Names omit the common `gateway-` prefix. The architecture guard also checks
development, build and target-specific dependencies.

| Crate | Depends on | Direct print, tracing or log sites in src |
|---|---|---|
| domain | none | 0. Explanation formatting builds a value in memory. |
| catalog-fs | domain | 0 |
| cgsl | domain | 0. Parser diagnostics remain caller data. |
| context | domain | 0 |
| policy | domain | 0 |
| process | domain | 0 |
| registry | domain | 0 |
| application | domain, context, process, policy, registry | 0. Owns the typed port. |
| daemon | application, catalog-fs, cgsl, context, domain, policy, process, registry | 60 non-fixture print sites and one qualification print |

## Direct output

This is the machine-readable macro inventory relative to
`crates/gateway-daemon/src/`. Preserve CLI stdout and protocol replies.
Review contextual stderr separately from user-requested output. The scan
counts source lines, including a test fixture. It does not expand macros,
inspect provider processes or establish that a path ran.

```json
{
  "bin/cg-edit.rs": [42,84],
  "bin/cg-feedback.rs": [7,12,16],
  "bin/cg-forensic.rs": [9,17,21],
  "bin/cg-invoke.rs": [30,54,63],
  "bin/cg-learning-data.rs": [7,12,16],
  "bin/cg-local.rs": [11,21,55],
  "bin/cg-mcp.rs": [15,21,45,151],
  "bin/cg-solver-profile.rs": [16,29,42,69,77],
  "bin/cg-verify-development.rs": [12,20,24,31,42,46,55,60,68],
  "bin/cg-verify/main.rs": [244,269,277,280,289,298],
  "bin/shared/local.rs": [11,116],
  "bounded_process.rs": [82,85,94],
  "main.rs": [4],
  "mcp_client/transport.rs": [328,353,379,392,406,411,514],
  "natural_language/transport/qualification.rs": [129],
  "registry_cli.rs": [47,53,58,62,67,73]
}
```

| Owner | Interpretation and migration |
|---|---|
| CLI | Keep help, requested inspections, reports, plans, registry output and bootstrap responses on their existing channels. Do not copy them into the event stream. Review forensic Debug formatting, solver messages, verifier case names and registry error text before #389 allows any equivalent diagnostic. |
| Worker and connector transports | Ten direct stderr sites in bounded_process and mcp_client/transport overlap lifecycle reporting. Replace job and process identifiers with permitted scoped references. Preserve timeout, launch denial and cleanup separately. |
| Qualification fixture | The natural-language fixture prints a synthetic profile and intent. Exclude it from production data collection. |
| Other writers | Preserve bin/cg-turn.rs:50 and declarative_cli/mod.rs:298,300 as response writers. bin/cg-conformance-mcp.rs:13–23 and bin/cg-github-mcp.rs:18–35 separate stdio from diagnostics. bin/cg-verify/main.rs:147 forwards a separate stream. Avoid a global stderr mirror. |

## Ownership and installed ingress

Paths below are relative to the named crate's `src/`. This is a source
trace of installable entry points. Live installation and default activation
require separate client evidence.

| Crate and source | Existing fact | Missing connection or invariant |
|---|---|---|
| daemon bin/cg-mcp.rs:10–21,105–144 → local_mcp/mod.rs:167–237 | Panic payload suppressed, diagnostic limits and opt-in method logging, optional assignment and private mirror, stdio serve | Check the actual launcher. A mirror is optional, never evidence of receipt. Reconcile open PR #521 against this implementation before adding another logger. |
| daemon local_mcp/runtime.rs:10,65–82,127,212 | Runtime limits, completion/failure/rejection/cancellation/timeout counters, safe response classification and local_call_finished | Preserve original correlation and accepted versus unknown delivery. The counter is local. No global latency histogram or durable proof. |
| daemon local_mcp/method_log.rs:18–19,51–86,111–151,214–245 | Queue of 256, 50 ms drain budget, nonblocking send, loss counter, method-only mirror and stderr. Drop distinguishes panic and unknown. | Record::Diagnostic accepts a JSON value alongside typed events. Narrow this seam before wider use. No tracing or log macro backend identified. |
| application observation.rs:15–74 | Assignment and client digest, instance, request, attempt, parent, span, local sequence, timing, outcome and ObservabilityPort | No general async propagation. Never equate Returned to a verified result. |
| application sessions/contracts.rs:36–48 and sessions/attempts.rs:53,80 | Principal, workspace, project, binding, session, run, command, dispatch, pending and record IDs, attempt evidence and diagnostics | Use a scoped join at the owner. Never emit raw IDs by default. Keep #278 session diagnostics distinct from evidence. |
| daemon session_store_observation_audit.rs:26–60,78–83 | Audit body, findings and record references | #390 must preserve the owner's record, including failures when logging is unavailable. |
| domain cg06_serialization.rs:739–790,908–913 and application connector_results.rs:44 | Separate wire provenance, evidence identity and normalized connector diagnostics | #228 owns normalization. Keep the provenance chain out of operational payloads. |
| cgsl parser.rs:25 and daemon model_adapters.rs:33, mcp_client/transport.rs:53–69 | Parser and adapter diagnostics, transport redactor | #362 owns natural-language diagnostics. #307 redaction is defense in depth. Do not pass through arbitrary messages. |
| application context.rs:10, worker_fabric.rs:20, experience_patterns.rs:85, offline_learning.rs:106 | Project configuration, worker and pattern metrics, dataset configuration | Keep business metrics and model observations separate from #393 service counters. No broad configuration dump. |
| daemon bin/cg-local.rs:10–55, bin/cg-prompt.rs:12 and repository scripts/codex_gateway_hook.py prompt_context | Local facade, protected prompt boundary and advisory hook | Preserve stdout framing. A hook result or dashboard stage cannot authorize an effect. |

Dependencies #307, #362, #278 and #228 were closed at inventory time.
Retain #322 release gates. #382 owns transport diagnostics, #378 consumes
authorized views and #628 needs independent participation records.

## Reproduction on native Linux

Use the pinned checkout and a separate output directory. Keep newly
created fixtures private. Compare every
path and line with the JSON above. The first query matches no tracing or
log calls. The second catches additional stream writers.

```sh
git rev-parse HEAD
umask 077
export CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
git grep -nE '(e?print(ln)?!|tracing::|log::(trace|debug|info|warn|error)!)' -- 'crates/*/src/*.rs'
git grep -nE 'stdout\(|stderr\(|writeln!|impl ObservabilityPort|set_hook' -- 'crates/*/src/*.rs'
cargo fmt --all --check
bash tests/scripts/check-architecture.sh
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --offline --locked -p gateway-daemon --lib local_mcp::method_log
cargo test --offline --locked -p gateway-daemon --test local_mcp --test codex_isolation
python3 tests/scripts/check-local-mcp-protocol.py
python3 tests/scripts/check-local-mcp-coverage.py --self-test
```

Observed baseline on native Linux. The initial isolation run inherited
umask 0002 and saw EOF at codex_isolation.rs:429. The same binary passed
with umask 077, as did a repeat via Cargo. Trust checks reject writable
ancestor directories (daemon trusted_file.rs:109–115). The protocol probe
requires the built cg-mcp binary. Neither environment issue justified
changing admission. The following counts are focused observations.

```json
{
  "revision": "9e4a7594bb8b7a9492fe878c24b51e7240a5e75c",
  "umask": "077",
  "method_log": {"passed": 3, "failed": 0},
  "local_mcp": {"passed": 8, "failed": 0},
  "codex_isolation": {"passed": 12, "failed": 0},
  "protocol": {"tools": 13, "provider_environment": false},
  "coverage_gate_self_test": "passed",
  "workspace_clippy": "passed"
}
```

Positive and negative oracles live in daemon tests/local_mcp.rs:76,97,347
and tests/codex_isolation.rs:242. Require a matching assignment, bounded
diagnostics and no canary echo. In local_mcp/method_log.rs:271,304,340
check disabled and saturated queues, interrupted writes, disk failure,
late results, rotation and permission changes. A dropped log must not
silently promote an unknown result. For coverage use the EPIC-04 local
MCP command in [the quality manifest](../tests/scripts/quality-gates.json)
with disposable PostgreSQL, preserving the 95% per-file floor.
