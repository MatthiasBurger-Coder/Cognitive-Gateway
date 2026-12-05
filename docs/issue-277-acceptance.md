# Aggregate session limits (#277)

Requirement, architecture, automation and test role passes used the
`383b471` baseline. #273 provides the coordinator and installed CLI/MCP
composition. #276 provides the PostgreSQL journal, CG-29 ownership fence and
separate connector readback claim. The scope covers the native structured
session path with controlled providers. #279 owns full system qualification.

| ID | Requirement | Production path | Automated evidence |
| --- | --- | --- | --- |
| 277-01 | Aggregate nested usage across phases and restart | The coordinator debits one append-only ledger for Connector Before, a single CG-28A attempt and the effect/readback budget. An adapter can subdivide only its phase allowance. PostgreSQL commits the reservation before transport. | `installed_model_budget_is_cumulative_across_steps_and_restart`, resource ledger and MCP budget boundary tests, two-step workflow |
| 277-02 | Bound unknown usage or refuse dispatch | The installed model adapter matches a trusted cost unit. The ledger permanently retains the token, byte and price ceilings independent of provider reports. Missing connector quotes and unsupported repair/worker capabilities are refused. | `installed_session_model_denies_stale_profiles_and_unverified_model_output`, `installed_session_model_uses_reloaded_before_and_journals_one_verified_proposal`, scalar quote and resource tests |
| 277-03 | Cancel later dispatch and preserve uncertain effects | Cancel commits a new fence. The model HTTP adapter checks the live claim while waiting. The native MCP connector checks fresh authority during bounded I/O and before sends. A released mutation keeps its original identity and uncertainty. | `installed_model_cancel_interrupts_the_provider_wait_and_retains_usage`, `authorized-effect-cancel-after-claim`, existing effect-recovery and lost-response tests |
| 277-04 | Stop without progress | Reissuing an expired or stale interaction and retrying compiler verification consume the persisted retry count. The connector workflow advances through a fixed sequence only after a correlated After and cannot retry an uncertain effect. The deadline bounds the whole run. | `expired_questions_are_renewed_only_by_explicit_recovery`, `oscillating_consent_authority_stops_at_the_retry_limit`, `interrupted_artifact_verification_stops_at_the_cumulative_retry_limit`, monotonic deadline and lost-effect tests |
| 277-05 | Bound concurrent sessions | PostgreSQL enforces a per-scope cap of eight dispatch claims in the same transaction that checks revision and fence. Refused claims leave the revision, command ID and budget unchanged. | `scope_dispatch_backpressure_leaves_the_refused_claim_retryable` against disposable PostgreSQL |

## Operational behavior

`CG_LIMIT_EXCEEDED` covers an unaffordable reservation or a full scope pool.
A refusal before commit leaves the session at the same revision. A timed-out
or no-progress run settles as `failed` when Continue or trusted recovery can
establish that no effect is outstanding. `CG_EXPIRED_INTERACTION` identifies
stale pending data. `CG_STALE_REVISION` can occur when an in-flight call loses
its fence to cancellation or recovery. Inspect the original command and
session after a lost response. Connector mutation activity without a
confirmed result stays `outcome_unknown`.

Upgrade readers and writers sharing a session journal together. Existing
checkpoints and connector reservation digests remain readable. A session
started with a legacy zero model allowance cannot make a new model dispatch.
An already retained proposal remains inspectable and its effect stays subject
to current policy, consent, expiry, budget and fence. Set model ceilings and a
matching cost unit when registering future model-capable sessions.
The deployment and configured limits are described in the
[operator guide](shared-session-implementation.md#session-limits-and-backpressure).

## Reproduce

```bash
RUSTUP_TOOLCHAIN=1.99.1 python3 tests/scripts/cognitive-test-host.py \
  bash tests/scripts/qualify-shared-sessions.sh target/issue-277/shared
bash tests/scripts/check-architecture.sh
python3 -m unittest discover -s tests/architecture -p 'test_*.py'
python3 -m unittest discover -s tests/contracts -p 'test_*.py'
```

## Qualification result

The PostgreSQL 16 qualification passed 493 Rust tests and
nine CLI/MCP scenarios. The gate passed all 27 production files.
The lowest line coverage was 95.16% (982/1032 in
`coordinator.rs`). The fixture sent one model request before the restarted
second step hit the aggregate budget. Cancellation preserved that attempt's
full reservation and the run stopped while the controlled provider still held
its reply. Profiles with missing or mismatched price units sent zero model
requests. The five connector crash and recovery cases retained their original
dispatch and usage.

The [qualification manifest](issue-277-qualification.json) binds the executable
and fixture results to source and artifact hashes. Raw reports are in
`target/issue-277/shared`. The final `session_runtime` suite was also executed
after adding the consent oscillation and expired Start tests. Its profiles
are included in the coverage report. The architecture guard, 117 architecture
regressions with one platform skip, all 28 contract tests, formatting and
Clippy passed.
