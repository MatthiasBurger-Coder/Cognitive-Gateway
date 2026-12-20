# HARD-16 evidence matrix · HARD-02

[Issue #308](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/308)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
See [ADR-023](adr/ADR-023-local-file-trust.md) and the
[installation guide](codex-local-setup.md#file-ownership-and-permissions).

| Boundary | Regression evidence | Local result |
| --- | --- | --- |
| Unix handle validation | `trusted_file` tests cover unsafe modes, wrong UID, symlink, FIFO, non-regular input, ancestor writes and deterministic parent swap | Passed as root, including real ownership changes |
| Connector and session reads | Credential rotation, malformed documents, definition metadata and size limits | Passed for local files |
| Setup and operator path | `test_bootstrap.py` checks 0700/0600, rejects 0644 and 0620, compares CLI and MCP responses and tests project-facts staging | 3 passed |
| Native Windows | `unsupported_acl_policy_refuses_existing_file` | Denial passed. No positive ACL support |
| Architecture | Cargo graph, dependency mutation tests, daemon formatting and Linux Clippy with Rust 1.99.1 | Passed |

Linux checks ran with musl binaries in QEMU using the installed WSL2 kernel.
The Rust harness reported 16 passes. Two database-dependent tests returned
early without a PostgreSQL fixture. Separately, real `cg-local --check` exited
0 for 0400 and 0600, and 2 for 0644, 0620, a foreign file owner, a foreign
ancestor and a symlink.

## Reproduce on Linux

```sh
cargo test --locked -p gateway-daemon --lib -- trusted_file loading_rotation_and_profile strict_document_rejects observed_goal::definitions::tests
cargo build --locked -p gateway-daemon --bin cg-local --bin cg-mcp
python3 tests/codex-local/test_bootstrap.py
python3 tests/scripts/check-dependencies.py
python3 -m unittest discover -s tests/architecture -p test_dependencies.py
cargo +1.99.1 fmt -p gateway-daemon -- --check
cargo +1.99.1 clippy --locked -p gateway-daemon --tests -- -D warnings
```

Release evidence remains open for CI including PostgreSQL, actual rootless
and 9P deployments, PR review, merge, architecture and product approval,
and QA/security signoff. No exception or risk acceptance is implied.
