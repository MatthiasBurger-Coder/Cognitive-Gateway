# 6. Runtime View

Historical evidence and removed review documents are linked to their archived Git
revision. They are not current acceptance evidence. Generate fresh reports in an
output directory or retain them as CI artifacts.

## 6.1 Representative port-and-adapter request flow

The representative request flow makes the runtime boundary explicit:

```mermaid
flowchart TB
    DA[Driving Adapter<br/>CLI / API / IDE / CI] --> IN[Inbound Application Port<br/>submit task]
    IN --> V[Validate]
    V --> R[Resolve]
    R --> A[Authorize]
    A --> IR[Build IR]
    IR --> OUT[Outbound Port<br/>knowledge / runtime / evidence]
    OUT --> AD[Driven Adapter<br/>Git/RAG / runtime / evidence]
    AD --> RESULT[Result + provenance / audit evidence]
```

The driving adapter translates the transport request into the inbound port contract. The core performs deterministic validation, resolution and policy evaluation. The selected outbound port is implemented by a replaceable driven adapter, and the result returns through the application boundary with provenance or audit evidence where applicable.

Knowledge retrieval is not executable capability use: a knowledge adapter returns retrieved material and provenance. A capability request follows a separate policy-controlled capability port and may be denied before any MCP/tool adapter is called.

## 6.2 Deterministic request flow

```mermaid
flowchart TB
    T[Task] --> CL[Catalog Loader]
    CL --> RV[Registry Validation]
    RV --> RES[Workflow / Agent / Skill Resolver]
    RES --> P[Policy Engine]
    P --> C[Context Compiler / Execution Context IR]
    C --> RA[CLI / Runtime Adapter]
```

This path must work without an LLM or external network access in v0.1.
The Catalog Loader receives only the Gateway-owned catalog boundary. Consuming
project context enters through explicit request, input, retrieval or adapter
ports; it may influence a request-scoped plan, but it cannot add, replace or
override an Agent or Skill definition. In the application contract this input
is an opaque `ProjectContext` carried by `ExecutionRequest`; it is not part of
the registry or `ExecutionContextIR`.

## 6.3 Semantic interpretation flow (components implemented; host composition partial)

The semantic composition boundary is:

```mermaid
flowchart LR
    NL[Natural Language] --> IC[Interpretation Context]
    IC --> RES[Entity / Reference Resolution]
    RES --> SEM[CGSL / Semantic Compiler]
    SLM[Optional SLM proposal] -. candidate signals .-> SEM
    SEM --> STI[Validated SemanticTaskIR]
    STI --> PLAN[CG-07 Planning]
```

