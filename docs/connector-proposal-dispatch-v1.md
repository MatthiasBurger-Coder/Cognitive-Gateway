# Verified connector proposal dispatch

The application bridge accepts an admitted `InvocationIr` and the
`VerifiedOutput` produced for that exact invocation. A model tool call remains
a proposal. The bridge binds its capability and scalar arguments to the
current connector inventory before invoking `ConnectorApplicationPort`.

`ToolDefinition::from_connector_schema` constructs the model-visible closed
object schema from supported connector metadata. Supported fields are strings,
integers and booleans, with explicit required fields and no additional
properties. Unsupported validation keywords and nested schemas are rejected.
Values must also satisfy existing native `TypedValue` limits: integers fit
`i64`, and strings satisfy `NonEmptyText` (including its length and control
character rules). Empty or whitespace-only strings and other unrepresentable
values are rejected before invocation without trimming or coercion.
The connector, scope, inventory revision, complete raw argument schema and its
content digest are included in the actual tool definition and therefore the
invocation identity. The shared validator checks the raw content pin and its
strictly parsed argument type separately; descriptive annotations and ordering
of required fields never substitute a normalized digest for the mapped pin. Ordinary
tools use `connector_inventory: None`, which is omitted from serialization.

The `CanonicalConnectorProposalBinder` uses the existing invocation admission
owner and a trusted `ConnectorSessionBindingPort`. That owner supplies the
current target, step and execution coordinates. The task comes from the
invocation. The model cannot select these coordinates. Discovery supplies the
current capability mapping and operation class; it supplies no permission.

`ConnectorProposalDispatcher` binds every proposal before asking the connector
adapter to authorize the batch. The correlation digest includes the invocation
identity, target connector and scope, native step, execution coordinates,
proposal ordinal and arguments. Repeated proposals have distinct correlations.
The MCP adapter uses the existing CG-09 authorization and validates every
authorization against the current mapped operation, raw argument schema,
credential route, deadline and consent before the first tool call. A failure in
this phase returns the failing ordinal with an empty result list. MCP discovery
can occur during binding.

The adapter consumes each authorization in order and rechecks the originating
session and native policy before transport can send. Native policy inputs
come from `PolicyApplication.step_input`. The authority source authenticates
current facts and proves the capability belongs to the resolved step's closure.

If authority changes or transport fails after calls begin, the dispatcher
retains validated earlier observations, reports the failing ordinal and stops
subsequent calls. A mutation with an ambiguous send or malformed response
retains `ConnectorEffect::Unknown`. The shared `ConnectorResult` validates
returned observations. `ProposalBatch::all_calls_returned` reports connector
return status. Task success requires independent scoped readback and an
evidence receipt from the goal verifier.

## Verification and issue #274

| Requirement | Production path | Automated evidence |
| --- | --- | --- |
| Reject unknown capabilities, invalid arguments and changed inventory before any tool send | Invocation parsing, canonical binder, batch validation | `output_verification`, `connector_proposals` |
| Reject a later proposal's existing denial, stale consent or elapsed deadline with zero tool sends | `ConnectorProposalDispatcher`, native MCP authorization, CG-09 | `second_proposal_policy_consent_or_deadline_failure_prevents_every_tool_call` |
| Reject a session authority change during the pre-effect audit | MCP pre-effect guard aligned with the current invocation and session binding | `authority_change_during_pre_effect_audit_prevents_the_send` |
| Preserve earlier observations when policy changes after a call or a later mutation has an uncertain outcome | Single-use MCP authorization, immediate pre-effect guard, typed connector result | `ordered_results_stop_at_policy_denial_and_identical_proposals_have_distinct_instances`, `ambiguous_mutation_send_keeps_prior_observation_and_never_sends_later_proposals` |

The connector admission coverage gate exercises this bridge with a controlled
stdio peer and checks the Rust application bridge and MCP authorization adapter
at the existing 95% per-file threshold. See the
[`EPIC-07.13 trusted connector admission coverage` gate](../tests/scripts/quality-gates.json).

## Installed proposal generation

An operator may register `observed_goal_runtime.proposal_model` before
starting a session. This profile selects a loopback Chat Completions
endpoint, a scope-bound OnDevice provider, its model capability and health
pins, a `TOOL_PROPOSAL` generation profile, a single-attempt budget with a
matching `cost_unit`, and
complete advertised tool entries keyed by native capability. Each entry
must match the pinned connector manifest and the current step's capability
closure. Model-visible arguments bind the full mapped schema and the
inventory revision authenticated by the retained Before acquisition. See the
[installed profile fixture](../crates/gateway-daemon/tests/support/model_proposal_session.py)
and [model provider adapters](model-provider-adapters.md).

`session.continue` first captures and persists a complete Before. A new
Continue reloads that Before and verifies current definition pins, ownership
and freshness. The coordinator commits a single model attempt with an
invocation identity derived from the Before, session revision and exact
budget. It assembles the model context from all retained observed values and
member versions. The model sees the snapshot digest and acquisition pins
without the journal envelope. The supported result shape is Boolean and the
verified proposal result must be false. Only separate goal verification can
establish completion.

The coordinator stores the checked proposal in the same PostgreSQL
transaction as the next checkpoint. Restart or duplicate Continue reads the
durable state without issuing another inference. The private
`cg-local --operation session.authority` request accepts
`inspect-model-proposal` to inspect the retained proposal under the existing
operator ownership and output guards.

The model attempt consumes one session action and permanently reserves its
token, byte and cost bounds in the same journal as Connector Before, effects
and After. An interrupted attempt keeps the complete reservation. Recovery
waits for the claim lease to expire, then records failure. A session Cancel
fences the claim, interrupts the local HTTP wait and prevents a late result
from committing. An owned completed proposal reload validates the saved
record bytes and scope.

