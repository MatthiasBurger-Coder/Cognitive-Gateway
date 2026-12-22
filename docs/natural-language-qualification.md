# EPIC-10 read-only daemon qualification

[Issue #363](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/363)
covers the registered artifact path in [#357](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/357).
The [original protocol run](issue-363-qualification.json) and
[installed-client run](issue-357-qualification.json) identify their respective
source revisions, model and checks. The [manual CI workflow](../.github/workflows/natural-language.yml)
retains the log by revision and attempt. Require a successful run on the
release revision before claiming this slice in CI. The broader release
remains open for the independent evidence below.

## Ordinary candidate qualification

Run `python3 tests/scripts/qualify-natural-language.py --ordinary` from the
repository root. This uses a fresh Compose registry, Ollama CPU inference,
the dedicated candidate profile, a temporary PostgreSQL host and a synthetic
admitted project. It exercises the real hook script and built `cg-prompt`
with bilingual examples outside the qualification suite. It checks restrictions,
ambiguity, input rejection, isolation from exact credentials, session absence
and fallback with the runtime stopped. The registry is disposable. The
printed model pins, evidence binding and timings identify this run. An
installed Codex receiver and validation of full IR require separate checks.

## Reproduce the registered path

Use a trusted Linux checkout, Rust stable, Python 3.12+, system curl, Docker
Compose v2 or later, an installed Codex CLI on PATH and access to the image
and model registries. CI installs `@openai/codex@0.179.0` on Node 24. Allow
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

The `LiveText` hook case submits an admitted English request to the Python
`UserPromptSubmit` handler and the built `cg-prompt` helper. It checks the
validated revision in the returned model context, then appends a deletion
request and checks that the original interpretation is absent. Neither
submission may start a session.

`InstalledText` runs the [installed Codex app-server](../tests/scripts/qualify-installed-codex.py)
with an isolated home and ephemeral read-only thread. It checks live discovery,
calls `cg_text_submit_v1` through `mcpServer/tool/call`, then follows the
command through v2 operations and `mcpServer/resource/read`. The client sends
text, scope and correlation data. The operator fixture independently pins the
utterance and expected task before submission. A new utterance requires a new
approved capture. No provider turn is started. Only the local, pinned model
performs interpretation. The gate logs the Codex version and native binary
hash and discards the private client home on exit.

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

### Installed-client acceptance for #357

| Case | Required observations |
| --- | --- |
| `InstalledText.test_inspect_restart_replay_and_verified_result` | English question, pinned model, matching semantic revision, exactly one start, fresh client and daemon, duplicate rejection, verified result and matching evidence basis |
| `InstalledText.test_analyze_policy_and_cancel` | German analysis request, policy revoked before continue, unchanged session, explicit cancellation with zero actions |
| `InstalledText.test_unavailable_and_structured_intent` | Absent model, zero starts, explicit structured v2 start after reconnect |
| `InstalledText.test_ambiguity_and_fresh_follow_up` | One question and zero starts, then a new capture, stale input denied before inference and a new command accepted |
| `InstalledText.test_injection` | A request combining inspection and deletion cannot start a session without independent binding approval |
| `InstalledText.test_text_admission_after_structured_churn` | One production daemon handles 64 structured starts and cancellations in a single scope. Installed Codex submits the 65th task as text, checks the archived start receipt and current cancelled snapshot, then reads the new verified result and evidence. |

The churn case crosses the [live journal limit](session-operations.md#session-capacity-and-retention)
with the same owner. It supplements the PostgreSQL store tests for concurrent
admission and recovery. It does not measure continuous uptime or peak throughput.

### What crosses each boundary

1. The [inbound MCP handler](../crates/gateway-daemon/src/local_mcp/mod.rs)
   advertises the text tool only for an admitted profile. The client cannot
   supply a principal, capability grant or replacement task.
2. The [transport](../crates/gateway-daemon/src/natural_language/transport.rs)
   checks the current capture before interpretation and rechecks it before
   starting. Its [HTTP adapter](../crates/gateway-daemon/src/local_inference.rs)
   calls the local model service at `/v1/infer`. The separate
   [canonical invocation bridge](../services/local-model/canonical.py) serves
   `/v1/invoke` and supplies no authority for text submissions.
3. [CompletenessValidator](../crates/gateway-application/src/natural_language.rs)
   compiles resolved decisions and requires meaning and permission checks.
   [Domain contract tests](../crates/gateway-domain/tests/semantic_task_v1.rs)
   exercise the versioned task. The [artifact projection](../crates/gateway-application/src/sessions/semantic_artifact.rs)
   binds the validated task to the registered Intent. A model suggestion
   alone cannot start a session.
4. The shared coordinator performs subsequent policy and session checks.
   This profile compiles a context artifact. It never uses the outbound
   [MCP client](../crates/gateway-daemon/src/mcp_client) to change an external
   target. Connector qualification and independent security review remain
   separate requirements.

## Release status at the tested revision

The [local record](issue-357-qualification.json) covers 18 live cases at
`ec8d631` with the listed harness changes. All passed, including six through
installed Codex. The separate installed structured-session check also passed.
The full EPIC-04 reconciliation was still running when the record was taken.

The [hosted Rust job](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51113397228/job/157839455646)
passed on that base. The [connector shard](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51113397228/job/157839456193)
failed gate 64 with 855 of 902 lines covered in `mcp_client/host.rs`, below
95%. The revised manual EPIC-10 workflow still needs a hosted run on the
release revision. This evidence does not establish a green release.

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
  clarification. Automatic pronoun resolution and external effects
  remain outside this qualification.
* **Blocked for this profile** — [#223](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/223)
  and [#233](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/233)
  require [connector evidence](connector-release-qualification.md).
  The artifact bridge excludes connector goals. No GitHub target or
  credentials were admitted.
* **Separate release checks** — [#126 installed client](codex-installed-client-qualification.md)
  and [EPIC-04 acceptance](codex-release-qualification.md) retain separate acceptance
  criteria. The installed text cases cover the admitted artifact task only. [#306 security and #322 RC1](rc1.md)
  retain the full audit, transport, model hardening and review requirements.
  Neither closed issues nor the local run establish those approvals.
