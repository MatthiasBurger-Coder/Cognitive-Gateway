# EPIC-08.07 operational session qualification (#278)

The inspected baseline is `03085cf1e99ac501927323d7490d43859f93286a`.
The #278 candidate also includes the local installer, container, operator
trace, qualification fixtures and documentation changes. One reviewer
performed the requirements, architecture, automation and evidence passes.

## Delivery decision

**Status: QUALIFIED for the registered structured operational profile.** The registered
structured task has a single Rust owner. The existing `cg-local` and `cg-mcp`
entrypoints reach `admit_local`, `LocalApplication`, the shared session
coordinator and the PostgreSQL journal. Status and result use v2 inspection.
Explain uses the existing interaction snapshot and the new read-only operator
trace. The frozen v1 and v2 tool catalogs retain their existing contract.

The dependencies are available for this structured profile. #275 provides the
durable question and consent checks. #276 provides journal, fencing and
recovery. #277 provides cumulative budget and cancellation. The local installation, container, executable tests and coverage are
bound to the candidate in the [qualification report](issue-278-qualification.json). Complete
live external effects and approved procedure reuse remain separate #279 criteria.

## Requirement-to-evidence matrix

| ID | Requirement | Production path and owner | Verification | Status |
| --- | --- | --- | --- | --- |
| 278-01 | Fresh scoped Linux and WSL 2 container installations can complete the structured task | `install/linux-cli.sh --with-sessions` and root `Dockerfile` package `cg-local` and `cg-mcp`. Both project the shared v2 application and verified evidence resource. | Native installation and `test_baseline_cli_mcp_restart_verified_evidence_and_replay`. The same test runs inside the local container image via the packaged stdio and CLI entrypoints. | VERIFIED |
| 278-02 | Health differs from qualified readiness | MCP transport health and admission check report different parts of the runtime. Qualified readiness requires a real execution of the registered structured task and its verified evidence receipt. | `test_transport_health_does_not_require_a_working_session_store` proves transport remains healthy while session inspect returns `CG_STORAGE_UNAVAILABLE`. The walkthrough proves scoped capability readiness. | VERIFIED |
| 278-03 | Trace task, step, model, tool and evidence without secret payloads | The daemon's `inspect-trace` operator decision loads the owner-scoped checkpoint and projects its allowlisted metadata. It reuses existing issuer, scope, output and storage checks. | The two-step model/effect fixture compares the trace with both validated journal steps, asserts the complete field allowlist, and checks for zero new wire calls or journal changes. The structured walkthrough verifies an artifact trace and rejects a revoked issuer. | VERIFIED |
| 278-04 | Demonstrate shutdown, restart and database recovery | Private stdio EOF detaches observation. PostgreSQL holds checkpoints independently of both frontends. Restore into an isolated database under a new private connection file. | `test_backup_restore_and_version_checks_preserve_scoped_session` closes MCP, dumps and restores PostgreSQL, restarts the server and checks identical session state, budget and evidence after reconnect. The existing failure-after-artifact-commit test exercises recovery and fencing. | VERIFIED |
| 278-05 | Preserve version and authority checks across an upgrade | v2 request decoding and current Rust admission protect reads, commands and operator access. The stored schema stays with the shared coordinator. | The restore fixture can create the session with the previous `cg-local` and read it with the replacement binaries. It checks stale revision, foreign scope, unsupported wire version and revoked issuer. | VERIFIED |
| 278-06 | Gate changed production code and retain evidence | Existing shell verification and architecture checks plus the shared-session per-file ≥95% coverage gate. | `tests/scripts/check-session-runtime-coverage.py` includes the trace module. See the [operator guide](session-operations.md) for executable qualification commands and the [retained qualification report](issue-278-qualification.json) for status and source bindings. | VERIFIED |

The trace is an operator-only read path. The current credential and admission
rules apply at both ends of each inspection. The projection preserves an
explicit absent entry for a step without a model or connector effect.

Roll back both session binaries together. Preserve Git definitions, admission,
database backups and journal data. Rehearse restoring a separate PostgreSQL
database before changing the production connection. Reject qualification if a
fixture skipped database setup, the tool or DB image differs from the recorded
identity, a release check fails, or the artifacts lack revision bindings.

The shared gate passed 494 Rust tests and 11 CLI/MCP tests. All 28
covered production files meet the 95% threshold. Logs and receipts are under
`target/issue-278/`.
