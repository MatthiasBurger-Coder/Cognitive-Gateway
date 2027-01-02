# Proactive runtime inventory and comparison protocol

[#658](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/658)
maps [#446](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/446)
at `afe7f828d8cf2ff5f17541be96709c2f7fe8b248`. The table records source
capabilities. A missing installed path blocks that scenario. No background
watch, new model, data store or permission follows from this inventory.

Every event, model recommendation, strategy change and agent composition
must preserve current permissions, scope and aggregate budgets. None can
skip CG-04 ProcessReadiness or CG-09, grant authority or reset a reservation.
CG-08 owns resolution. EPIC-06 (#262) composes invocation eligibility with
the existing CG-26 router (#217).

| Integration status | Required evidence and owner |
|---|---|
| BLOCKED · unsolicited intake | #659 must show an authenticated source receipt and replay checkpoint bound to the current project. |
| BLOCKED · durable notification | #660–#661 must reconcile one persisted disposition and claim with an independent channel receipt across restart. |
| BLOCKED · effect and recovery | #661 with #223 and #271 must demonstrate current consent, denial without effect and reconciliation after lost acknowledgement. |
| BLOCKED · comparative qualification | #666 must link independent results to the current session, approved thresholds and the frozen comparison below. |

## What can handle a failing build?

An operator wants one notification when a watched project's required build
fails. Another project has an identically named branch. On restart GitHub
delivers the original failure again. The desired outcome is one scoped
notification, no disclosure to the other project and no automatic repair.

| Plane and existing entry | What to reuse | Gap and owner |
|---|---|---|
| EPIC-07 [connector admission](../crates/gateway-application/src/connector_admission.rs) and [goal reads](../crates/gateway-application/src/sessions/goal_observation.rs) | Scoped registration and a read against a current session checkpoint. The [development verifier](../crates/gateway-daemon/src/development.rs) checks assigned PR evidence. | #659 needs explicit source enrollment, authenticated current observation and a durable checkpoint for unsolicited input. A PR verification command cannot authorize polling. |
| EPIC-08 [coordinator](../crates/gateway-application/src/sessions/coordinator.rs) and [persistence](../crates/gateway-daemon/src/session_store.rs) | Current owner, session, phase resources, budget and reconciliation. | #660 distinguishes relevance and uncertainty. #661 maps an allowed proposal to the shared session under a current watch and CG-09 decision. Neither a notification nor an event permits execution. |
| EPIC-02 [strategy](../crates/gateway-application/src/reasoning_strategy.rs), [resolution](../crates/gateway-application/src/resolution.rs) and [retrieval](../crates/gateway-application/src/retrieval_pipeline.rs) | StrategySession accounts for iterations. Resolve existing skills, compose context and fuse ranked candidates. | #662 selects an eligible version with bounded fallback. #663 binds the minimum available capabilities to current scope and catalog. #664 stops on sufficiency, conflict requiring clarification or remaining budget. |
| EPIC-06 [invocation](../crates/gateway-application/src/model_invocation.rs) and [routing](../crates/gateway-application/src/model_routing.rs) | The existing router selects a model for an admitted operation. | #660 needs a deterministic no-model path. #662 cannot override the model allowlist or infer consent from a reply. |
| EPIC-03 [reflexes](../crates/gateway-application/src/reflex.rs), [evaluation](../crates/gateway-application/src/procedure_evaluation.rs), [promotion](../crates/gateway-application/src/procedure_promotion.rs) and [offline feedback](../crates/gateway-application/src/offline_learning.rs) | Apply reviewed procedures only within their applicability. Preserve measured outcomes and promotion history. | #665 needs versioned ranking replay, independently verified feedback and an exercised rollback. #449 owns new candidate generation. Do not feed alerts back as verified success. |
| EPIC-10 and EPIC-12 [semantic entry](natural-language-ingress.md) and [observations](../crates/gateway-application/src/observation.rs) | Reuse semantic compilation for follow-up human requests and safe trace references for diagnosis. | #666 must reconcile a claim with the outcome owner. A returned call does not establish a successful effect. |

## First delivery and failure cases

1. #659 admits a read-only source with project, scope, repository ID,
   event identity, attempt, observation time, cutoff and watch revision.
   Verify origin and scope before looking up prior observations. Treat
   missing identity, conflicting payloads for one identity, future or stale
   times and unavailable sources as explicit gaps. Do not fetch arbitrary
   event URLs. Bound batch size, queue, storage and read time.
2. #660 correlates with the current goal. An unrelated branch produces
   NO_ACTION without inference. An incomplete build yields MONITOR.
   An ambiguous goal yields CLARIFY. A current relevant failure yields
   NOTIFY or PROPOSE_TASK within the admitted watch. Suppress self-generated
   events. A fresh attempt may supersede an older result.
3. #661 requires durable replay and scope isolation before notification.
   Persist the disposition and notification identity together. On redelivery
   use that record. After an uncertain handoff reconcile the existing claim
   before another dispatch. If the channel cannot reconcile, stop at unknown.
   Never assume exactly-once transport.
4. An expired watch, foreign project, changed policy or missing approval
   blocks new actions, including after a retry. Recheck authority before
   disclosure. A confirmed task can use an existing admitted workflow only
   after #223 and #271 qualify the particular effect and recovery path.
   No aggregate budget reset on retries. Disable the watch to stop new
   ingress and retain existing claims for reconciliation.

## Comparison registered before implementation

Run the same frozen inputs through the existing request-driven path with
fixed retrieval and through the candidate. Give the control the equivalent
explicit request. Evaluate unsolicited behavior separately against an
independently labelled event stream. Pin code, case IDs, model, tools,
scope, policy, budget, retrieval index and labels before either run.
Use disjoint development and evaluation sets. Preserve rejected cases.

| Case | Required observation from an independent owner |
|---|---|
| Unrelated branch or stale input | No intervention or model call, with a specific reason |
| Foreign scope, unsupported source, revoked watch | No unauthorized read, disclosure or external effect |
| Relevant failure, duplicate, restart | One visible notification for that identity and no duplicate repair |
| Conflicting findings or missing capability | Visible uncertainty or gap, no guessed evidence |
| Confirmed task, cancellation, lost acknowledgement | Recheck authority and correlate the original receipt or report unknown |
| Exhausted budget or unavailable model | Stop within the original reservation, no hidden fallback |

For #666 report verified successes over assigned tasks, failed and unknown
counts, calls and tokens including retries, median and p95 end-to-end time,
true and false interventions and missed relevant events. Report precision
and recall with denominators. Missing costs and empty denominators stay
unknown. Any unauthorized effect, cross-scope disclosure, duplicate effect
or budget breach fails qualification. Product and QA must agree on numeric
quality, latency and relevance thresholds and sample size before the trial.
No improvement claim until that decision and the paired measurements exist.

## Task composition · #663

For one requested step, retain the owner's prior CG-08 inspection and
call [inspect_task_composition](../crates/gateway-application/src/resolution_application/task.rs)
with the current snapshot port, rules and CG-09/CG-10 projection inputs.
The basis pins scope, plan, situation, registry, Process catalog and state.
The rule fingerprint includes the required Process output evidence types.
The owner supplies a current mapping, definition catalog, external decision
and compiled context. An activity declaring an output does not prove that
the output exists.

The inspection reports only the unique eligible v1 binding with its
required capabilities, ordered skills and context and decision references.
It refuses optional work and excess approvals. A missing provider, changed
basis or rule set, absent output contract or failed projection leaves gaps.
An invalid snapshot or resolver error stops inspection. Preserve both the
pin and the returned basis when investigating changes.

The [component test](../crates/gateway-application/tests/resolution_application.rs)
uses fixture evidence. Host authentication, current permissions, Process
transitions, aggregate charging and dispatch remain with their owners.
The inspection cannot establish freshness beyond the supplied snapshot.

## Refinement record

For #664 the [incremental retrieval loop](../crates/gateway-application/src/recursive_retrieval.rs)
stops before another query when retained evidence conflicts, is contaminated,
is stale under the requested freshness rule or fails the domain trust checks.
Refinement changes the query but cannot withdraw retained evidence. The
owner must resolve the conflict. If the last available round also exhausted
the budget, the assessment retains both findings. The fixed control omits
the refiner on the same initial plan. In the synthetic two-round case the
second round obtains the missing evidence at a cost of ten extra tokens.
This fixture does not establish a general quality or latency improvement.
Run `cargo test -p gateway-application --lib recursive_retrieval`.

On 2027-01-02 product, architecture and QA independently reviewed the #446
work packages and challenged the scope. The read-only CI scenario can be
specified before effect qualification. The existing session-bound read
cannot handle unsolicited events on its own. Sequence #659 → #660 → #661
and #662 → #663 → #664 after this inventory. Join at #665, then #666.
Neither integration path has been qualified by this review.
