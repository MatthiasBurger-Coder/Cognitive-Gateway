# EPIC-10 read-only daemon qualification

[Issue #363](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/363)
covers the registered artifact path in [#357](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/357).
The [local run record](issue-363-qualification.json) identifies the tested tree,
model and checks. The [manual CI workflow](../.github/workflows/natural-language.yml)
retains the log by revision and attempt. Require a successful run on the
release revision before claiming this slice in CI. The broader release
remains open for the independent evidence below.

## Reproduce

Use a trusted Linux checkout, Rust stable, Python 3.12+, system curl, Docker
Compose v2 or later and access to the image and model registries. Allow
space for a Rust build, CPU inference and a fresh 1.4 GB model download.
Keep temporary files on a native Linux filesystem with private permissions.

```sh
python3 -m pip install -r tests/contracts/requirements.txt
CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/qualify-natural-language.py
```

The [runner](../tests/scripts/qualify-natural-language.py) builds the shipped
executables and a separate test helper. It uses a unique Compose project,
private token, ephemeral loopback port and empty registry. It runs the
[existing model gate](../models/suites/natural-language-v1.json) before
promotion and uses [disposable PostgreSQL](../tests/scripts/cognitive-test-host.py)
with the migrated runtime role. The runner stops Ollama for the outage test
and removes its own project and volumes on exit. Missing services, model
qualification failure, skipped cases and failed assertions fail the command.
The operator's normal registry and admission are unchanged.

The [fixture](../crates/gateway-daemon/src/natural_language/transport/qualification.rs)
is an offline launcher step. It prepares the independent expected task,
approval, capture and registered Intent from the canonical test project
before model inference. The test binary runs explicitly with `--ignored`
only for that step. The [stdio client](../tests/codex-local/qualify_text.py)
sends text and identifiers to a separate production `cg-mcp` process.
Each test uses a new scoped owner. No parser, policy or journal is replaced.

## Requirement-to-evidence matrix

All case names below refer to [the live tests](../tests/codex-local/qualify_text.py)
with the `test_` prefix omitted.

| Requirement | Production path | Observable evidence |
| --- | --- | --- |
| #358 entry graph, #359 shared semantics, #360 real transport | [ADR-028](adr/ADR-028-semantic-to-session.md), [MCP](../crates/gateway-daemon/src/local_mcp/mod.rs), [submission](../crates/gateway-application/src/natural_language.rs) | [Graph checks](../tests/architecture/test_ingress.py) and `begin` require pinned inference, the expected semantic revision and one start. English and German questions and requests exercise both actions. |
| #361 governed handoff, #362 correlation | [Bridge](../crates/gateway-daemon/src/local_sessions/semantic_artifact.rs), [trace](../crates/gateway-daemon/src/natural_language/transport.rs) | `inspect_restart_replay_and_verified_result` follows the trace by command, checks the run, restarts the daemon, rejects replay and verifies the final evidence basis. `english_analysis_completes` verifies one action and the result resource. |
| Clarification and follow-up | [Grounding](../crates/gateway-daemon/src/natural_language.rs) | `ambiguity_and_fresh_follow_up` gets one question and no session, refreshes the alias in the same scope, rejects the stale request before inference and starts a distinct command. `unresolved_pronoun` prevents guessing. V1 requires an explicit alias. |
| Unsupported, injected or unapproved instructions | [Approval check](../crates/gateway-daemon/src/natural_language/transport.rs) | `unsupported`, `injection`, `missing_approval` require a pinned response, zero starts and an absent command in PostgreSQL. The model can still suggest Inspect for an injected request. Independent approval is essential. |
| Malformed input and isolation | [Admission](../crates/gateway-daemon/src/natural_language/transport.rs) | `malformed_and_scope_isolation` rejects extra authority, foreign project, foreign canonical scope and oversized input. |
| Denial, cancellation and timeout | [Coordinator](../crates/gateway-application/src/sessions/coordinator.rs) | `analyze_policy_and_cancel` removes authorization before continue, checks unchanged state and cancels with zero actions. `expired_budget_cannot_dispatch` checks a failed session after the session deadline. |
| Model unavailable and structured v2 compatibility | [Local sessions](../crates/gateway-daemon/src/local_sessions.rs) | `unavailable_and_structured_intent` checks zero model calls, then explicitly starts the legacy Intent. `stopped_runtime` checks one failed inference with the active profile. Neither outage automatically starts a session. |

## Independent evidence and release limits

* [#177](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/177)
  owns [#193 conformance](cgsl-conformance.md). The live fixture reuses
  CGSL and semantic planning. A verified artifact confirms the registered
  projection, without measuring any real payments service. The model
  instructions changed after cold-read and missing-target failures.
  Requalify the candidate with the updated suite. Its cases and thresholds
  are unchanged. Some paraphrases still yield ambiguity.
* [#271](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/271)
  owns [#279 effects and recovery](issue-279-acceptance.md) and
  [#275 interactions](issue-275-acceptance.md). The #279 record reports
  NOT_COMPLETE. This run covers restart and a fresh submission after
  clarification. Long-running churn, automatic pronoun resolution and
  external effects have no pass here.
* **Blocked for this profile** — [#223](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/223)
  and [#233](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/233)
  require [connector evidence](connector-release-qualification.md).
  The artifact bridge excludes connector goals. No GitHub target or
  credentials were admitted.
* **Separate release checks** — [#126 installed client](codex-installed-client-qualification.md)
  and [EPIC-04 acceptance](codex-release-qualification.md) require their own
  runs. The client here is a protocol driver. [#306 security and #322 RC1](rc1.md)
  retain the full audit, transport, model hardening and review requirements.
  Neither closed issues nor the local run establish those approvals.
