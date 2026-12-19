# Shared structured-session implementation — #294

Historical evidence and removed review documents are linked to their archived Git
revision. They are not current acceptance evidence. Generate fresh reports in an
output directory or retain them as CI artifacts.

The additive connector path for an already satisfied original goal is described
in [connector observed-goal sessions](connector-observed-goal-sessions.md). Its
qualification is separate from the historical artifact baseline below.
See the [coordinator acceptance matrix](issue-273-acceptance.md) for #273 and the
[trusted composition contract](shared-session-contract.md#trusted-composition-and-optional-paths)
for the supported session paths.

Delivery state reviewed 2026-10-11. Retained reports below keep their original
candidate/source bindings; current full EPIC-04 acceptance requires a fresh
[full qualification](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/epic-04-acceptance.md), separate from #279.

The structured context-artifact runtime is implemented under its EPIC-08 owners
and bound to both shipped local executables. The registered structured baseline
is **QUALIFIED**: seven application runtime tests, five real PostgreSQL repository
tests and eight actual CLI/MCP scenarios pass. All 14 applicable changed production
files exceed 95% measured line coverage (minimum 95.17%).
See the retained [runtime report](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-runtime.json),
[coverage counts](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-runtime-coverage.json),
[actual transitions](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-runtime-transitions.jsonl),
[verified evidence](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-runtime-evidence.json) and
[qualification log](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-runtime.log).
The earlier [contract-only report](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence/EPIC-04.13-shared-contracts.json)
records the previous delivery and remains historical evidence.

## Production ownership

`gateway-application::sessions::SessionCoordinator` owns start, inspect, clarify,
approve, continue, cancel and explicit recovery. It composes the existing
resolver, Process/Policy application, canonical context compiler and CG-14 goal
assessment. `boundary` translates the exact v2 envelope; `local_mcp` owns JSON-RPC
and transport lifetime. `cg-local` and `cg-mcp` instantiate the same coordinator
and PostgreSQL repository through `local_sessions::LocalApplication`.

`PostgresSessionStore` persists the full typed goal, immutable owner/run,
actual initial CG-14 assessment and pinned authority, selected input, pending
payload, consumed consent, authority decisions,
cumulative budget, lease, fence, command ledger and immutable artifact/evidence
bytes. It uses the existing scoped PostgreSQL journal with row locks. Conditional
append commits state, budget reservations, command acceptance, fencing and
released records together. Failed validation or storage operations roll back;
an ambiguous commit returns `CG_OUTCOME_UNKNOWN` and requires inspection.

## Acceptance evidence

| Requirement | Production behavior | Meaningful verification |
| --- | --- | --- |
| Shared start/inspect and verified result | A registered domain Intent requests `cg.context.<projection>.verified`; the verifier independently reads the committed canonical artifact, checks digest/IR/current inputs and captures actual observations. CG-14 must report the exact goal satisfied before immutable evidence is committed. | Actual CLI/MCP baseline, restart and evidence resource; component corruption and current-input tests |
| Real clarification and consent | Source alternatives require one exact selection, which becomes an actual compiler input. Separate consent binds owner/task/run/nonce/revision/dispatch/step/action/arguments/basis/current authority/expiry. Only the trusted operator issuer writes grant records. | Actual source selection followed by a separate consent pause; replay, wrong nonce/reference, expiry and restart |
| Current authority and revocation | Fresh admission, resolution, Process/Policy and exact live grant checks run before reservation and verification. Clarification supplies no authorization. Denial/withdrawal are persisted authority events. | Actual changed-action/current-policy denial and withdrawal; component changes during dispatch and live revocation |
| Bounded explicit cancellation | Atomic fence replacement stops all later result commits by an outstanding pure compiler. Cancellation is terminal and inspectable; EOF and transport timeout never issue a session cancel. | Actual cancellation, EOF/reconnect; application/transport tests and PostgreSQL stale-fence rollback |
| Recovery, replay and budgets | Owner-wide command IDs, expected revisions and database row locks prevent duplicate dispatch. A live lease refuses takeover. Recovery reads committed artifacts, or fences an absent result and stops the pure task without retry. Absolute deadline and spent counters never reset. | Competing actual host processes, restart, real completion-commit failure/read-back, deferred commit ambiguity, corruption and rollback |
| Explicit capability boundary | Other desired states, semantic interpretation, model invocation and external connectors remain unsupported. Frozen v1 session tools retain their previous unsupported behavior; enabled v2 tools are separate names. | Actual unrelated-goal rejection and strict discovery/version tests; frozen v1 regressions |

Evidence levels are explicit: `session_contracts.rs` tests contracts;
`session_runtime.rs` tests the real application with controlled port failures and
a test clock; `session_store_tests.rs` tests real PostgreSQL transactions;
`test_sessions.py` tests actual shipped executables with a synthetic stdio client.
There is no prebuilt session projection supplying the runtime acceptance result.
These checks do not claim installed Codex-client qualification (#295), full
EPIC-04 reconciliation (#296), or the complete EPIC-08/model/connector runtime.

## Enable a registered task

Existing admissions remain valid. Sessions are opt-in: add a strict `sessions`
object to an existing canonical mapping, alongside its admitted plan/rules/
process/projection resources. Supply:

- `enabled: true`, an absolute `store_file` path, and `issuers` containing the
  authenticated launcher principal permitted to issue CG consent.
- The exact supported domain `intent`, and `basis` containing canonical `scope`,
  pinned `plan` and `projection` references, `step`, and `sources` alternatives.
  Session references contain exactly `id`, `revision`, `digest`. Source documents
  use the existing `cg.context-fragment` contract and strict fragment parser.
- `execution: {"mode":"DEVELOPMENT","profile":"FULL_PATH"}` matching the
  current canonical plan/policy, bounded `max_actions`/`max_retries`, absolute-run
  TTL configuration `ttl_ms` (1..86400000), and `consent_required`.

The registered Intent has exactly one Boolean `EQUALS true` condition named
`context-verified`, subject `cg.context.<projection-id>.verified`, a corresponding
single-condition expression, and empty acceptance criteria/constraints. Its
meaning is successful **verification of that context artifact**. It does not
execute or satisfy the unrelated desired state used to produce the pinned plan.
When source alternatives are registered, the action requires one chosen source;
unanswered selection produces the persisted structured input question.

The credential file contains a PostgreSQL connection string, for example
`host=127.0.0.1 port=55432 user=cognitive_gateway dbname=cognitive_gateway password=...`.
Keep that file outside the checkout with owner-only permissions; only the trusted
storage adapter reads it. The worker environment remains free of provider keys
and client authentication state. Start PostgreSQL as described in
[postgres-compose.md](postgres-compose.md).

`--session` identifies the stable admitted client owner across CLI processes and
MCP reconnects; it is distinct from the task's returned `session` and `run` IDs.
Both executables use the same launch options and admission. `cg-local --check`
reports `session_schema_version: "2.0"` and enabled mutations only for an enabled
session mapping. Unconfigured hosts advertise the original 13 tools; configured
hosts add the six `cg_session_*_v2` tools and v2 contract resources.

## Session limits and backpressure

Set `ttl_ms`, `max_actions` and `max_retries` in the trusted session mapping.
The coordinator fixes the absolute deadline at Start. Interaction pauses,
reconnects and recovery consume the same lifetime. A claimed operation uses
the earlier of the session deadline and its own lease. Source freshness and
provider limits can shorten that window further.

Connector sessions also use `resource_limits.amounts`. For model-enabled
steps, budget `model_attempts`, `input_tokens`, `output_tokens`,
`output_bytes` and `cost_microunits` across the whole run, including later
steps. Set each `proposal_model.cost_unit` to the ledger's
`resource_limits.cost_unit`. The profile's cost is a trusted upper bound per
attempt in that unit. An explicit zero certifies an unbilled invocation.
Missing or mismatched price units return `CG_UNSUPPORTED_CAPABILITY`. The
coordinator retains the full bound through failure, cancellation and missing
provider usage reports.

Connector discovery, tool attempts and readback spend their reserved
`connector_calls`, retrieval rounds, results, tokens and cost. Independent
readback uses its own slice of the effect reservation. Native sessions admit
one proposal attempt per step and one attempt per registered connector
operation. Repair and worker execution require a bounded
runtime contract and are refused by this host.

An expired or replaced interaction and repeated verification of an already
committed compiler artifact consume the shared retry allowance when they
start another attempt without progress. Exhaustion stops the session.
Connector progression uses a finite registered step list and requires
independent After evidence before advancing to another step. An interrupted
mutation or a spent After claim stops at `outcome_unknown`.

PostgreSQL permits eight dispatching sessions per project scope, with 64
retained sessions and 4,096 retained command outcomes. A full dispatch pool
returns `CG_LIMIT_EXCEEDED` without committing a claim or consuming its command
ID. Inspect with the current revision and retry after work settles. An expired
dispatch with a durable claim needs trusted recovery to release the slot.
See [qualification and diagnostic details](issue-277-acceptance.md).

## Operator authority and recovery

The operator uses the same authenticated launch binding, with an allowed issuer
that equals its authenticated principal. This operation is intentionally absent
from the MCP tool catalog. Copy the complete `pending` object from
`session.inspect` to bind a decision to the request you reviewed.

```json
{"session_id":"<returned-task-id>","issuer":"<admitted-principal>","decision":"approve","pending":{"id":"<pending-id>","issued_revision":2,"expires_at_ms":1800000000000}}
```

Pass that file through `cg-local --operation session.authority --request FILE`
and the existing required launch options. `approve` returns a persisted reference;
the v2 `session.approve` command consumes that reference for the current pending
nonce/revision. Raw client approval flags never create a grant. The operator can
also use `deny`, `withdraw`, or `recover`. Withdrawal works before or after grant
consumption, including after completion: terminal withdrawal updates the
authority audit while preserving the task revision, result and spent budget.
An exact target mismatch returns `CG_INVALID_INTERACTION`. Existing operator
requests may omit `pending`. `recover` is an explicit trusted action.
`session.inspect` reads the checkpoint without advancing it.

An admitted host with `SemanticClarificationPort` projects EPIC-05 questions as
`interaction.kind = "semantic"`. Submit one advertised `question_id` and its
typed `InterpretationValue` in the v2 `session.clarify` answer, with
`contract = "cg.clarification-answer"` and `contract_version = "2.0"`. Use the
current session revision and pending ID. Inspect again after each reply to see
the next pending question or runnable state. The host revalidates the reply
through EPIC-05, and the next action still checks current Process/Policy and
any required consent. The local host also supports semantic target clarification
for a registered task. An operator can add a `sessions.semantic_clarification`
object with `capture` (a versioned EPIC-05 `InterpretationContextData`), `field`
(the mandatory target field), and `target` (the registered `SemanticTarget`).
The host requires an exact registered `Intent` with `original_input.kind` set
to `INLINE`. The capture binds the SHA-256 of that UTF-8 input to
`binding.input.digest` and the registered plan digest to
`binding.host_basis.digest`. Both pins use lowercase hex without a prefix.
Use the registered scope and Intent ID for the task pin. Supply a current
capture with relevant facts for the field, including the registered target.
The supported profile requires a question before dispatch. The caller supplies
the exact registered target to resolve it. Connector sessions additionally bind
that target to the step's pinned semantic task IR.

### Issue-backed clarification and approved procedures

For a single-step connector task with a registered atomic Before/After profile,
`sessions.semantic_clarification.issue_before` can name an exact GitHub issue.
It takes `source` (the registered connector source), `number` (a positive issue
number) and `object` (the exact normalized provider object reference). The
registered Before route must use `github.issue.read` with exactly that numeric
`number` argument. Start still takes the admitted Intent with inline task text.
The first Continue uses the existing fenced, budgeted reader. The coordinator
commits the Before record before asking a question. Its identity and provider
version bind the question to the read. The semantic projection consumes the
issue identity and revision. It uses the registered target as the candidate
to confirm and keeps provider prose out of the clarification input. Finishing
clarification preserves the reservation and does not issue effect consent.
Revalidation checks the retained source version, profile and freshness bounds.
It does not poll the issue on every clarification or retry.

The provider must supply the complete atomic export required by the registered
Before/After profile. The standalone GitHub reference adapter's ordinary issue
read does not itself supply that export. Only an independently qualified
combined provider profile can be used as live release evidence.

`sessions.procedure` optionally takes an absolute, operator-protected CG-24
promotion `journal` path and a `version` object with the `id`, `version` and
`digest` of an active procedure. Set `reference_session` to the verified
session in the same scope and under the same owner whose curated experience
the procedure references. The journal must be at most 1,048,575 bytes.
The single procedure step must match the admitted process version and digest,
policy, and sole permitted mutation capability. The Before observations must
satisfy the procedure's applicability and evidence requirements. The separate
After observation must satisfy its verification evidence requirements. The
coordinator resolves the required historical record IDs against the reference
session's retained Before and After records. The corresponding typed claims
must be present as fresh, independently identified evidence in the new run.
Provider, source, object, route, and snapshot profile must match. The
coordinator retains the exact selection and an effect receipt identifies the
approved procedure that passed these checks. Revocation prevents a new
dispatch. Recovery can read back an already acknowledged effect using the
historical definition of the exact selected version.

Set `sessions.pause_profile_starts` to `true` to stop new starts with either
profile. Keep the existing admission and journal paths accessible until in-flight
sessions finish or are recovered. Changes to the pinned profile or procedure
registration fail closed.

The operator supplies the capture through trusted admission. Session commands
supply replies through the existing question contract. The coordinator repeats
validation on Continue and before releasing a reserved action. Separate
Process/Policy checks and consent still govern that action.

For a verified connector effect, the operator can record its evidence reference
in governed memory with `session.authority` and `decision` set to
`record-experience`. Enable the handoff with a positive
`sessions.experience_retention_seconds` in the same admission. The operator
must be an admitted issuer. The handoff reads the retained conclusion and the
exact verified After reference from that session. It records a pending memory
entry in the same PostgreSQL database and returns the same reference on retry.
The operator can then submit `curate-experience` for the same session. This
validates and indexes the matching record through the EPIC-03 memory and
experience services. Procedure approval remains a separate CG-24 decision.
Existing structured checkpoints load without a schema migration. Upgrade the
processes sharing a journal before enabling a host that writes semantic
checkpoints.

If a semantic reply returns `CG_STALE_REVISION` because its capture changed,
use trusted `recover` and inspect the new question before replying. An expired
reply returns `CG_EXPIRED_INTERACTION`. Recovery can renew the question within
the original deadline. If the artifact action binding changes during approval,
the coordinator retires the obsolete request and returns `CG_INVALID_INTERACTION`.
It opens a fresh request when current policy still requires consent for the
action. A changed connector effect binding stops that run before dispatch.
Inspect before taking another approval decision.

On restart, inspect the session or the committed command ID first. For a reserved
compiler, wait for its persisted 30-second lease to expire before trusted recovery.
A committed artifact is independently verified against current authority; an
absent artifact is fenced and the pure task fails without releasing another
result. Expired questions are renewed only by explicit recovery when the run's
absolute deadline and retry allowance still permit it. Expired runs stop with retained usage.

For a connector effect, the command outcome and dispatch reservation commit
before the first mutating call. If the process disappears before it journals a
validated provider acknowledgement, wait for the dispatch lease and run
`recover`. The session reports `outcome_unknown` and keeps its dispatch ID and
consumed budget. A lost acknowledgement can hide a completed external effect.

The opt-in atomic After profile accepts a single acknowledged mutation with a
provider change ID. If that acknowledgement committed, `recover` can claim the
one reserved readback, even after the send lease expires. Recovery checks the
current owner, plan, policy, scope, model proposal pins and live consent. The
readback must observe the same provider change ID and verify the goal against
the complete scoped world. An expired or already interrupted readback, a
missing provider change ID or lack of a qualified readback profile leaves the
result blocked. Follow the [recovery evidence and deployment notes](issue-276-acceptance.md).

Use `session.inspect` with `{"command_id":"<id>"}` to recover the result of a
mutation whose response was lost. The command outcome gives the committed
revision. The accompanying snapshot gives the current revision for a new command.

| Diagnostic | Operator action |
| --- | --- |
| `CG_UNSUPPORTED_CAPABILITY` | Check that the current mapping registers the requested structured goal and required runtime profile. Use the semantic compiler entry point for text or CGSL. |
| `CG_INVALID_INPUT` | Check the v2 command envelope. Submit a registered `cg.intent` for Start and use the documented fields for mutations. |
| `CG_POLICY_DENIED` | Inspect the current Process/Policy and consent authority. A previously admitted Start cannot authorize a later Continue. |
| `CG_DUPLICATE_COMMAND` | Inspect that command ID under the original owner. Command IDs are unique across that owner's sessions. |
| `CG_STALE_REVISION` | Inspect the task and confirm the intended operation still applies at its current revision. |
| `CG_SCOPE_DENIED` | Check the launcher admission and original owner binding, including the stable `--session` value. |
| `CG_INVALID_SESSION_STATE` | Inspect the state and pending interaction. A completed, failed or cancelled task remains inspectable. To run a separate task, use a new `start` command ID. |
| `CG_OUTCOME_UNKNOWN` | Inspect the dispatch and its report. Use trusted recovery and investigate unresolved external effects before issuing another command with an external effect. |

Completed evidence is read through the existing owner-scoped reference URI:
`cg://workspaces/<w>/projects/<p>/bindings/<b>/references/<id>/<revision>/<digest>`.
The response uses the v2 evidence resource contract. Artifact bytes themselves
are not exposed through that resource path; the evidence receipt links their
immutable digest, exact goal/basis, current policy and verification checks.

## Qualification and rollback

```bash
python3 tests/scripts/cognitive-test-host.py bash tests/scripts/qualify-shared-sessions.sh /tmp/cg-session-evidence
```

This runs against a disposable loopback PostgreSQL host, requires the database
for the mandatory gate, tests contracts/shared services/actual executables,
uses distinct canonical project scopes per scenario so repeated full-gate runs
share the database without exhausting another scenario's bounded journal,
independently validates public responses, retains transition transcripts and
verified evidence, and enforces measured >=95% coverage for every applicable
changed executable production file. The same gate is registered in
`tests/scripts/quality-gates.json`. Architecture, frozen contracts, format, Clippy and
workspace tests remain separate checks.

The [EPIC-08.08 qualification matrix](issue-279-acceptance.md) tracks the
controlled live session, installed operational profile and release evidence.
See the [session operator guide](session-operations.md) for installing,
monitoring and restoring the local host.

Storage uses journal kind `task-sessions-v2`, schema version 2, alongside existing
cognitive journal kinds. Rollback disables the mapping's session capability and
restores unsupported discovery; it does not delete PostgreSQL data. Terminal
sessions and owner-wide command ledgers are retained together. An enabled
[connector proposal profile](connector-proposal-dispatch-v1.md) uses its separate
registration, model and effect claims, and read-back evidence. Keep its effect
recovery rules when disabling that profile.
