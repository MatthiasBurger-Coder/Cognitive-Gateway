# HARD-16 evidence matrix · HARD-05

[Issue #311](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/311)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
The [operator decision](local-model-runtime.md#response-limits-and-threat-model-hard-05)
defines the accepted wire format, limits and failure modes.

| Risk | Executable evidence |
| --- | --- |
| Missing or declared length, endless chunks | `bounded_inference_under_load` accepts 4096 bytes without a length, rejects 4097 with and without a length, and stops a chunk producer without a terminating chunk. |
| Expansion and malformed replies | The same test accepts 8192 decoded bytes and rejects a 256 KiB expansion, malformed gzip, excessive headers, ambiguous or missing media types and unknown encodings. |
| Slow peer | The CONNECT fixture stalls during setup. Loopback tests cover idle time and continuous trickling past a total deadline. |
| Overload and cancellation | Two separate adapters occupy both slots. All 32 additional calls return Busy. Cancellation closes both sockets within the test deadline and subsequent valid calls succeed. |
| Disclosure and fallback | The fake transport checks isolated execution. Interpretation fixtures check each typed error without accepting a proposal. |

## Reproduce

The existing local model quality gate in `tests/scripts/quality-gates.json`
runs the entire `local_inference` integration target, including the load case.

```sh
cargo test --locked -p gateway-daemon --test local_inference --test model_adapters
cargo test --locked -p gateway-daemon --lib local_inference
cargo test --locked -p gateway-application --test interpretation --test completeness
cargo build --locked -p gateway-daemon --example local-model-proposal
python3 tests/local-model/check_inference_transport.py "${CARGO_TARGET_DIR:-target}/debug/examples/local-model-proposal"
python3 -m unittest discover -s tests/local-model
python3 -m unittest discover -s tests/architecture -p test_model_adapters.py
cargo fmt -p gateway-daemon -p gateway-application -- --check
cargo clippy --locked -p gateway-daemon -p gateway-application --tests -- -D warnings
```

## Local measurements and remaining evidence

Linux/WSL with Rust 1.99.1 passed 52 Rust tests and 39 Python tests.
The built example passed CONNECT/TLS isolation, connect timeout and invalid
configuration checks. Formatting and Clippy passed. One live provider test
was ignored.

Three Linux/WSL runs of the compiled test binary with
`--exact bounded_inference_under_load` took 2.20 s each under GNU time.
Reported maximum resident set size ranged from 12824 to 12964 KiB.
These are fixture measurements with small configured limits. They do
not predict aggregate memory across processes or production model latency.
Benchmark representative workloads before raising concurrency or byte caps.

Live provider qualification, hosted CI, PR review, merge and human product,
architecture and QA/security approvals remain open.

## Integration follow-up

[PR #464](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/464)
merged before the [foundation job](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/50704616377/job/156461171463)
reported a missing daemon dependency declaration in the architecture guard.
The follow-up records the daemon-only gzip dependency in arc42 §5 and tests
rejection in every inner crate. Both `bash tests/scripts/check-architecture.sh`
and `python3 -m unittest discover -s tests/architecture -p test_dependencies.py`
passed locally.
