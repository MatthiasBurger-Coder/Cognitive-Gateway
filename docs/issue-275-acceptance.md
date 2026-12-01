# Session clarification and consent acceptance (#275)

The requirement, architecture, automation and test reviews were performed as
four role passes by one agent. The starting revision was
`cc501f1`. The #272 command and checkpoint contracts, #273 coordinator, #188
completeness validator, and existing CG-09 consent records supply the
dependencies. The coordinator owns both pauses. EPIC-05 owns semantic
validation, CG-09 owns consent, and PostgreSQL retains the scoped state.
The reviewed interaction slice was ready for implementation on those
dependencies. The optional semantic host integration and the structured
launcher path have separate evidence below.

| ID | Requirement | Implementation | Automated evidence |
| --- | --- | --- | --- |
| 275-01 | Reject duplicate, expired and wrong-scope replies | `SessionAdmission`, the owner command ledger, and `SemanticQuestionSet` check owner, revision, pending ID, question ID, expiry and typed value scope. | `malformed_expired_and_changed_semantic_replies_leave_the_command_unconsumed`, `semantic_validation_obeys_the_deadline_at_start_recovery_and_reply_commit`, and the v2 contract suite. |
| 275-02 | Revalidate semantic input independently of consent | `SemanticClarificationPort` re-enters EPIC-05 with the authenticated reply. Resume requires the resolved field to match the supplied value. The next action still checks CG-09. | `semantic_reply_resumes_normal_compilation_and_requires_separate_action_consent` exercises the real completeness validator and CGSL frontend with a fixture host. `retained_reply_requires_current_host_and_validation_before_continue` exercises revalidation on continuation. |
| 275-03 | Invalidate old consent when the action basis or arguments change | `SessionCoordinator::execute` compares the granted and current artifact bindings. Connector preparation compares the ordered canonical request digests before approval and before dispatch. | `changed_artifact_authority_replaces_the_pending_consent_before_approval` and `exact_effect_claim_survives_restart_and_distinguishes_effect_uncertainty` check stale authorization, altered arguments before and after approval, expired consent and zero dispatch. |
| 275-04 | Retain denial and withdrawal | `PostgresSessionStore::issue` applies the operator decision under the scoped journal transaction. The optional target correlates the decision to the inspected pending binding. | `postgres_trusted_grants_preserve_denial_withdrawal_and_consumed_history`, `terminal_revocation_updates_authority_audit_without_revising_the_task`, and the CLI/MCP `test_denial_withdrawal_current_policy_and_unrelated_goal` scenario. |
| 275-05 | Preserve interaction and spent budgets on restart | `SessionCheckpoint` retains the pending plan or exact action, accepted semantic replies and budgets. The PostgreSQL wire restores the typed envelope, and journal append enforces budget continuity. | `postgres_reopens_semantic_interaction_and_preserves_a_consumed_budget` reopens the store twice. `journal_cannot_add_semantic_history_without_one_matching_pending_question` checks history integrity. The shared runtime suite covers reconnect and persisted consent. |

The semantic component fixture configures a trusted capture and compiler.
The shipped CLI and MCP host qualify the registered structured source-selection
and consent path. A shipped natural-language semantic host and live-effect
system acceptance belong to the broader EPIC-08 rollout. See the
[operator guide](shared-session-implementation.md#operator-authority-and-recovery)
and [arc42 runtime view](arc42/06-runtime-view.md#63-semantic-interpretation-flow-components-implemented-host-composition-partial).

## Reproduce

```bash
cargo +1.99.1 test -p gateway-application --test completeness --test interpretation --test session_contracts --test session_runtime --locked
bash tests/scripts/check-architecture.sh
python3 -m unittest discover -s tests/architecture -p 'test_*.py'
python3 -m unittest discover -s tests/contracts -p 'test_*.py'
RUSTUP_TOOLCHAIN=1.99.1 python3 tests/scripts/cognitive-test-host.py bash tests/scripts/qualify-shared-sessions.sh target/issue-275/ci-final
```

## Retained qualification

The 2026-12-01 run on Rust 1.99.1 and cargo-llvm-cov 0.9.1 passed 475
shared-suite Rust tests and nine direct CLI/MCP scenarios against disposable
PostgreSQL. Focused runs exercised the semantic validator, action binding
checks and fenced recovery. The final coverage report combines those runs
against the same production sources. All 17 files met the 95% shared-session
coverage gate. The coordinator measured 926 of 974 lines (95.07%), and both
semantic interaction modules measured 100%. The architecture guard, contract
suite, formatting and Clippy passed.

`target/issue-275/summary.json` binds the logs, executable hashes, final line
coverage report, transition transcript and verified evidence resource to the
workspace source hashes. The main run log includes the coverage check before
the additional recovery cases. `ci-fenced-recovery.log` records the successful
check against the combined coverage report.
