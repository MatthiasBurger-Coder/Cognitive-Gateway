# HARD-16 evidence matrix for HARD-10

[Issue #316](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/316)
contributes to [RC1 gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
See the [profile and threat model](codex-runtime.md#connector-profiles-and-framing-threats-hard-10)
and [transport decision](arc42/08-crosscutting-concepts.md#mcp-stdio-frame-budgets-hard-10-316).

| Risk | Regression evidence |
| --- | --- |
| Directional limits collapse or mixed profiles | `bounded_stdio_and_wire_limits_reject_unbounded_or_ambient_execution` checks legacy, asymmetric, incomplete and invalid profiles. |
| Oversized local input or output | `stdio_framing_io_limits_and_blocked_pipes_are_bounded` checks reader position, exact TX and TX plus one. |
| Fragments and retries | `fragmented_echo_obeys_independent_caps` uses a real echo process, accepts 4 inbound and 2 outbound bytes and rejects the next byte and a subsequent read. |
| Encoding and alternate transports | `message_cap_bounds_encoded_bytes_and_custom_transport_replies` checks escaped JSON length, pre-send rejection and response size. |
| Compression and disclosure | `asymmetric_stdio_limits_include_lf_and_reject_compression` exercises cg-mcp with a gzip stream and exact and oversized lines. `optional_capabilities_and_protocol_denials` checks the peer budget failure and observer output. |

## Reproduce on Linux

```sh
cargo test --locked -p gateway-daemon --lib --test local_mcp --test mcp_client --no-fail-fast
cargo fmt -p gateway-daemon -- --check
cargo clippy --locked -p gateway-daemon --tests -- -D warnings
python3 -m unittest discover -s tests/architecture -p test_local_mcp_boundary.py
```

Custom transports must bound their own allocations before returning a frame.
The protocol rechecks the resulting bytes before parsing. Release evidence
still requires PR and CI links, merge, and product, architecture and QA/security
approval. Local tests do not establish release signoff.
