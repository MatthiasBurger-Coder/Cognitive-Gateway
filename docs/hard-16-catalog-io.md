# HARD-16 evidence matrix for HARD-12

[Issue #318](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/318)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
See the [building blocks](arc42/05-building-block-view.md) and
[operator and Rust migration notes](catalog-boundaries.md#loading-contract).

## Local checks against a4148a8 plus the patch

| Boundary | Reproduction | Result |
| --- | --- | --- |
| Cargo graph and production source | `bash tests/scripts/check-architecture.sh` | Passed. The existing CI architecture gate also runs this guard. |
| Gate mutations and regression | `python3 -m unittest discover -s tests/architecture` | Linux passed 120, skipped one Windows case. All three process memory tests passed on Windows. |
| Filesystem and injected sources | `cargo test --locked -p gateway-process -p gateway-registry -p gateway-catalog-fs` | 104 passed on Linux, including the link cycle, traversal, permission failure, storage error and lexical first failure cases. |
| Public commands | `cargo test --locked -p gateway-daemon --test registry_cli --test declarative_cli` | 23 passed on Linux. |
| Application | `cargo test --locked -p gateway-application --test cg08_end_to_end` | 3 passed on Linux with real catalogs. |
| Workspace | `cargo fmt --all -- --check`, `cargo check --locked --workspace --all-targets`, `cargo clippy --locked --workspace --all-targets -- -D warnings` | Windows formatting and compilation passed. Linux Clippy passed. |

The port has no writes. The in-memory source injects a storage-full read
error to verify failure propagation. No disk was filled. Link checks assume
a stable, operator-controlled tree. Concurrent replacement is outside that
model. The source guard matches common Rust filesystem syntax and does
not perform type analysis. The Cargo graph independently checks renamed,
conditional and build dependencies.

Remote CI, review, merge and human release approvals remain pending.
