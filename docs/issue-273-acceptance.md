# Trusted Rust session coordinator acceptance (#273)

The review covers the registered context-artifact task and the composition
boundaries of the optional routes. ADR-021 assigns session lifecycle to
`SessionCoordinator`. The acceptance scope follows the registered artifact goal
in the shared contract. The same agent reviewed requirements, architecture,
launcher wiring and test evidence.

All five criteria passed on 2026-11-30 against runtime source revision
`5152c0d1054876a2acd73621482da5ab262da351` with the expanded executable
fixtures in `tests/codex-local/test_sessions.py`.

| ID | Requirement | Production implementation | Automated verification |
| --- | --- | --- | --- |
| 273-01 | Complete a deterministic structured task without a model | `cg-mcp` and `cg-local` both enter `LocalApplication`, then `SessionCoordinator`. The configured task uses CG-10, PostgreSQL and CG-14. | `test_baseline_cli_mcp_restart_verified_evidence_and_replay` runs both executables against PostgreSQL, reads the goal receipt after reconnect and checks that separate runs produce the same canonical artifact digest. |
| 273-02 | Recompile current authority for every dispatch | `LocalSessionHost::prepare` reloads scoped admission and resolves current inputs. The coordinator rechecks Process/Policy and live consent after reservation and verifies the artifact with fresh inputs. Optional proposal and connector phases recheck live definitions at their fenced dispatch boundaries. | `current_inputs_policy_authority_and_deadline_are_checked_after_reservation`, `test_denial_withdrawal_current_policy_and_unrelated_goal` and `installed_effect_denials_never_send_the_mutating_call` exercise revoked or changed authority. The MCP executable test changes policy while the client stays connected and checks that the journal stays at its pre-dispatch revision. |
| 273-03 | Reuse planning, resolver, Process/Policy and Context semantics | `ClosedLoop` delegates to the declarative planning service. `LocalSessionHost` reloads the pinned plan for the declarative resolver. The coordinator delegates gating and compilation to `PolicyApplication` and `ContextApplication`. | `check-architecture.sh` validates crate dependency direction. The session and Context application suites exercise the reused services. |
| 273-04 | Fail explicitly on unsupported paths | The v2 Rust boundary strictly decodes `cg.intent`. Registration rejects goals outside the host mapping. Optional services have explicit admission and capability checks. | The discovery and unrelated-goal executable tests assert `CG_INVALID_INPUT` for text on v2 Start and `CG_UNSUPPORTED_CAPABILITY` for an unregistered structured goal. Inspection confirms that rejected text input created no command record. |
| 273-05 | Derive observations from authenticated sources | `verify_artifact` independently loads scoped committed bytes, checks their digest, canonical IR and current basis, and admits observations to CG-14. The optional connector path uses separately authorized readback. | `real_coordinator_verifies_goal_and_rejects_corrupt_stored_artifacts` rejects corrupted store data. The discovery executable test rejects client observation and model-output fields. `installed_effect_requires_a_separate_causal_complete_after_for_goal_verification` tests model proposals and the independent readback boundary. |

#272 supplies the typed v2 contracts and fixtures. The launchers admit the same
scope and authenticate the owner independently of the request DTO. The existing
PostgreSQL store supplies scoped conditional appends and independent artifact
read-back. The opt-in model path uses the pinned provider and capability from
#274. Semantic start, dynamic CG-26 route selection and reflex execution are
specified as optional composition paths. Their entry criteria and service
ownership appear in the [trusted composition contract](shared-session-contract.md#trusted-composition-and-optional-paths).
Use the [operator guide](shared-session-implementation.md) to enable the
baseline, interpret diagnostics or disable session registration for rollback.

## Reproduce the qualification

```bash
bash tests/scripts/check-architecture.sh
python3 -m unittest discover -s tests/architecture -p 'test_*.py'
python3 -m unittest discover -s tests/contracts -p 'test_*.py'
python3 tests/scripts/cognitive-test-host.py bash tests/scripts/qualify-shared-sessions.sh target/issue-273/shared-sessions
```

The session runner exercises the Rust application, real PostgreSQL and the
shipped executables with controlled clients and providers. Its existing 95%
per-file line coverage gate applies to the configured session runtime files.
The gate retains versioned transitions, the independently read evidence
resource and the LLVM report. This is the coordinator evidence level for #273.
The full EPIC-08 system qualification belongs to #279.

The run passed 461 Rust tests, nine direct CLI/MCP scenarios, 27 contract
tests and the architecture guard. The architecture regression suite passed
117 tests and skipped one Windows-only test on Linux. All 14 files in the
session coverage gate passed. The lowest measured line coverage was 95.05%
for `coordinator.rs` (884 of 930 lines).

The retained report is `target/issue-273/summary.json`. It binds the executed
binaries, the changed test source, the logs, the transition transcript, the
verified evidence resource and the LLVM coverage report by SHA-256.
