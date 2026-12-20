# HARD-16 evidence matrix · HARD-03

[Issue #309](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/309)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
See [ADR-024](adr/ADR-024-consent-verification.md) and
[operator guidance](shared-session-implementation.md#consent-upgrade-and-recovery-309).

## Construction and use audit

| Boundary | Invariant | Regression |
| --- | --- | --- |
| Application verification module | Only the private tuple constructor follows receipt, HMAC, version, issuer, owner, action, decision and expiry checks | Five external compile failures and the tampering matrix in session_contracts |
| Operator and PostgreSQL | Issuance is crate-restricted. The daemon selects the scope key independently of input and validates the authenticated issuer. A signature under another caller's key cannot match the store. | Foreign issuer, foreign key, wrong scope, duplicate issuance, status substitution |
| Checkpoint and journal | Deserialization yields evidence only. Both ordinary and connector checkpoints require a signed ledger match. Approval rechecks the exact pending action inside the transaction. | Missing ledger, edited checkpoint, recomputed outer checksum, restart and withdrawal |
| Coordinator and effect execution | Approval checks the exact request and revision. Continue, dispatch and readback reload authority. Reservations retain the original issuance revision. | session_runtime and prepared_before_cases |
| Native effects and audit | Claim, transport and the locked policy audit check current authority. The batch dispatcher rechecks before sending. | connector_proposals and complete_before_sessions |
| Test fixtures | Integration hosts sign under isolated test keys and use the same checked verification path. No production test constructor exists. | session_contracts, session_runtime, context_application and connector_proposals |

## Local results

Linux on WSL with PostgreSQL 16 passed 149 application integration tests,
6 doctests, 15 session store tests, 12 connector proposal tests, 13 CLI/MCP
session tests and 3 installed connector cases. The Cargo graph, 7 dependency
tests, formatting and Clippy passed.

The Windows mount exposed the source catalog as mode 0777. All three
installed cases stopped at Start with CG_INVALID_INPUT when the fixture
copied those permissions. Changing the disposable Linux catalog to 0777
reproduced the rejection. The same binaries passed with the unmodified
test harness compiled by rustc against a Git archive on native Linux
storage, with directories 0755 and files 0644. Use a Linux checkout
with those permissions for the Cargo command below.

## Reproduce

Use the repository's disposable PostgreSQL fixture with both
`CG_COGNITIVE_TEST_DATABASE` and `CG_COGNITIVE_TEST_CONTAINER` set.
The session qualification restarts the container.

```sh
cargo test --locked -p gateway-application --test session_contracts --test session_runtime --test context_application
cargo test --locked -p gateway-application --doc
cargo test --locked -p gateway-daemon --lib session_store
cargo test --locked -p gateway-daemon --test connector_proposals
cargo build --locked -p gateway-daemon --bins
CG_QUALIFICATION_BIN_DIR="${CARGO_TARGET_DIR:-target}/debug" python3 tests/codex-local/test_sessions.py
cargo test --locked -p gateway-daemon --test complete_before_sessions -- installed_authorized_model_effect installed_recovery_preserves_the_connector_claim installed_two_step_effect_workflow
python3 tests/scripts/check-dependencies.py
python3 -m unittest discover -s tests/architecture -p test_dependencies.py
cargo +1.99.1 fmt -p gateway-application -p gateway-daemon -- --check
cargo +1.99.1 clippy --locked -p gateway-application -p gateway-daemon --tests -- -D warnings
```

## Release status

PR, CI, merge and architecture, product and QA/security approvals remain
open. No risk acceptance is implied. Key access and full snapshot rollback
remain operator responsibilities under ADR-024.
