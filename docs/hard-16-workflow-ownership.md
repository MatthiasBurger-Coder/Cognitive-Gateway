# HARD-16 evidence matrix for HARD-14

[Issue #320](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/320)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
[ADR-026](adr/ADR-026-workflow-ownership.md) records the API decision.

## Dependency and compatibility audit

At `f10df53`, `cargo tree --locked -i gateway-workflow` identified only the
daemon. The stub depended on domain. Searching Rust sources for
`WorkflowEngine` and `gateway_workflow` found only the declaration.
No caller migration was required. The lockfile loses one local package and
one daemon edge. No third-party versions change.

Operators can use the existing daemon and process commands without a data
migration or configuration change. No new input, privilege or execution
path exists. CGSL output remains subject to existing process and policy checks.
The report in `production/admission.json` describes revision `b4bad6f7`.
Keep that evidence intact and use fresh Cargo metadata for current membership.

## Ubuntu checks on f10df53 plus this change

Use Git's LF checkout for byte-exact CGSL fixtures. Windows CRLF conversion
caused two conformance failures during the initial run.

| Boundary | Reproduction | Result |
| --- | --- | --- |
| Membership and edges | `bash tests/scripts/check-architecture.sh` | Passed with nine workspace members. |
| Negative cases | `python3 -m unittest discover -s tests/architecture -p test_dependencies.py` | 10 passed, including rejection of the retired member and an aliased daemon dependency. |
| Process and CGSL public APIs | `cargo test --locked -p gateway-process -p gateway-cgsl` | 89 passed, zero ignored. |
| Daemon integration | `cargo test --locked -p gateway-daemon --test declarative_cli` | 19 passed, zero ignored. |
| Workspace build | `cargo build --locked --workspace` | Passed. |
| All targets | `cargo check --locked --workspace --all-targets` | Passed. |
| Formatting and lint | `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets -- -D warnings` | Passed. |

External consumers of the former marker cannot be enumerated from this
repository. PR review, CI, merge and Product Owner, Architecture and
QA/Security approvals remain pending.
