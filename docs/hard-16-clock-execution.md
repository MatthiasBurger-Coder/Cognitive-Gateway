# HARD-16 evidence matrix for HARD-13

[Issue #319](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/319)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).

## Decision

Keep synchronous borrowed waves. Use a bounded set of scoped workers per wave
in a separate standard-library adapter. This preserves borrowed tool and snapshot
ports without an async runtime or a persistent queue. Each worker consumes one
single-use job. Join every started worker before returning, including on failure.
Limit automatic dispatch to 32 workers per scheduler, leaving excess tasks
pending for subsequent waves. Manual batch admission retains its configured limit.
Keep ordering, retries, snapshot checks and verification in the application.

Use monotonic instants for live deadlines. Keep persisted wall timestamps on
the existing fallible session host port. Never serialize an instant or use a
wall-clock change to extend a live deadline.

## Linux checks on ed81606 plus this change

| Boundary | Reproduction | Result |
| --- | --- | --- |
| Application, session contracts and CG-08 end to end | `cargo test --locked -p gateway-application` | 550 passed, zero ignored, including doc tests. |
| Scheduling | `cargo test --locked -p gateway-application --test context_application parallel_execution_tests::` | All 20 passed on five additional runs of the test binary. Covers reverse completion, bounded retries, cancellation, unavailable capacity and lost jobs. |
| Time and shutdown | Application suite above | Guard and provider expiry at equality, resource expiry, rejection before dispatch and drain after multiple panics passed. |
| Dependency boundaries and formatting | `bash tests/scripts/check-architecture.sh`, `cargo fmt --all -- --check` | Passed. |
| Compatibility and lint | `cargo check --locked --workspace --all-targets`, `cargo clippy --locked -p gateway-application --all-targets -- -D warnings` | Passed. |

Tests ran in Ubuntu on WSL with eight Cargo build jobs and test debug
information disabled. See [operator guidance](parallel-execution.md#runtime-configuration-and-failure-handling).
The worker limit is local to each scheduler. Shutdown waits for cooperative
return. A hung host call still requires external isolation. OS thread creation
failure was not forced. Remote CI, PR review, merge and human approvals remain
pending.
