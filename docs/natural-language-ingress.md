# Natural-language submission v1

[Issue #359](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/359)
implements the application boundary in [ADR-028](adr/ADR-028-semantic-to-session.md).
Call [CompletenessValidator::submit_text](../crates/gateway-application/src/natural_language.rs)
with an admitted interpretation context, the host time and optional
[#189 adapters](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/189).

The host owns the authenticated principal and session. A submission carries
version `1.0`, `command_id` matching the captured request, `correlation_id`
for tracing, `scope`, `capture_digest` covering the exact scoped references,
and `text` of up to 4096 UTF-8 bytes. The original bytes must match the input
pin. Correlation grants no authority.

The host must derive the full field manifest and semantic revision from the
utterance, authenticate requirements and build a typed task from resolved
decisions. Use byte offsets for field spans. The mandatory `target` must
match the compiled task. The [EPIC-05](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/177)
resolver and compiler check completeness, references and freshness.
The host checks fidelity to the entire request.

The response echoes both IDs and carries one outcome.

* `validated` carries SemanticTaskIR, semantic revision, capture digest and input pin.
* `clarification` carries questions and optional adapter attempt statuses.
  Resubmit with fresh evidence. Even a validated suggestion leaves the gap open.
* `rejected` carries a reason code. No outcome starts a session or grants consent.

## Host composition

[GroundedHost::from_cgsl](../crates/gateway-daemon/src/natural_language.rs)
accepts a trusted authority, a local inference port, pinned model identity
and up to 64 operator-admitted CGSL sources of at most 64 KiB each.
The [dependency check](../tests/scripts/check-dependencies.py) permits the
compiler in the daemon and keeps the application edge dev-only.
Each catalog contains one task ID, scope and target kind. Provide at most
one complete shape per action and exact target. Supported actions are
Inspect (properties) and Analyze (performance). The host never substitutes
a guessed target or modifies a compiled goal.

Use the host as the resolver's host with admitted registry and project
lookups. Only admit text cleared for local inference. After input checks,
the raw proposal adapter receives the original utterance and a fixed schema.
It can suggest an action and a single explicit verbatim alias. The alias
must occur exactly once. EPIC-05 resolves that alias against scoped facts.
Ambiguous model output is rejected. Ambiguous grounded references can
produce a clarification. An unavailable model returns `UNAVAILABLE`.

The authority must authenticate the full manifest and verify the binding,
raw bytes and canonical task together using independent evidence. Missing
evidence, negation, extra clauses or changed constraints must fail closed.
Only the selected catalog task can pass this check. Permission validation
does not grant consent. Keep the optional gap adapters separate.

The [candidate profile](../models/qwen3-1.7b-natural-language-v1.json)
requires its [own suite](../models/suites/natural-language-v1.json).
The local model service supports one active suite per instance. Use an
isolated instance and registry with `CG_MODEL_SUITE=/models/suites/natural-language-v1.json`.
Qualify and activate the candidate there before supplying the resulting
model and template pins to this host. Existing defaults remain unchanged.

## Open prerequisites

[#360](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/360)
owns the [EPIC-04](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/126)
transport and admission, including binding the independent authority.
[#361](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/361)
owns projection and [EPIC-08 sessions](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/271).
[EPIC-07 connectors](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/223)
remain behind governed execution. Live qualification and
[EPIC-09 security checks](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/306)
remain outstanding.

## Local verification

See the [RCA359 decision and candidate evidence](incident-resolutions/RCA359.md)
and [daemon component cases](../crates/gateway-daemon/tests/natural_language.rs).
The model replay and test authority exercise the integration without
establishing live language accuracy or installed-client behavior.

### Historical baseline before RCA359

WSL, 2026-12-22, working tree based on
[d92b4a0](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/d92b4a09268628c9863568e7ce3b8aa76fb5b1eb).
Git blob IDs identify the tested [service](../crates/gateway-application/src/natural_language.rs)
`5ffa9498703448a68d5a4640a9b7b345edbcde0b`,
[adapter integration](../crates/gateway-application/src/interpretation_adapters.rs)
`5364b6e538155861eace9f5ecd3a34a6ce6702bf` and
[ingress tests](../crates/gateway-application/tests/support/natural_language.rs)
`8d7e2c3cce24cdb9f9c4a44c9fc769c6a7dcd6bd`.

All 115 tests passed across completeness (21), inspection_language (5),
interpretation (19), semantic_planning (5) and session_runtime (65).
Clippy and formatting passed. Verification memory was unavailable.

```sh
cargo test --locked -p gateway-application --test completeness --test inspection_language --test interpretation --test semantic_planning --test session_runtime
cargo clippy --locked -p gateway-application --test completeness -- -D warnings
cargo fmt --all -- --check
```
