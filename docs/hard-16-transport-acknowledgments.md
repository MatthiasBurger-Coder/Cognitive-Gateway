# HARD-16 evidence matrix for HARD-09

[Timeout and acknowledgment issue #315](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/315)
contributes to [RC1 gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
See the [transport decision](arc42/08-crosscutting-concepts.md#mcp-acknowledgment-and-recovery-decision-hard-09-315)
and [operator recovery procedure](codex-runtime.md#late-or-missing-acknowledgments-hard-09).

| Risk | Regression evidence |
| --- | --- |
| Late success | `only_a_strictly_pre_deadline_ack_is_accepted` checks the nanosecond before, at and after expiry without sleeping. |
| Retry consumes a stale reply | `late_or_dropped_ack_fences_writer_until_reconnect` rejects a second send and exercises a new stream. `duplicate_ack_cannot_complete_the_next_operation` checks peer RPC IDs. |
| Blocked or lost response | `check-local-mcp-protocol.py` starts cg-mcp with a full POSIX pipe and checks one unknown delivery and terminal timeout. `lost_success_response_counts_as_one_transport_failure` checks accounting. |
| Cancellation or uncertain dispatch | `lost_completion_cancellation_panic_and_timeout_replies_never_restart_work` checks the invocation barrier. `uncertain_mutation_timeout_requires_reconciliation_even_with_provider_idempotency` checks that the connector does not replay. |
| Duplicate persistence across restart | `installed_before_lost_client_reply_recovers_actual_committed_bytes_without_reacquisition` reconnects to PostgreSQL. `installed_recovery_preserves_the_connector_claim_after_a_lost_reply` rejects a new command without additional wire traffic. |
| Lost effect acknowledgment | `installed_mutation_with_a_physically_lost_reply_remains_unknown` and `installed_effect_recovery_fences_crashes_and_reconciles_only_a_durable_acknowledgement` exercise lost responses, crashes and separate reconciliation. |

## Local verification

On native Linux, 207 daemon library tests, 6 local MCP tests, 29 MCP client
tests and 4 targeted PostgreSQL recovery tests passed. The independent
checker exercised 13 tools and blocked stdout. Both 95% per-file coverage
gates passed using the disposable PostgreSQL host for the commands in
`tests/scripts/quality-gates.json`. Local transport covered 156/159 lines,
runtime 559/576 and client protocol 324/337. The Windows-mounted fixture
checkout failed session admission with `CG_INVALID_INPUT`. Use native Linux
fixtures to reproduce these recovery results.

## Reproduce from a native Linux checkout

```sh
cargo test --locked -p gateway-daemon --lib --test local_mcp --test mcp_client --no-fail-fast
python3 tests/scripts/check-local-mcp-protocol.py
CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/cognitive-test-host.py --   cargo test --locked -p gateway-daemon --test complete_before_sessions --   lost_reply effect_recovery lost_client_reply --test-threads=1
cargo fmt -p gateway-daemon -- --check
cargo clippy --locked -p gateway-daemon --tests -- -D warnings
python3 -m unittest discover -s tests/architecture -p test_local_mcp_boundary.py
```

The stderr event adds `delivery`. Consumers with strict field lists must
accept the new field. JSON-RPC envelopes and durable journal schemas are
unchanged. A late write can reach a peer and a remote mutation may outlive
the caller. The local adapter cannot guarantee exactly-once execution.
PR, CI, merge and human product, architecture and QA/security approvals
remain release requirements.
