# HARD-16 evidence matrix · HARD-04

[Issue #310](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/310)
contributes to [gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
The [operator policy](local-model-runtime.md#local-inference-transport-decision-hard-04)
records the deployment assumptions and migration from inherited settings.

| Risk | Regression evidence |
| --- | --- |
| Host credentials, user config or proxy settings reach curl | Linux fake curl checks the original exec environment, first argument, config channel and absence of sensitive values in arguments under hostile host settings. |
| Error text discloses a prompt | Fake curl emits sensitive output on both streams. The adapter returns only InvalidProposal or Unavailable. |
| Inference stalls or accepts URL credentials | Loopback tests cover the total deadline, invalid URLs, malformed replies, valid proposals and HTTP failures. |
| Explicit proxy or CA fails after isolation | The example connects through a loopback CONNECT peer with a temporary certificate, missing PATH and ambient NO_PROXY. The peer checks the JSON body. The client checks the redacted 503 error, absence of TLS key logs and rejection of invalid settings. |
| Shared executable or escaping changes model behavior | Existing model adapter integration and architecture tests exercise the adjacent transport. |

## Reproduce on Linux

Requires Python 3, OpenSSL, system curl and Rust 1.99.1.

```sh
cargo +1.99.1 test --locked -p gateway-daemon --lib isolated_curl_transport
cargo +1.99.1 test --locked -p gateway-daemon --test local_inference --test model_adapters
cargo +1.99.1 build --locked -p gateway-daemon --example local-model-proposal
python3 tests/local-model/check_inference_transport.py "${CARGO_TARGET_DIR:-target}/debug/examples/local-model-proposal"
python3 -m unittest discover -s tests/local-model
python3 -m unittest discover -s tests/architecture -p test_model_adapters.py
cargo +1.99.1 fmt -p gateway-daemon -- --check
cargo +1.99.1 clippy --locked -p gateway-daemon --tests -- -D warnings
```

## Local results

Linux on WSL passed 15 Rust tests, 35 local model tests, four architecture
tests, the CONNECT/TLS example, formatting and Clippy. One live provider
test was ignored. Windows system curl also completed a loopback POST with
only SystemRoot set. That smoke check did not run the Rust adapter on Windows.

## Release status

The live provider profile requires separate credentials and remains opt-in.
PR, CI, merge and architecture, product and QA/security signoff remain open.
