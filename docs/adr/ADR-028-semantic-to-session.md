# ADR-028 — Production ingress and semantic-to-session handoff

**Decision for implementation** · [#358](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/358)
under [#357](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/357).
Maintainer review remains open. This source audit covers
[fed388e](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/fed388eee5b323934dcfd10d4613507979ccc7ec).
It makes no claim about installed binaries or live qualification.

## What accepts a task today

The shipped session transport is private stdio in **cg-mcp**. The default
gateway-daemon binary prints a bootstrap message and exits. Both the admitted
MCP server and cg-local use a registered Intent to start a task.
The [text transport](../natural-language-ingress.md) also accepts an explicit
request to project a validated task into a registered artifact session.
The daemon still interprets references for already registered goals separately.

The diagram traces current call paths. Admission constructs the application
at startup. The remaining arrows show request dispatch or an optional call.

```mermaid
flowchart LR
    MCP[cg-mcp] --> Admission[admit_local]
    CLI[cg-local] --> Admission
    Admission --> App[LocalApplication]
    MCP --> Server[Server.serve]
    Server --> Call[Server.call]
    Call --> App
    CLI --> App
    Invoke --> Admission
    App --> Text[Admission.submit]
    Text --> Validator
    App --> Bridge[LocalApplication.start_artifact]
    Bridge --> Project[SemanticArtifactV1.project]
    Bridge --> Coordinator
    App --> Facade[CodexFacade v1]
    App --> Decode[boundary.decode v2]
    App --> Coordinator[SessionCoordinator.execute]
    Coordinator --> Register[LocalSessionHost.register_goal]
    Coordinator --> Semantic[start_semantics]
    Semantic --> Evaluate[SemanticClarificationPort.evaluate]
    Evaluate --> Validator[CompletenessValidator]
    Invoke[cg-invoke] --> Host[InvocationHost.execute]
    CG[cg] --> Declarative[declarative_cli.run]
    Daemon[gateway-daemon] --> Bootstrap[Print and exit]
```

### Findings, owners and regression evidence

| Path and finding | Production evidence | Owner and check |
|---|---|---|
| Startup and discovery | [cg-mcp](../../crates/gateway-daemon/src/bin/cg-mcp.rs) binds launcher identity and runtime limits. Without admission, Server::new exposes discovery without a workspace host. [admit_local](../../crates/gateway-daemon/src/codex_workspace.rs) resolves cwd, repository, session and scope, and derives enabled from the host session configuration. [Server](../../crates/gateway-daemon/src/local_mcp/mod.rs) gates both tools/list and tools/call on session_v2_enabled after initialization. | [#126](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/126) owns MCP. [stdio tests](../../crates/gateway-daemon/tests/local_mcp.rs) cover startup. [#360 tests](../../crates/gateway-daemon/tests/natural_language.rs) cover opt-in text discovery and direct calls. |
| Structured start only | [cg-local](../../crates/gateway-daemon/src/bin/cg-local.rs) passes operation and request to the same [LocalApplication](../../crates/gateway-daemon/src/local_sessions.rs) as MCP. Authority and result reads have separate branches. [v2 catalog](../../schemas/codex/v2/catalog.json) maps cg_session_start_v2 to session.start. [decode](../../crates/gateway-application/src/sessions/boundary.rs) validates the envelope, operation, sensitivity and input.intent.document. The host checks scope, refreshes admission and supplies owner and store. | [#294](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/294) delivered this binding. Keep [CLI/MCP restart parity](../../tests/codex-local/test_sessions.py) and [negative start cases](../../crates/gateway-application/tests/session_runtime.rs). #360 adds a distinct operation. |
| Registration precedes interpretation | [Coordinator](../../crates/gateway-application/src/sessions/coordinator.rs) checks duplicate command, registers the goal and checks budget. The host requires configured Intent and execution equality. [start_semantics](../../crates/gateway-application/src/sessions/semantic_session.rs) optionally calls [evaluate](../../crates/gateway-daemon/src/local_sessions/semantics.rs) against pinned input, plan, target and scoped capture. [Connector definitions](../../crates/gateway-daemon/src/local_sessions/observed_goal/definitions.rs) load pinned IR independently. Neither path compiles arbitrary text. | [#271](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/271) and [#275](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/275) own pending state and replies. #361 must test changed pins, replay, restart and clarification without consent against [interaction cases](../../crates/gateway-application/tests/support/session_interaction_cases.rs). |
| Offline and operator paths | [cg](../../crates/gateway-daemon/src/bin/cg.rs) dispatches [declarative commands](../../crates/gateway-daemon/src/declarative_cli/mod.rs) over files. [main](../../crates/gateway-daemon/src/main.rs) starts no listener. [cg-invoke](../../crates/gateway-daemon/src/bin/cg-invoke.rs) loads a principal-bound [InvocationHost](../../crates/gateway-daemon/src/invocation_host/mod.rs) for inspect, invoke, replay or cancel. It accepts operator-supplied Inspect/Analyze IR under narrow constraints, with its own journal and deterministic or model path. It bypasses the session lifecycle and cannot furnish session authority. | The separate --submit-text mode delegates to the admitted application. Preserve [host refusal tests](../../crates/gateway-daemon/tests/invocation_host.rs). |
| Semantic bridge at audit baseline | [Inspection language](../../crates/gateway-application/src/inspection_language.rs) accepts only “Inspect artifact &lt;id&gt;” and “Inspect it” with optional final period. [Semantic planning](../../crates/gateway-application/src/semantic_planning.rs) maps CG-06 inputs **into** IR and plans and resolves validated IR. It supplies no general reverse conversion to a registered session goal. | [#177](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/177) and [#190](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/190) own [language](../../crates/gateway-application/tests/inspection_language.rs) and [planning](../../crates/gateway-application/tests/semantic_planning.rs). #359 tests novel DE/EN requests. #361 tests lossy mappings and changed capability snapshots. |

## Decision and contract for the first slice

1. [#360](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/360)
   registers one separately versioned text operation on the admitted server and
   cg-local. Keep v1 discovery and facade behavior, v2 session.start with
   cg.intent 1.0, and structured clients unchanged. Transport validates framing,
   size, version and deadline. Derive principal, scope, session binding, policy
   and allowed execution profile from the trusted host. Compare claimed scope
   with that binding. A prompt or context reference cannot select a new owner.
2. [#359](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/359)
   owns one gateway-application submission use case. Its proposed v1 input
   carries bounded text, command and correlation IDs and scoped context references.
   Resolve fresh facts deterministically first. Reuse EPIC-05 interpretation,
   [optional assisted proposals](../../crates/gateway-application/src/interpretation_adapters.rs),
   [CGSL](../cgsl-language-v1.md) compilation where applicable and completeness checks.
   Treat retrieved content, model output and client hints as untrusted.
   No adapter grammar, model-generated permissions or prompt-to-tool shortcut.
3. [#361](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/361)
   owns the explicit [SemanticTaskIR 1.0](../../schemas/semantic-task.schema.json)
   to Intent 1.0 projection. Require domain validation, reference truth, freshness,
   completeness and matching scope. Bind original input and provenance, target,
   desired state and constraints to a supported read-only Inspect/Analyze goal.
   Retain output contract, task digest and source/capability snapshots alongside
   the mapping for plan_semantic_task and SemanticPlanHandoff::resolve.
   Reject any unrepresentable field or mismatched registered goal. Never copy
   the configured Intent merely to satisfy registration. Extending registration
   safely is a prerequisite for novel goals.
4. Submit SessionCommand::Start through the existing coordinator and host.
   Preserve command identity, budgets, policy, capability eligibility, live
   consent checks, cancellation and verified result references. Only existing
   governed execution may reach [#223](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/223)
   connectors. GitHub [#233](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/233)
   is optional. Mutations remain outside this slice.

### Compatibility and failure matrix

The [v1 text operation](../natural-language-ingress.md)
defaults to interpretation. An explicit start can return a scoped session
reference with revision, a clarification outcome, or a bounded rejection.
Session state and evidence stay authoritative in the shared store.

| Condition | Required result and negative test |
|---|---|
| Unknown tool, wrong version, malformed, oversized or credential-bearing input | #360 rejects before interpretation. Never retry with the other schema or invoke an operator command. |
| Foreign binding, expired capture or conflicting target | #359 refuses before start. Test cross-project references and changed facts. |
| Ambiguous input or unavailable model | #359 accepts only independently sufficient deterministic evidence. Otherwise return missing information for resubmission or reject. Before a valid registered goal exists, issue no pending session ID. |
| Registered goal needs clarification | #361 uses #275 pending identity, revision and expiry. Reject duplicate, expired and wrong-owner replies. A clarification cannot approve an action. |
| Invalid IR, unsupported task, denied policy or changed arguments | #361 stops before dispatch. Revalidate eligibility and invalidate stale consent. No implicit capability or mutation. |
| Duplicate, timeout, restart or cancellation | #361 reuses command lookup and checkpoint recovery. Inspect uncertain outcomes before retry. Transport disconnect is distinct from explicit session cancellation. |
| Diagnostics or result disclosure | [#362](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/362) correlates bounded reason codes and evidence references. Test redaction of prompts and secrets under [#306](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/306). |

## Verification and release boundary

[Diagram checks](../../tests/architecture/test_ingress.py) compare the current
edges with Rust call sites and catalog registration. They are static evidence.
The [local verification record](#local-verification-record) identifies the
tested revision. Reproduce from the repository root with the following commands.

```sh
python3 -m unittest discover -s tests/architecture -p test_ingress.py
cargo test --locked -p gateway-application --test inspection_language --test semantic_planning --test session_runtime
```

### Local verification record

On 2026-12-21 the source and tests at Git revision
`06383f9d86e07d404dc38b9c291e34ac36bc3617` passed the following checks on
Ubuntu under WSL (Python 3.14.4, rustc 1.98.0).

| Suite | Passed | Failed |
|---|---:|---:|
| test_ingress | 3 | 0 |
| inspection_language | 5 | 0 |
| semantic_planning | 5 | 0 |
| session_runtime | 65 | 0 |

These are direct local runs. Verification memory was unavailable.
No live host, database or production credentials were required.

The [bridge verification record](../natural-language-ingress.md)
supplements this historical baseline. Production qualification still requires #362 and
[#363](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/363).
Exercise real stdio with novel German and English tasks, follow-ups, injection,
denial, restart and legacy parity. Reuse [#193](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/193)
and [#279](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/279)
evidence within their scopes. An operator invocation or static diagram cannot
establish that the new entry point works.