The SLM is optional. It proposes interpretation candidates; it does not define
canonical semantics. Mandatory ambiguity or knowledge gaps remain explicit and
may require retrieval or clarification. The offline CGSL frontend returns typed
shapes/sidecars. Application resolution and completeness authenticate the captured
basis and mandatory manifest before compilation and revalidate the emitted task.
In a host that implements `SemanticClarificationPort`, the shared session
coordinator checkpoints the EPIC-05 plan and pauses before dispatch.
An authenticated, revision-bound reply re-enters that same validation path as
fresh input. Recovery preserves the question, prior replies and cumulative
budget. Action consent follows its own CG-09 decision and live-approval check.
See the [session operator guide](../shared-session-implementation.md#operator-authority-and-recovery).
The semantic planning envelope delegates
to CG-07/08 and retains output/verification/evidence alongside Plan. See the
[executable reference walkthroughs](../cgsl-reference-examples.md). These component
proofs do not establish the full #279 hosted runtime or #263 invocation path.
The [EPIC-08.08 qualification matrix](../issue-279-acceptance.md) traces the
installed session path, effect verification, recovery and release prerequisites.
The [session operator guide](../session-operations.md) defines the packaged
entrypoints, transport health, scoped readiness and the operator trace projection.

## 6.4 Retrieval flow

```mermaid
flowchart TB
    T[Validated Task + Selected Skills] --> RP[Retrieval Planner]
    RP --> RS[Repository Search]
    RP --> VR[Vector Retrieval]
    RP --> GR[Graph Retrieval]
    RP --> EH[Evidence History]
    RS --> K[Retrieved Knowledge<br/>with typed provenance]
    VR --> K
    GR --> K
    EH --> K
    K --> CC[Context Compiler]
```

Retrieval never grants capabilities or overrides policy.

## 6.5 Tool execution flow

```mermaid
flowchart TB
    ER[Execution Runtime] --> CR[Capability Request]
    CR --> P[Policy Engine]
    P -->|allow| MCP[MCP / Tool Adapter]
    P -->|deny| D[Denied]
```

Mutation requests may require explicit authorization while inspection requests can remain available. The MCP/tool adapter is a driven capability adapter and cannot change the policy decision made by the core.

## 6.6 Closed-loop goal execution

CG-14 adds an event-driven application coordinator: Intent and scoped evidence
produce a Situation, Delta and Plan; fresh resolution, policy and process
inputs authorize one compiled step; a replaceable execution port returns a
correlated Outcome and complete observation snapshot. CG-06 reassessment and
CG-07 comparison determine success, continuation, replanning, pause or stop.
Iteration and retry limits bound execution across replans. Every revision and
execution remains linked in the audit. Process lifecycle mutation remains with
CG-04. See [the application contract](../closed-loop-execution.md).

## 6.7 Codex local invocation (planned EPIC-04)

```mermaid
sequenceDiagram
    participant C as Codex
    participant A as Local MCP Adapter
    participant F as Application Facade
    participant P as Policy
    participant G as Gateway Services
    C->>A: scoped versioned request
    A->>F: validated request
    F->>P: authorize
    P-->>F: allow / deny / consent
    F->>G: existing use case
    G-->>F: canonical result + evidence
    F-->>C: deterministic response
```

CG stores no OpenAI API key for this path and Codex remains a client rather
than an authority source.

## 6.8 External connector invocation (planned EPIC-07)

```mermaid
flowchart LR
    PLAN[Authorized request] --> MAP[Canonical capability/source mapping]
    MAP --> MCP[MCP Runtime]
    MCP --> EXT[External MCP Server]
    EXT --> NORM[Normalized result + provenance]
    NORM --> EVID[Evidence / Context]
```

Discovery is not authorization. Mutation retry safety, credentials, trust,
sensitivity and scope are explicit Gateway-managed concerns.

## 6.9 Local model invocation and upgrade (CG-27.01 reference service)

A logical model role resolves to a qualified model profile. The local inference
port calls a separately deployable runtime. Candidate model upgrades are
benchmarked and qualified before explicit promotion; rollback restores the
previous qualified profile without rebuilding the Gateway.

The Python ingress authenticates both POST routes and bounds admission before
dispatch. It reads a registry snapshot, performs provider I/O unlocked, then
revalidates before writing the proposal. An interrupted generation retains a
durable capacity marker until reconciliation. See [model operations](../local-model-runtime.md#hard-17-admission-and-recovery).

## 6.10 Learned procedure lifecycle (CG-21, CG-23, CG-24 implemented)

Eligible governed experience becomes a `PatternCandidate` and a digest-bound
`LearnedProcedure`. [CG-23](../procedure-evaluation.md) evaluates historical
snapshots and counterfactuals, retaining reproducible passing evidence.
[CG-24](../procedure-promotion.md) implements discovered/candidate/validated/
evaluated/approved/canary/active admission through authenticated application
commands and an append-only version registry. Canary execution is bounded by
scope, cohort, time and outcome budgets. Supersession and rollback atomically
change active versions while preserving evidence and historical outcomes.
The read-only `cg procedures` command inspects the complete journal without a model.
Reuse still requires current process, capability and policy authorization;
[CG-25](../reflex-engine.md) adds exact ACTIVE matching, evidence gates, compiled
Process/Policy dispatch, budgets and post-execution verification. The complete EPIC-03 reference lifecycle and durable CPU inference integration
are covered by [complete acceptance](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/epic-03-complete-acceptance.md).

The CG-27.01 reference deployment, provider-neutral port and qualification lifecycle
are implemented; see [the operator guide](../local-model-runtime.md).
EPIC-05.11 supplies optional interpretation proposal adapters at component level;
complete hosted interpretation and model invocation remain separate integration work.

## Inbound canonical and session delivery

The admitted local `cg-mcp`/`cg-local` composition root optionally maps pinned
plan/rules/process records through the shared strict CLI input mapper into
canonical resolution, explanation and context compilation. Existing application
services own computation and Process/Policy checks; trusted admission owns the
source classification and operation grant. Generated resolution references are
checked against the current canonical artifact before explain, compile or read.
See [canonical host](../codex-canonical-host.md).

The actual installed Codex client has exercised these paths with neutral admitted
fixture snapshots and full CLI envelope parity, separately from synthetic
protocol/component tests. See [installed-client qualification](../codex-installed-client-qualification.md).
For the registered structured artifact goal, the v2 `start` command admits the
owner and persists the initial CG-14 assessment at revision 1. `continue` uses
the current revision, reloads scoped admission and re-resolves the pinned plan.
The coordinator rechecks Process, Policy and input bindings after reservation
before compiling. `clarify` accepts a selected source from the recorded
alternatives.
`approve` consumes a reference to a grant issued by the trusted operator path.
`cancel` fences outstanding compiler results. Independent artifact verification
reloads the committed artifact under fresh authority. CG-14 evaluates the
resulting authenticated observations before verified completion. `inspect` reads
by session or owner-scoped command ID. Across reconnects, the same authenticated
owner retains access to the same run and its command outcomes. The application
refuses mutations of completed, failed and cancelled tasks. See the
[contract and acceptance evidence](../shared-session-contract.md) and the
[operator guide](../shared-session-implementation.md).

For a connector goal, the preparation phase acquires and stores a complete
scoped Before through the authorized read path. The optional proposal phase
reloads that Before, checks current definitions and commits a fenced model
claim before HTTP transport. The coordinator stores the verified proposal
alongside the successor checkpoint. An enabled connector phase binds the
ordered requests to a live operator grant and commits a fenced effect claim
before native MCP dispatch. A separately authorized complete After export
correlates to the provider's change reference. The coordinator retains each
step's snapshots and uses the complete history for final CG-14 verification.
Recovery preserves uncertain effect claims without resending the mutation.
See [installed proposal generation](../connector-proposal-dispatch-v1.md#installed-proposal-generation).

### Connector effect restart recovery (#276)

The shared coordinator commits the mutation reservation before native MCP
dispatch. An admitted provider change ID commits with the scoped effect report
before the coordinator claims the readback on a new fence. A restarted
coordinator can take this unclaimed readback after revalidating current
authority. Its reserved read-only slice is separate from the mutation slice.
The same Read/Inspect admission validates the complete After export and CG-14
evaluates the goal. The result and After record commit together. Lost
acknowledgements or interrupted readbacks are recorded as `outcome_unknown`.
See [restart qualification](../issue-276-acceptance.md).

### Aggregate session limits and cancellation (#277)

The session coordinator commits each action reservation with the command
outcome and the CG-29 fence. Connector phases and the CG-28A model attempt
debit the same immutable ledger. Each nested adapter uses its reserved
slice and the earliest applicable deadline. Provider usage can refine local
telemetry while the durable debit remains at the admitted upper bound.
The CG-14 retry allowance bounds interaction renewal and pure verification
retries across recovery. The PostgreSQL scope row serializes admission into
the dispatch pool. A Cancel advances the fence so later sends and late results
fail their ownership checks. In-flight mutations without conclusive evidence
retain their dispatch and `outcome_unknown` state.
See [operator limits](../shared-session-implementation.md#session-limits-and-backpressure).

## Context planning and CG-10 producer handoff (#285)

For the supported `artifact-inspection/1.0` natural-language entry, the host first
admits the original-input digest, task/scope binding and pinned output definition.
`CompletenessValidator::compile_inspection_request` parses the complete original
sentence into a target query, then uses the existing deterministic resolver and
completeness compiler. A missing/ambiguous focus returns a correlated
clarification plan and no task. A fresh reply re-enters that same text API; expired
or changed context and invalid references fail validation. A complete result
contains validated `SemanticTaskIR` and source diagnostics; planning/context
consumers still enforce their existing admission and Process/Policy boundaries.
This application entry does not invoke models, tools or processes. See the
[supported profile](../cgsl-implementer-guide.md#supported-natural-language-inspection-profile).

```mermaid
flowchart LR
    ST[Validated SemanticTaskIR and captured CG-07 needs] --> A[Requirement analysis]
    A --> R[ContextRequirementsIR 1.0]
    R --> S[Deterministic source selection]
    SM[Trusted source metadata] --> S
    S --> P[ContextPlanIR 1.0]
    P --> AC[Existing governed acquisition owners]
    AC --> CC[CG-10 compiled context]
    P --> H[CG-10 planned-context handoff]
    R --> H
    CC --> H
    H --> N[263: future production invocation admission]
```

Present sources skip acquisition. Unavailable requirements remain explicit;
missing mandatory satisfaction, stale or foreign-scope inputs and exact-binding
mismatches reject the handoff. The handoff itself has no acquisition or invocation
port. [The producer contract](../context-requirement-planning.md) describes exact
version/digest correlation and the bounded offline proof.

## Dynamic examples in the planned handoff (#286)

An active #285 `Examples` need derives an `ExampleRequirement` from the exact task
and a host-admitted source/reuse policy. Existing acquisition supplies captured
pairs. Eligibility rejects invalid, unvalidated, stale, incompatible, cross-scope
or quarantined data before optional advisory ranking. Deterministic relevance,
tag diversity, duplicate suppression and hard count/token bounds yield a pinned
`ExampleSet`. The source plan records that set as a dedicated satisfaction link.
CG-10 accepts the same immutable set and expected binding; zero optional examples
succeed and missing mandatory examples block. The #192 projection and both
reference layouts retain examples as non-authoritative data. See the
[selection flow and exact producer contract](../dynamic-example-selection.md).

## Model contract preparation (#261)

A trusted host captures task/output/context and current Process/Policy bindings,
constructs `ModelInvocation`, then calls `prepare_model_invocation`. It checks exact
compatibility, disclosure bounds and generation controls before checking health;
unsupported controls fail explicitly. The sealed result retains effective defaults
and parameter provenance. This is component preparation only: full CG-10 admission,
real model dispatch remains #263/#269. The #264 pure rendering boundary below
is implemented separately. See the
[contract integration sequence](../model-invocation-contracts.md).


## Semantic rendering and pre-dispatch budgeting (#264)

The host supplies a prepared invocation, the actual immutable planned CG-10
handoff, exact tool definitions and the effective tokenizer/template profile to
`render_invocation`. Exact binding checks precede the outer renderer. Both
chat-message and block-message layouts preserve the complete non-authority data
envelope. `TokenizerPort` receives the final serialized payload, all schema/tool
data and profile identity. Accounting binds that payload digest and rejects an
input-plus-output-reserve sum above the model limit. Overflow returns metadata
for upstream compaction; no successful render escapes. The host must complete
#263 admission before dispatch and revalidate after route/context changes. These
component tests do not establish live provider or installed-client dispatch.

## Invocation-aware deterministic routing (#262)

Capture one versioned invocation-routing snapshot, validate immutable fallback
meaning and model/provider/health bindings, reject incompatible alternatives,
then apply CG-26 hard filters and stable ranking. Deterministic sufficiency
excludes every model, including after a deterministic failure. Before each
attempt the host compiles a current CG-10 step. Model handoffs receive strictly
negotiated invocation controls; deterministic/reflex handoffs receive no model
invocation. CG-26 retains failed-attempt reservations and reevaluates fallback
against the remaining cumulative bounds. Telemetry binds decisions to the
computed snapshot digest and records effective controls and health provenance.
See [routing traceability](../model-capability-routing.md).

## Invocation admission, rendering and dispatch (#263)

After CG-10 handoff and #261 negotiation, `admit_invocation_ir` binds task, context,
output, verification and exact tools. Existing semantic reference validation and
the trusted host authenticate the complete record. `render_invocation_ir` rechecks
current admission before #264 rendering; `dispatch_invocation_ir` checks exact IR
correlation and current admission immediately before the outer transport. Revocation
after rendering blocks dispatch. Routing hosts use this sequence inside each model
attempt after CG-26 prepare, including fallback; deterministic routes stay model-free.
Transport returns unverified proposals. See [host requirements](../prompt-invocation-ir.md);
installed/live composition remains #269/#279.

### Verify a completed model proposal — EPIC-06.06

The host correlates complete response bytes with the dispatched IR, parses the
strict envelope, then calls `verify_output`. The service validates the exact
invocation identity, schema, pinned result references and tool arguments, checks
current admission, resolves references and requires correlated deterministic
Process/Policy/completeness/semantic reports. Existing `assess_result` enforces
the exact task rule set. Admission is checked again before acceptance. Every
accept/reject record retains submitted/admitted identities and output digest;
critics are advisory. Accepted tool proposals remain data for a separately
current-authorized host effect boundary. Stale input requires a freshly compiled
and admitted invocation. See [output verification](../output-verification.md).

### Complete and repair structured output — EPIC-06.05

Transport pushes provisional bytes into one bounded stream. Only explicit complete
termination runs full JSON/schema/inventory parsing; interruption or overflow
rejects. The unchanged admitted IR flows into #266 verification. Repairable
failures may create bounded diagnostic proposals after mandatory aggregate host
budget reservation. Repair dispatch remains host-owned and repaired bytes repeat
all parsing and verification. No fragment, proposal or replay dispatches a tool.

### Evidence grounding in output acceptance

After parsing and current admission, output verification requires grounding whenever evidence or all-claims support is mandatory. The trusted host projects all assertions and resolves current scoped records; deterministic checks reject invalid citations, stale/contradictory support, excessive sensitivity and unobserved external-effect claims. Current admission is checked again before acceptance. Verification dispatches no actions. See [grounding](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/evidence-grounding-verification.md).

### Retry, cancel and degrade an invocation — EPIC-06.08

The CG-14 host retains one invocation run, re-admits/renders each preselected
alternative, and reserves cumulative tokens/output/cost before bounded transport.
Cancellation/deadline checks bracket dispatch; late results are charged and
rejected. Correlated provider usage reconciles reservations without resetting
the ledger. Malformed results remain proposals; uncertain effects are terminal.
See [operator semantics](../invocation-resilience.md); live adapter interruption
and installed-host composition require their own qualification.

### EPIC-06.09 adapter dispatch

After current-host admission and deterministic rendering/accounting, the existing
InvocationRun calls the optional local or independent HTTP adapter. The adapter
checks frozen payload/profile bindings, enforces cancellation/output bounds and
checks the returned model identity. It wraps raw result JSON in the correlated
proposal envelope; the existing strict parser and independent verification still
control acceptance. Local runtime/template identity is checked before and after
generation. A service readiness response never promotes semantic capability.
Live transport qualification is explicitly opt-in; installed host composition
remains #271/#279. See [operator guidance](../model-provider-adapters.md).

### Invocation trace and replay qualification — EPIC-06.10

An admitted invocation and its exact rendered response produce correlation-only
trace metadata. Policy-permitted storage retains original bytes. Replay checks
exact bindings and reuses parsing, current authority, schema/reference/tool,
constraint and grounding validators, then emits an audit receipt. It has no
provider or action dispatch path. Role measurements pass individual threshold
and provenance gates; fixtures cannot establish promotion eligibility. See
[qualification commands and release limits](../invocation-qualification.md).

EPIC-07.08 implements [connector resilience](../connector-resilience-v1.md) in
the application recovery engine and outer MCP host. Session retries share the
original aggregate allocation, deadline and cancellation token; uncertain effects
remain blocked pending independent reconciliation. Per-host backpressure and a
single half-open circuit probe bound provider work. Synthetic subprocess proofs
do not establish live provider or installed-client qualification.
