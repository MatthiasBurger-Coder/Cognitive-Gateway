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

## Local transport

The [stdio server](../crates/gateway-daemon/src/local_mcp/mod.rs) advertises
`cg_text_submit_v1` only when the launcher's private mapping contains a
`natural_language` object. Omit it to disable discovery and direct calls.
It works independently of the v2 session store. Restart the server after
changing admission. [LocalApplication](../crates/gateway-daemon/src/local_sessions.rs)
checks the current private file, revision, owner, session, repository and
profile before and after each interpretation.

Use the same arguments as an admitted cg-mcp launch with either
`cg-local --operation text.submit --request FILE` or
`cg-invoke --submit-text --request FILE`. Both read the same JSON as MCP
tool arguments. The latter mode rejects extra operations and invocation
IDs and bypasses InvocationHost entirely. No operator credentials are needed.

```json
{
  "schema_version": "1.0",
  "operation": "text.submit",
  "scope": {"workspace_id":"workspace","project_id":"project","binding_id":"binding"},
  "input": {
    "version": "1.0",
    "scope": "project-p",
    "command_id": "request",
    "correlation_id": "trace",
    "capture_digest": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "text": "How is payments performing?"
  }
}
```

Replace the example digest with `InterpretationContext::digest()`. The
outer scope identifies the launch binding. The inner scope must equal its
canonical scope. The [handler and schema](../crates/gateway-daemon/src/natural_language/transport.rs)
require a closed envelope, credential-free input, at most 4096 UTF-8 bytes
of text and the existing transport deadline. The default deadline is 30 seconds.

The private profile contains the following fields.

* `capture` is an InterpretationContextData snapshot. Include exact basis
  pins for every task reference, including target and output schema.
* `cgsl` contains one admitted Inspect or Analyze task source, at most
  64 KiB. This profile permits no process or capability requirements.
* `approval_digest` is lowercase SHA-256 hex of
  `serde_json::to_vec(&(binding, text, canonical_task))`. The binding is
  the typed capture binding and the canonical task is a JSON **string**
  from `SemanticTaskIR::to_canonical_json()`. An independent operator must
  verify the full utterance and task before recording this pair in the
  trusted file. Computing a digest of a model answer supplies no authority.
* Optional `model` contains a numeric loopback `port` and a `pin` object
  with `id`, `version`, `artifact_digest` and `template_digest`.
  Only admit prompts cleared for this local service. A missing model or
  failed inference yields `UNAVAILABLE` without retry or fallback.

For a processed submission, `result` contains the version, both IDs and
`outcome`. Its status is `validated` with a semantic revision,
`clarification` requiring fresh evidence, or `rejected` with a bounded
reason. The outer status is `ok` for the first two and `rejected` for the
last. Transport failures use existing diagnostics. The projection omits
prompts, task bodies and evidence. No outcome starts a session.

## Open prerequisites

[#360](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/360)
owns the [EPIC-04](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/126)
transport and admission described above.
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

### #360 transport verification

On 2026-12-22 in WSL with rustc 1.98.0, the working tree based on
[2bbe67e](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/2bbe67e1e4bba4d99b78a78b9bcf6db5ae6317ec)
passed 46 daemon tests, 65 session runtime tests and 3 architecture tests.
The tested Git blobs identify the [transport](../crates/gateway-daemon/src/natural_language/transport.rs)
`d263d5f128ab0b9fc8df1109b5129d9de3f53999` and
[stdio smoke test](../crates/gateway-daemon/tests/natural_language.rs)
`1d84dfca69aec03265e5d68854ab4d2133ed89b4`.
The test launches the three actual binaries with a private mapping and
a synthetic HTTP model. It covers discovery with and without admission,
unsupported commands, absent inference, changed input and mapping revision,
bounded responses and a validated proposal. The [v2 regression](../crates/gateway-application/tests/session_runtime.rs)
checks structured Intent decoding into SessionCommand::Start.
Verification memory was unavailable. No PostgreSQL or qualified model was used.

```sh
cargo test --locked -p gateway-daemon --test natural_language --test local_mcp --test codex_isolation --test codex_local_cli --test codex_contracts --test invocation_host --no-fail-fast
cargo test --locked -p gateway-application --test session_runtime
python3 -m unittest discover -s tests/architecture -p test_ingress.py
```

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