Operators can distinguish the following proposal-phase diagnostics.

| Diagnostic | Meaning |
| --- | --- |
| `CG_UNSUPPORTED_CAPABILITY` | The current Before path lacks a proposal profile or its model price unit is missing or different from the ledger |
| `CG_STALE_REVISION` | The current profile or native definition basis differs from the retained Before |
| `CG_POLICY_DENIED` | The declared profile, project scope or tool schema fails current admission |
| `CG_LIMIT_EXCEEDED` | The model claim exceeds a session or invocation limit |
| `CG_INVALID_INTERACTION` | Parsed output fails argument or proposal verification |

An observation-only profile admits Inspect capabilities. A profile that opts
into effects supplies a native Change step and declares `effect_inventory`
and `effect_arguments` in `observed_goal_runtime`. The arguments are native
typed values pinned per capability by the operator. The current native
Process and Policy closure, connector mapping, live inventory, credential
route and request-bound consent must all authorize the same operation.
When a session continues with a retained proposal, the installed coordinator
reloads its complete Before and proposal, reconstructs the admitted invocation
and repeats output verification under the current owner and fence. This replay
does not invoke a model provider. A changed model profile yields
`CG_STALE_REVISION` before connector authorization. The verified proposal is
the input to the effect phase.

Before sending an effect, the coordinator reloads the proposal and Before
under the authenticated owner, reconstruct the admitted invocation and bind the
complete batch to current typed requests. The pending `ActionBinding` must
cover the owner, step, issuance revision and dispatch identity, the ordered
request and argument digests, the Before reference, and current authority
pins. The dispatcher can prepare a serializable `ProposalBatchBinding` from
verified output before authorization. For a resumed dispatch it rebinds the
entire batch and compares the invocation and ordered digests before obtaining
connector authorization. The digests include every typed request field.
Approval preserves that issuance revision. The dispatch claim must
recheck the exact binding and receipt status after the approval revision
advances. Replacing a request, argument, inventory or authority pin requires
a fresh decision.

The journal must retain the admitted dispatch before transport, plus the
validated results and failure ordinal after transport. An uncertain possible
effect remains `OutcomeUnknown` and requires independent reconciliation.
After a verified step, the next step starts with its own complete Before.
Both steps retain their ordered Before and After references, source identities
and evidence. Only the complete goal verification receipt permits
`Completed`.

The coordinator's connector-effect phase records the exact request-array
digests, approval revision, prepared Before, native authority pin and quoted
connector resources. Approval and release each revalidate the prepared
batch. Release commits the reservation and dispatch claim before handing the
phase allocation to the host. Expired unrecorded claims recover to
`OutcomeUnknown`. The typed report retains accepted result digests,
observed source identities and the first failing ordinal.

An authenticated operator can inspect the current or final step's retained
effect through `cg-local` `session.authority` with decision
`inspect-connector-effect`. The observation-only profile returns
`CG_UNSUPPORTED_CAPABILITY` when a session requests the effect phase.

For an enabled effect, use `session.continue` to capture Before, generate
the proposal and enter `pending_consent`. The operator issues the exact
grant through `cg-local` (`session.authority`, decision `approve`). Submit
the returned reference with `session.approve` at the pending revision, then
use the new revision with `session.continue` to release the effect. A
nonfinal verified step returns `runnable` for the next step. Each new step
requires a new operator grant. Use `session.inspect` to reload the current
revision after reconnecting.

### Causal readback registration

`effect_after: true` selects the atomic complete-export profile for an effect
step. This profile accepts one mutating proposal per step. The mapped write
returns a typed `object` and `change_id`. A fresh, separately authorized
`Inspect` acquisition of the root export must return that same `change_id`
with the complete scoped state. The connector owns both values and must
provide stable, authenticated causal attribution. A mismatched or absent
reference leaves the possible effect `OutcomeUnknown`. A valid causal After
with an unmet final goal records failure and the complete snapshot.

Register additional native steps in `sessions.connector_step_runtimes` under
their Plan step IDs. Each entry pins its own runtime documents, capability
and arguments and enables causal readback. Each step consumes three session
actions for Before capture, model and effect. The effect reservation covers
disjoint allocations for mutation and the separately authorized After read.
Budget limits must cover every planned step. The coordinator archives each
complete nonfinal pair before allowing the next Before and reloads the prior
pairs before issuing the final CG-14 receipt.

For each step, the Before and After records must refer to the same owner,
project, scope, session, run, step, universe and profile. Each acquisition
retains its own reservation, fence, revision and observation provenance. The
After uses a separate authorized read after the effect attempt. A read-back
observation binds the exact original `ConnectorRequest` through
`ConnectorResult`. The coordinator must validate the source's causal evidence
before using those observations to verify the goal. An export epoch identifies
a world generation. Causal attribution requires evidence tying the observed
change to the dispatch. See [connector result evidence](connector-result-v1.md).

The snapshot validator checks reloaded pairs against the registered step order,
unique capture dispatches, common actor and run, and acquisition chronology.
For an atomic final export, the goal verifier checks freshness and the exact
registered source mapping before it evaluates the whole goal. Its receipt binds
the ordered Before and After digests for every step. A fixture with the same
causal readback and an unsatisfied condition produces no completion receipt.

Qualification must inspect the persisted pairs for both steps after reload and
exercise an acknowledged action that leaves a goal condition unsatisfied.
The expected outcomes are an evidence-backed completion for the verified pair
of steps, retained earlier progress when a later step is denied, and an
explicit unknown outcome when a possible effect cannot be reconciled.
