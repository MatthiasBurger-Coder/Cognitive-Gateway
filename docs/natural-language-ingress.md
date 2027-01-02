# Natural-language submission v1

See the [live stdio qualification and release limits](natural-language-qualification.md) for #363.

## Ordinary-prompt candidates

[Issue #516](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/516)
adds [CandidateProfile::propose](../crates/gateway-daemon/src/natural_language/candidate.rs)
alongside the registered CGSL path. On a digest miss, the opted-in
`prompt.describe` helper uses the admitted task identity and the registered
shape's target kind and output schema. It builds a new request and input
pin for this prompt. The previous text, target choice and approval receipt
cannot approve the result. No sentence-specific registration is required.
Existing exact submissions still require independent whole-input approval.

The [Qwen candidate profile](../models/qwen3-1.7b-ordinary-candidate-v1.json)
uses its own [qualification suite](../models/suites/ordinary-candidate-v1.json).
The checked-in profile is installation input. Each registry derives its
own pins and records qualification. The port sends the bounded source prompt and
the extraction contract. After provenance checks, the model can propose
an action, a verbatim name and ambiguity. The source check covers single
German and English requests for inspection, analysis, optimization or a
JSON output question. It checks word order and explicit trailing restrictions.
Unsupported clauses fail closed. For example, “Liefert die IR JSON?” maps
to an inspection with the goal `json-output` and no restrictions.

The resolver looks up the proposed span as an exact alias in the capture.
Multiple aliases can point to the same pinned target. A pronoun or tied
targets require clarification. A fabricated ID cannot populate a reference.
The completeness compiler rechecks the decision and task references.
Only the domain builder supplies the goal, inputs and verification checks.

| Source restriction | Required Boolean input set to true |
| --- | --- |
| ohne Push / without pushing | `no-push` |
| ohne die API zu ändern / without changing the API | `preserve-api` |

These are semantic requirements. Task 1.0 has no corresponding execution
constraint kinds. Downstream validation must preserve both inputs and
decline any execution mapping that cannot enforce them. A proposed task
and its resolution basis carry no validated status, permission or session.
Legacy callers can receive a `proposed` summary with a fixed goal,
subject kind and restriction labels.

[#532](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/532)
adds advisory hints before alias resolution. After a successful local
inference, bounded source rules supplement the named operations in the
pinned extractor. The helper can return the following outcomes.

| Input | Status | Intent | Reference | Restrictions |
| --- | --- | --- | --- | --- |
| What is a compiler? | interpreted | question | unspecified | none |
| Wie meinst du das? | clarification | question | conversation | none |
| Why does this not work? | clarification | analyze | conversation | none |
| Mach das schneller, ohne Push! | clarification | optimize | conversation | no-push |
| Implementiere #517. | clarification | implement | issue | none |
| Ohne Push! | clarification | restriction | current_task | no-push |
| Inspect invented. | clarification | inspect | unknown_target | none |
| Inspect payments without pushing. (two admitted matches) | clarification | inspect | ambiguous_target | no-push |

These are closed labels outside the validated IR contract. The issue
number stays in the source-derived `issues` list. No issue lookup occurs.
These examples assume no admitted conversation focus. The installed
profile contains no chat history or current task state.
Ask for the missing referent when needed. A project alias alone cannot
supply it. Multiple matches retain the source action and restrictions.
An unclear utterance can still yield a bare clarification. Unsupported operations
can yield `unsupported`. The installed profile can report a bounded reason
when a task cannot be delivered. Ordinary work continues in each case.

Independent validation (#517), [canonical delivery](ordinary-prompt-ir.md)
(#518) and installed receiver qualification (#519) belong to
[#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514).

### Enable ordinary proposals

1. Use a separate loopback model service with `CG_MODEL_SUITE` set to
   `/models/suites/ordinary-candidate-v1.json`. Install, test and promote
   `qwen3-1.7b-ordinary-candidate-v1` there. See the
   [isolated qualification procedure](natural-language-qualification.md).
2. In the private workspace mapping, add `natural_language.ordinary_model`
   with the same structure as `natural_language.model`. Set `port` and
   populate `pin.id`, `pin.version`, `pin.artifact_digest` and
   `pin.template_digest` from that registry's active model ID, model
   version and digests. Keep the existing exact model separate. Provide
   fresh verified-memory or retrieved-evidence aliases with pinned references.
   The helper never extends their validity or the capture lifetime.
3. Pass `CG_ORDINARY_MODEL_TRUSTED_ORIGIN=http://127.0.0.1:<port>` and
   `CG_ORDINARY_MODEL_TOKEN_FILE` (absolute private file) to the hook process.
   This opts in to sending ordinary prompts of up to 4096 UTF-8 bytes to
   that local service. Keep secrets out of prompts. A denial on the exact
   path never retries as ordinary inference. Missing pins, expired evidence,
   an unsupported clause or service outage leave ordinary work available.
   Remove `ordinary_model` to disable this route.

### Project installation alongside an existing rewrite service

For an installed WSL launcher without a `natural_language` mapping,
`python3 -I scripts/install_codex_ordinary.py --all-ordinary` creates a private copy
of the admission with an advisory profile. The installer expects a qualified
local service on port 18093 and a private `ordinary/` directory beside
the original admission containing `cg-prompt`, `token` and
`state/registry.json`. It never changes the MCP admission or installs grants.

The hook checks launcher identity and both admission digests. The installer
requires explicit opt-in and sets `prompt_scope` to `all-ordinary` in the
private marker. Legacy markers without this scope fall back to ordinary
processing until you opt in again. A resource name cannot enable inference.
Eligible prompts up to 4096 UTF-8 bytes go to the local service on port 18093
even for unrelated questions. The credential check still applies. Keep
secrets out of prompts. Installation requires a current project artifact
for the registered shape. Review the project references and rerun the installer
after an admission change or 30 days. Remove `ordinary/enabled.json`
to disable the profile immediately.

### Opt in to checking live project sources

For a project with an independently reviewed admission containing the
Tiny-Swarm-World rules and process documents, run the ordinary installer
from the enrolled repository on Linux with the existing inference choice
and the additional flag, for example

```sh
python3 -IB scripts/install_codex_ordinary.py --conversation-focus --track-sources
```

This sends eligible ordinary prompts to the configured local service under
the same conditions as above. It requires both `QUALITY.md` and
`documentation/handbook/05-development/process/verification-state-policy.md`.
The checks compare file bytes with the admitted document SHA-256 values,
including edits outside Git. Each resource must have current matching
provenance and scope. No other project is enrolled by this operation.

The hook checks the inputs and qualified registry before use and again
after inference and history lookup. On a mismatch it withholds the
tracked projection. Ordinary interaction remains available. Review the
changed file separately, have the admission owner confirm the new revision
and update the source reference and provenance, then rerun the installer
with the same options. A locally computed hash cannot grant approval.
Timestamp-only changes do not require new evidence. A tracked installation
creates a private `ordinary/enabled.json` enrollment and a separate
`active-<enrollment>.json` marker. Existing installations without this
identifier require one reviewed opt-in before scheduling. Each marker pins
the exact admission and a complete `overlay-<sha256>.json`. A prompt that
crosses an activation must start a fresh turn.

#### Optional Linux user service

Use a separate user unit per explicitly enrolled, trusted, operator-maintained
checkout. Review the script and protect the checkout from untrusted changes.
Save this example as `~/.config/systemd/user/cg-ordinary-pilot.service`,
substituting the absolute repository path. The unit runs in the user manager
from its startup, normally the first login. With lingering enabled, the user
manager may start earlier and outlive a login.

```ini
[Unit]
Description=Check the enrolled ordinary profile

[Service]
Type=simple
UMask=0077
ExecStart=/usr/bin/python3 -IB /absolute/project/scripts/install_codex_ordinary.py --maintain
Restart=on-failure
RestartSec=60

[Install]
WantedBy=default.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now cg-ordinary-pilot.service
journalctl --user -u cg-ordinary-pilot.service
```

The service checks at startup and hourly. With at most 432000 seconds
remaining, including after downtime, it verifies the same binding, approved
source bytes, capture shape, qualified registry, local service readiness and
both protocol probes before publishing a new 30-day capture. The service
never runs inference or installs inspection grants. Expired captures cannot
deliver a task. A disabled project stays disabled across restarts.

Read the local journal for the project, failure reason, delivery status and
action. The private `maintenance.json` records an incident. The first
transient failure schedules retries at one, five and fifteen minutes from
that failure. Missed slots coalesce, and a restart keeps the deadlines.
Each reason gets one warning until recovery. A change of reason preserves
the first failure time and consumed retry slots across restarts. Missing
approval requires operator review and ends rapid retries.
After repair wait for the next check or reinstall with the reviewed inputs.
A successful check clears the incident.

To stop automatic checks use
`systemctl --user disable --now cg-ordinary-pilot.service`. To stop delivery
also remove `ordinary/enabled.json` with the manual installer stopped. A
worker cannot recreate that file. To roll back a renewal, stop the service,
verify the same enrollment, unexpired previous capture, unchanged admission,
sources and qualified pins, then atomically replace the active JSON marker
with its sibling `active-<enrollment>.previous` on the same filesystem.
Keep files private (mode 0600) and the profile directory mode 0700. The hook
rechecks validity before use. If any binding changed, leave delivery off and
repeat the reviewed installation. Keep old overlays until all in-flight turns
and rollback needs are resolved.

### Independent interpretation and session authority

[#517](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/517)
covers IR2, IR3 and IR5 of
[#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514).
Update the hook and helper together. Before writing either overlay file,
the installer calls `prompt.verify-delivery` with a synthetic prompt and
empty proof, once with and once without a turn ID. Each call must accept
the temporary admission and return exactly `{"verified":false}`. The
check supplies no inference token. It leaves the installed executable
unchanged. A local `worker_rejected` diagnostic means exit 2 during
launch or input handling. Other nonzero exits produce `worker_failed`.
The hook discards stderr and retains the public `service_unavailable`
fallback. See the [installation incident](incident-resolutions/RCA519.md).

With either installed ordinary mode,
the hook reserves the session and turn under the private file lock described
below. It hashes the scope, turn, original UTF-8 input digest and a fresh
nonce into a request ID. The helper checks the launch ID against the
temporary admission and recomputes the input digest before inference.
The request enters the capture and therefore the semantic revision.
The hook rejects replay and superseded responses even with focus disabled.

[Candidate validation](../crates/gateway-daemon/src/natural_language/candidate.rs)
reconstructs the operation and restrictions from the source. It checks for
competing admitted aliases, resolves the target again and compares the
entire task and completeness result with the reconstruction. It shares
[final meaning and permission checks](../crates/gateway-application/src/natural_language.rs)
with exact admission. A private interpretation proof cannot substitute for
an exact receipt or start a session. The temporary admission rejects
`text.submit`. The canonical delivery path projects the validated task
through the current hook event. Direct legacy calls without a reserved turn
remain advisory.

The [daemon tests](../crates/gateway-daemon/tests/natural_language.rs)
exercise the real helper with synthetic inference. A matching request
round-trips the complete canonical task through the renderer. The tests
check changed inputs, foreign turns, changed semantic revisions, malformed
model output, protected references and unavailable inference. No session,
grant or effect appears in replies and the project fixture files stay unchanged.
[Hook tests](../tests/codex-local/test_gateway_hook.py) cover replay,
supersession and revision changes. Installed Codex receiver evidence and
live Qwen qualification for this handoff belong to #519.

### One-turn artifact focus

[#533](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/533)
adds an optional host decision for ordinary follow-ups. Install the matching
`cg-prompt` helper and run
`python3 -I scripts/install_codex_ordinary.py --conversation-focus`.
This includes the broader local inference scope of `--all-ordinary`.
Reinstall with just `--all-ordinary` to disable focus while keeping that scope.

1. In a trusted local Codex session, the user explicitly names one admitted
   artifact in a direct inspection, analysis or optimization request.
   The hook checks the whole command, its restrictions, the unique literal
   alias, the referenced artifact and the validated interpretation. The
   interpreter must confirm the target from current admitted evidence.
2. The private hook stores a short focus record in
   `ordinary/focus-<session hash>.json` (0600). Its scope digest covers
   the installation generation, launcher identity, principal, project,
   workspace, binding and both admission digests including the revision.
   The Codex session identifies the conversation. The local hook and
   owner-private configuration are trusted. Do not expose this entry
   point to remote callers or share the OS account with untrusted clients.
3. The next turn consumes that record under a file lock before inference.
   The hook binds the source turn, target, limits, conversation, current
   turn and input digest into a conversation pin via a private temporary
   admission. The helper rebuilds the fact from the still-admitted artifact
   and checks source, permissions and expiry. Qwen receives the current
   prompt only. A matching singular pronoun in a supported action can now
   use `ReferenceExpression::Focus`. The validated task carries the
   artifact reference. The conversation binding stays private.
4. The hook rechecks scope and rejects superseded completions. A new named
   request can replace focus. A follow-up cannot renew it. Validity ends
   after one turn or five minutes, sooner if the source expires. Inspections
   and oversized prompts clear the pending focus. If the private directory
   remains accessible, fallback turns also clear pending focus and cancel
   outstanding proposals even when the overlay fails admission or its
   marker disappears during validation. The hook records the hash of a
   valid turn ID even when the first event in a conversation falls back.
   Replaying that event after recovery cannot establish a new focus.
   Replays consume any pending focus. The private file retains hashed turn IDs
   for replay detection, with a limit of 4096 per conversation. At the limit
   ordinary work continues without the optional interpretation. Expired records are discarded on
   the next access. No transcript or raw event IDs are stored.

For example, after `Analyze projection.`, the request
`Mach das schneller, ohne Push!` can propose `improve-performance` for
`projection` with `no-push`. The current request retains applicable
`no-push` and `preserve-api` restrictions. A prior statement, issue or
active execution task is a different kind of referent. The hook cannot
supply those from an artifact. `Wie meinst du das?` and `Ohne Push!`
still require clarification. A bare confirmation grants no authority.

Run `python3 -I tests/codex-local/qualify_focus.py` from the trusted
checkout to exercise the installed profile with synthetic Codex events
and real inference. This checks hook output. Receiver verification belongs
to #519.

On 2026-12-23 the installed Qwen3 1.7B profile passed all 13 ordinary
events in `InstalledFocus.test_installed_ordinary` and the 18 focus events.
All six German examples from #532 requested clarification while preserving
intent. Only `Ohne Push!` added a restriction. The English question
`Without pushing?` added none. `Delete projection.` returned `unsupported`.
The hook SHA-256 was `44e9b9f722840aa1db760958cab7cf3bc319e52d31c6b54cc7c7d86a23d3da6d`.
The helper, model and template matched the December 22 digests below.
These results cover advisory output only.

#### Installed focus evidence for [#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514) and [#533](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/533)

On 2026-12-23 from 13:21:24 to 13:21:47 UTC both installed tests in
[`qualify_focus.py`](../tests/codex-local/qualify_focus.py) passed on the
working tree based on `074752038f1cb432d3326a5dafa684d216a797fb`.
The modified hook SHA-256 was
`55066d1ca7ae3072e89c3a8f85a89d03c44c50c98bfbc2afec7801eb90bf56ed`.
The installed helper, Qwen3 1.7B pin and template matched the table below.
The run covered 13 ordinary events and 27 focus submissions including
the repeated A6. A1 → A3 (German) and A5 → A6 (English) proposed
`improve-performance` for `projection` with `no-push`. B2, repeated A6,
and both conflicting pairs A21–A22 and A25–A26 required clarification.

A separate installed check at 13:21:56–13:21:59 UTC sent 8193 ASCII
characters as the first prompt, then reused its turn ID for
`Analyze projection.`. The named proposal appeared but established no
focus. The next German optimization request required clarification and
kept `no-push`. A fresh source turn followed by the English request
resolved to `projection` with `no-push`. Both runs removed their synthetic
replay files and verified unchanged hook, helper, marker and admission
digests. Marker loss and revision changes were tested in isolated fixtures.
These checks covered hook responses, without auditing the receiver or all
host effects.

On 2026-12-23 from 13:04:29 to 13:04:59 UTC the working tree based on
`35ed035475d4835cb414f26d049298b9d2f5af98` passed 13 ordinary and 26
focus events with the installed Qwen profile. The hook SHA-256 was
`7e25e3a6b58f3cb97b0202fd49aea4914cca7fc1a88476d8d9f3b6b07b5de8ca`.
The helper, model and template matched the December 22 digests below.
The first 18 focus events reproduced the table below. A1 → A3 and A5 → A6
proposed improving projection performance with `no-push` in German and
English respectively. A19 and A23 named projection again. B20 and B24
asked for clarification in the other session. A21 and A25 named both
projection and plan and required clarification. A22 and A26 retained
`no-push` and requested a target. All responses contained only advisory
context. Revision changes and interrupted admissions were tested with
isolated hook fixtures. The installed admission remained unchanged.

On 2026-12-22 from 20:41:53 to 20:42:03 UTC, the WSL hook at
`f41d7691b25721fafc2107fc1e99c1160651519f` passed the 18 synthetic
events in [qualify_focus.py](../tests/codex-local/qualify_focus.py)
with the installed stripped debug helper and real local Qwen inference.
A and B denote distinct synthetic conversations. Numbers identify turns
within the test and the second A6 reuses the original turn ID.

| Turns in order | Observed hook result |
| --- | --- |
| A1, B2, A3, A4 | Named projection proposal, foreign session clarification, German follow-up resolved to projection with no-push, consumed focus clarification |
| A5, A6 | Named proposal, English follow-up resolved to projection with no-push |
| A7, repeated A6 | Named proposal, replay clarification |
| A8, A9, A10 | Projection replaced by plan, English follow-up resolved to plan with inherited no-push |
| A11–A18 | Each pair began with a named proposal. The statement question, standalone prohibition and bare confirmation required clarification. The question about pushing carried no prohibition. |

| Component | SHA-256 |
| --- | --- |
| Hook | `2de65fdd9cf09ca16e2a83c0b6cf28722033228a4d21e11c824b5648e3a9bf0a` |
| Installed helper | `2de9c1cb720b54796e50396f47725ad56791141d7a9b50e319b3b000a934e9f2` |
| qwen3-1.7b-ordinary-candidate-v1, version 3-1.7b | `f42932f659ba6dc704bef0c9fc374a891f1faf95eca05a4792c5f226c43c6171` |
| Model template | `7d324826d81029e9cc04696166b97b66637ec0178f32f85c8c56ab61dc4141a1` |

The event responses contained advisory context only. The separate
`LiveCandidate` run checked for no session start on the direct ordinary
route. The installed test writes local replay records. It did not observe
a live Codex receiver or audit all host side effects. Independent task
validation and receiver evidence remain under #517–#519.

## Registered submissions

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
prompts, task bodies and evidence. The default submission ends here.

## Starting a registered artifact session

For [#361](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/361),
set `"start_session": true` alongside `operation` in the text envelope.
Only a validated outcome reaches the [daemon bridge](../crates/gateway-daemon/src/local_sessions/semantic_artifact.rs).
A successful response has `result.outcome.status` equal to `started` and
`result.outcome.session` containing `id`, `revision` and `state`. Use the
[existing v2 operations](shared-session-implementation.md) to inspect,
clarify, approve, continue or cancel. Inspect by command ID after an uncertain
start. The coordinator rejects duplicates. Starting never issues a continue.

The launcher must enable v2 with a working PostgreSQL store and register
one exact artifact goal. To construct the registration offline, use
[SemanticArtifactV1::project](../crates/gateway-application/src/sessions/semantic_artifact.rs)
with the admitted task, original text, capture digest, semantic revision,
artifact basis, execution settings and consent requirement. Register the
returned Intent after independently checking the source and output pins.
The revision is SHA-256 over the typed JSON tuple
`("grounded/1.0", binding, task_type, [task])`. The Intent carries the
inline text and the task's desired state. Its ID reserves `semantic-v1-`
followed by 64 lowercase SHA-256 hex digits. It binds the complete task,
capture, revision, artifact basis, execution settings, consent requirement
and serialized resolution. The daemon repeats this projection from current
admission during preparation, including after restart. A changed binding
requires fresh registration. Keep the approved capture valid through release.

* Use an Inspect or Analyze task with one context and current state matching
  the plan assessment. Pin the capture's host basis to the plan digest.
  The target must be the exact artifact projection (`cg.context-projection`
  1.0). Use the admitted `ExecutionContextIR` output schema and only the
  output-schema and unresolved-reference checks. The sole supported desired
  condition is the existing verified projection goal.
* The [#190 handoff](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/190)
  derives the plan again with the canonical planning rules and resolves the
  same snapshot. Only resolved inspect capabilities qualify. Extra constraints,
  unsupported fields, mutations and connector goals fail closed.
* Missing information before registration requires a new submission.
  For [#275 clarification](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/275)
  after registration, bind the separate clarification capture to the
  registered Intent ID, plan, input and same target. Replies leave policy,
  live consent, budgets and artifact verification with the shared coordinator.

## Follow a text request (#362)

After scope, size and envelope checks, the [text handler](../crates/gateway-daemon/src/natural_language/transport.rs)
returns a request-local `trace` on both CLI routes and MCP structured content.
Use opaque, non-secret command and correlation IDs matching
`[A-Za-z0-9][A-Za-z0-9._:-]{0,127}`. The command identifies the registered
request. The correlation ID carries through to v2 inspection. Neither grants
access. Pre-admission failures have no trusted trace. The original response
remains authoritative if disclosure checks omit the trace.

| Stage or status | Operator action |
| --- | --- |
| `admission` or `revalidation` failure | Check the current binding, capture expiry and deadline. Discard stale proposals. |
| `interpretation` and `UNAVAILABLE` | Check `trace.model`. For `unconfigured`, check the private mapping. For `unavailable`, check loopback service health. |
| `invalid_response` | Check model and template pins and the annotation contract. Keep the provider response private. |
| `clarification` | Use up to four `result.outcome.reasons` such as `SEM_UNKNOWN_ENTITY` to refresh scoped evidence. Submit a freshly approved capture. |
| `ir` and `validated` | Compare `semantic_revision` with the approved profile. No session was requested. |
| `session` failure | Honor policy denial and consent blocks. For storage failures or an uncertain commit, inspect by command ID using the [recovery procedure](shared-session-implementation.md) before any retry. |
| `started` | Follow the command below. Pending consent requires separate approval. Prepared dispatch does not establish execution. |

`pin_verified` means the [adapter](../crates/gateway-daemon/src/natural_language.rs)
checked the inference envelope and decoded the annotation. It conveys no
policy decision. The [EPIC-05](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/177)
semantic revision identifies the grounded interpretation. The trace excludes
prompt, question bodies, model output and backend messages. Aggregate
`metrics.model_calls` and `metrics.start_requests` (each zero or one) and
`metrics.questions` (total before truncation) by stage and status. Keep IDs
and digests out of metric labels.

### Read-only follow-up with Bash and jq

Save the original CLI response as `submit.json`, including on a nonzero exit.
Run in a private directory. For the example owner, set `ADMISSION` and `REPO`
to the original absolute paths and use the same launch arguments as submission.
The first command works for rejections too.

```bash
jq '{trace,diagnostics}' submit.json
(
  set -euo pipefail
  umask 077
  launch=(--client-name codex --client-version 1.0 --principal operator
    --workspace workspace --project project --binding binding --admission "$ADMISSION"
    --cwd "$REPO" --repository "$REPO" --session client)
  jq -e '.trace.inspect' submit.json > inspect.json
  cg-local "${launch[@]}" --operation session.inspect --request inspect.json > current.json ||
    { jq '.diagnostics' current.json; exit 1; }
  jq -e --slurpfile start submit.json '
    $start[0].trace as $t | .result.session as $s |
    select(.correlation.request_id == $t.correlation_id and
           $s.command_outcome.command == $t.command_id and
           $s.session == $t.session.id and $s.run == $t.session.run) |
    $t + {current: ($s | {revision,state,dispatch_knowledge,final_evidence})}
  ' current.json | tee trace.json
  jq '.trace | {uri: ("cg://workspaces/" + .inspect.scope.workspace_id +
    "/projects/" + .inspect.scope.project_id + "/bindings/" +
    .inspect.scope.binding_id + "/sessions/" + .session.id + "/result/1.0")}' submit.json > result-request.json
  cg-local "${launch[@]}" --operation session.result --request result-request.json > result.json ||
    { jq '.diagnostics' result.json; exit 1; }
  jq -e --slurpfile trace trace.json '
    $trace[0] as $t | .result as $r |
    select($r.session == $t.session.id and $r.run == $t.session.run and
           $r.revision == $t.current.revision and $r.state == $t.current.state) |
    $t + {result: ($r | {outcome,partial,verified_effect_steps,final_evidence})}
  ' result.json
)
```

[Inspection](../crates/gateway-application/src/sessions/boundary.rs) and
[result projection](../crates/gateway-application/src/sessions/result.rs)
read independent snapshots. Compare session, run and revision before joining
evidence. Repeat the reads if revisions differ. On a failed read, retain
the last observed state and report the query error separately. Use the
[operator trace](session-operations.md) with the same session ID for step
and dispatch evidence. Only a verified outcome establishes completion.
These reads never approve, continue or replay work.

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

### #362 trace verification

On 2026-12-22 in WSL with Rust 1.98.0, the working tree based on
[b36c2f5](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/b36c2f5e626ac8047ce5b321fee5212ed2a5e208)
passed 87 Rust tests and three architecture checks. Verification memory
was unavailable. The tested Git blobs identify the following revisions.

| Component | Git blob |
| --- | --- |
| [Inference status](../crates/gateway-daemon/src/natural_language.rs) | `2aca2c3e19a5798ca0e74ce2f9fa91ffbcd471ee` |
| [Response and inspection request](../crates/gateway-daemon/src/natural_language/transport.rs) | `f08edffe654bd50b0a38f6a6e6d53fca951e44ef` |
| [Session bridge](../crates/gateway-daemon/src/local_sessions/semantic_artifact.rs) | `4f82d00aa289ddb99171eef5a96847ee8aadd8d0` |
| [CLI and MCP tests](../crates/gateway-daemon/tests/natural_language.rs) | `8bca3b95be9001eaae3117b9381e01bff8b68da9` |
| [Command lookup and final evidence](../crates/gateway-application/tests/support/semantic_artifact.rs) | `b2c02d96ad369ec6d84ccf31a1dca7e4efd882c0` |

The stdio test uses a synthetic HTTP model including a 503 response.
The session test uses an in-memory journal. The Bash example was exercised
with fixture responses, including a mismatched run. Live qualification
remains under [#363](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/363).

```sh
cargo test --locked -p gateway-daemon --lib natural_language::transport
cargo test --locked -p gateway-application --test session_runtime -p gateway-daemon --test natural_language --test local_mcp --test codex_local_cli --no-fail-fast
python3 -m unittest discover -s tests/architecture -p test_ingress.py
```

### #361 bridge verification

On 2026-12-22 the working tree based on
[5d46c61](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/5d46c614117a79b222beca3546c1a74e856d320e)
passed 116 application integration tests, 46 daemon integration tests,
one daemon unit test for resume and three architecture checks. Clippy and
formatting passed. Rust ran under WSL with rustc 1.98.0. Verification
memory was unavailable. The following Git blobs identify the tested changes.

| Source | Git blob |
|---|---|
| [Projection](../crates/gateway-application/src/sessions/semantic_artifact.rs) | `496f76662f4ee7345a3cdf4a4b94049a3badc941` |
| [Daemon handoff](../crates/gateway-daemon/src/local_sessions/semantic_artifact.rs) | `d2b75c57b3a9600abed6422a437f690d3c76a747` |
| [Text admission](../crates/gateway-daemon/src/natural_language/transport.rs) | `6a7c1ff38d4fc359e229b26b553ec32d93a387c0` |
| [Runtime test](../crates/gateway-application/tests/support/semantic_artifact.rs) | `dd1be8bbe66fa3b3094389d4710091969af5b7cb` |

The runtime test submits “Inspect it” against a scoped focus, validates
the task, derives the plan, checks resolution and projects the registered
Intent. It exercises policy denial, cancellation, duplicate start,
pending consent with zero actions and completion after approval. The test
uses an in-memory repository and fixture authority. The [stdio test](../crates/gateway-daemon/tests/natural_language.rs)
uses synthetic inference and checks refusal without session admission.
Live model and PostgreSQL qualification remain open under
[#363](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/363).

```sh
cargo test --locked -p gateway-application --test completeness --test inspection_language --test interpretation --test semantic_planning --test session_runtime -p gateway-daemon --test natural_language --test local_mcp --test codex_isolation --test codex_local_cli --test codex_contracts --test invocation_host --no-fail-fast
cargo test --locked -p gateway-daemon --lib natural_language::transport
python3 -m unittest discover -s tests/architecture -p test_ingress.py
cargo clippy --locked -p gateway-application --test session_runtime -p gateway-daemon --lib --test natural_language -- -D warnings
cargo fmt --all -- --check
```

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
