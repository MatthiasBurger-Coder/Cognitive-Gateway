---
name: three-amigos-requirement-gatekeeper
description: Refine requirements before implementation or review epic completion with three specialized subagents who cross-check product intent, delivered architecture, and acceptance evidence.
---

# Three Amigos requirement and delivery gate

Use the [pinned guidance](../../capabilities/routes.json) for this decision.
Run `python3 -B .agents/capabilities/resolver.py three-amigos-requirement-gatekeeper`
from the project root within local permissions. Reuse an already verified
selection. Local gates below remain mandatory. If unavailable, record the
shared evidence gap and keep local restrictions.
Use the shared R1-R6 selection and reuse decisions only within this
project's eligibility rules. Escalation never grants local approval.

Use for a requested Three Amigos review, cross-plane integration planning, or
an epic completion audit. Keep the review within the defined project scope and
the user's existing authorization limits. Begin production implementation after
the affected slice is ready. Get authorization for external writes such as
creating or closing issues.

For an incident assignment spanning RCA, causal repair selection, and verified
closure, use [RCA-driven Three Amigos resolution](../rca-three-amigos-resolution/SKILL.md).
It supplies incident-specific roles and gates while reusing this review's
evidence, readiness, and completion rules.

For small, local slices, keep each phase compact and record only relevant
criteria, claims, examples, and dependencies. Use the full workflow for
cross-plane integrations and epics. Apply the same three-role participation,
source checks, evidence levels, and gate rules at either scale.

## Review selection (#297)

Apply the first applicable route after R1. Record scope, candidate, evidence,
contributors and return owner in the [work record](../../../docs/engineering/project-lifecycle.md#work-record).

- R1 checks authority, mandatory independence and vetoes first. Hold prohibited
  actions for the authority owner. A wider review cannot clear a veto.
- R2 sends prior disputes to their owner with counterevidence. Expand only
  the unresolved question where permitted, retaining dissent and blocks.
- R3 routes incidents through causal and risk evidence and independent repair
  review below. Return an invalidated cause to investigation.
- R4 selects the pinned `five-amigos` route when authorized for material
  architecture, migration, cross-client contracts, user journeys or unresolved
  acceptance. Otherwise refer to the owner. Collect separate requirements,
  test, senior development, architecture and key-user findings before mutual
  challenge and final positions on the same candidate. Label each contribution
  with identity, role and provenance (independent, role pass or simulation).
  A simulated Pi user for #479 cannot accept a changed Pi and Codex contract.
- R5 cites existing findings for bounded questions only if scope, revision,
  policy, evidence level and independence still match. Run the local phases
  for gaps. Missing mandatory contributions keep the gate open.
- R6 returns findings and dissent to the originating owner for an explicit
  decision on that candidate. Retain all mandatory local gates. Reopen at
  R1 on changed evidence. Role passes and simulations cannot supply independence.

## Phase 1 — Context, authority, and shared language

Record the review goal, scope and non-goals, parent and child criteria (including
later additions), target revision and relevant local changes. Read applicable
governance, ADRs, architecture documents, contracts, entrypoints, and quality
commands. Record which sources define intended behavior and which show actual
behavior. Give the roles the same source locations, criterion IDs, and starting
glossary. Resolve ambiguous terms with concrete examples before relying on them.

For Cognitive Gateway, use [repository-checks.md](references/repository-checks.md)
to find authorities, composition roots, and commands. Resolve equivalent sources
in other repositories. For integration or completion reviews, read
[delivery-gaps.md](references/delivery-gaps.md) for evidence levels and prerequisites.

## Phase 2 — Three Amigos subagent analysis

When delegation is available and permitted, spawn exactly three dedicated
subagents, one per role, and keep their handles for the phase 3 cross-check.
Follow phase 6 for reviewer assignment at completion. Start the
initial investigations independently. Give each the common intake, permitted
tools and scope, and the shared output contract below. Ask them to inspect
primary sources themselves. Keep coordination and the final decision with the
lead.

In phases 2, 3, and 6, keep review subagents read-only. Allow only inspection
and non-destructive checks that leave the target repository and external state
untouched. Prohibit code or file changes in the target repository and all
external writes. Apply the same limits to fallback role passes. Frame each
assignment neutrally around the question, scope, and evidence to inspect.
Ask what supports or falsifies the claim. Withhold preferred answers and
expected conclusions.

| Subagent | Required output |
| --- | --- |
| Business / product analyst | Problem, user outcome and value, scope and non-goals, glossary, constraints and implicit assumptions, and an acceptance criterion mapped to its authority for each required behavior. Check whether a simpler solution or smaller scope already solves the business problem. Distinguish approved requirements from proposed refinements. |
| Architect / senior developer | Trace from the shipped client or command through the launcher, admission, adapters, composition root and concrete host to service, state owner, and effect boundary. Record supported operations, contracts, dependencies, installation/configuration and automation wiring. Compare feasible options with ownership, migration, compatibility, rollback, and effort implications. |
| Tester / QA | Given / When / Then examples by criterion, including success, denial, edges, determinism, failure and recovery as applicable. Give each criterion its required evidence level, verification procedure, prerequisites, and observed result or explicitly pending status. Identify substitutions and gaps between current evidence and the claimed behavior. |

1. Check subagent availability and permissions.
2. If unavailable, record the specific limitation, then proceed with three
   separate sequential role passes. Label the mode exactly
   `single-agent role passes (no subagents spawned)` when no subagents were
   spawned.
3. If delegation fails after a partial launch, record which agents actually ran
   and which reviews were lead-agent role passes. Retry recoverable delegation
   failures within scope.

Apply the same output contract and cross-checks in fallback mode, and attribute
reviews accurately.

### Shared output contract for every role and the lead

Use stable claim and criterion IDs. Record the role responsible for a claim in
Owner and its check disposition in Status, such as pending, checked, or
blocked. Apply the classifications during initial analysis, cross-checks,
and completion review.

| Claim ID | Criterion ID | Owner | Classification | Claim | Source / verification action | Status |
| --- | --- | --- | --- | --- | --- | --- |

- `VERIFIED` means the role directly inspected the source or observed the
  check for the precise claim. Cite a path plus symbol or line at the inspected
  revision, an issue/ADR reference and relevant section, an executed command
  and observed result, or an inspected evidence artifact with candidate
  bindings. Identify relevant local changes. State the scope of each source.
- `ASSUMPTION` records a tentative statement, its impact, and a concrete
  verification step. Record the source of user acceptance if applicable.
- `UNKNOWN` records missing, inaccessible, or conflicting information, its
  impact, and the targeted investigation or decision needed to resolve it.

Classify factual statements about code, files, contracts, behavior, issue
status and checks individually. Trace a claim from a peer back to its source
before marking it verified. Inspecting a requirement proves what it specifies.
Verifying runtime behavior requires the named path and evidence level for the
exact candidate and scope. Record commands planned separately from commands
run. Report missing prerequisites as `NOT_RUN` or `BLOCKED`. Issue status,
estimates, and confidence scores establish no delivery evidence.

## Phase 3 — Cross-check, synthesize, and select an option

Collect all initial outputs. Send each role the other two ledgers and ask it to
challenge their key claims, prerequisites and proposed conclusions by claim ID.
For example, the architect follows the runtime path behind a product
expectation, QA checks the evidence level behind an implementation claim, and
the analyst checks that the proposed behavior and examples satisfy the
acceptance criteria. In fallback mode, perform the same cross-checks in the
respective role passes and label their provenance.

Compare how the three roles use glossary terms. Check for the same term
referring to different behaviors, entities, or lifecycle states, and for
different terms referring to the same concept. Resolve collisions against an
authoritative definition or concrete example and update the shared glossary.

| Claim ID | Challenger | Source supports claim? | Discrepancy / glossary drift | Resolution |
| --- | --- | --- | --- | --- |

Send discrepancies back to the owning role for correction or a targeted check.
Record the supporting source for each resolution or the owner and next check
for an open item. Include resolved and open discrepancies in the final report
and state the effect of open items on the gate.

Have all three roles compare the same feasible options.

| Option | Product value and scope | System constraints and ownership | Verification and evidence | Trade-offs and claim IDs |
| --- | --- | --- | --- | --- |

Record the selected option and unresolved dissent. Base the decision on
applicable authority and evidence.

## Phase 4 — Example mapping, delivery gaps, and prerequisites

Use Example Mapping before filling the delivery-gap matrix. For each
criterion, record the rule, then concrete positive Given / When / Then
examples, then negative and edge examples, then open questions. Assign each
open question an owner and a next check. Carry the example IDs and questions
that affect verification into the matrix.

For example, given an installed client and a request without required consent,
when the client submits the request through the shipped launcher, then the
runtime denies it and the effect boundary records no change. Confirm the
actual rule, expected result and evidence level for the reviewed scope.

Use stable IDs and cover explicit and implicit behavior, named commands,
services, ports, contracts and evidence paths. Reconcile all child criteria
against the full parent. Record execution scope, substitutions and source
bindings for every report.

| EARS ID and source | Gherkin scenario and risk | Actual entry point and verification owner | Dependencies and state | Candidate and implementation link | Procedure, required level and expected outcome | Observed result and evidence link | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |

Keep one row per criterion and scenario in the durable work record. Plan
observable outcomes and owners before editing. On a head change identify
affected IDs, retain previous results as history and withhold VERIFIED
until evidence applies to the new candidate. See the
[worked example](../../../docs/engineering/project-lifecycle.md#completion-matrix).

Use `OPEN`, `BLOCKED`, `PARTIAL` or `VERIFIED` for matrix status. Assign
`VERIFIED` only when verification actually ran for the exact criterion scope
and required evidence level at the reviewed candidate. Map evidence using
`CONTRACT`, `COMPONENT`, `EXECUTABLE`, `INSTALLED_CLIENT`, `SHARED_SERVICE`
or `SYSTEM` as defined in [delivery-gaps.md](references/delivery-gaps.md).
Record any additional repository-required gates, such as coverage or real
database execution, alongside those levels.
Record prerequisite owners, issues, verified implementation state, contracts,
gates, ordering and included effort in the ledger defined there. Check cycles,
shared-file handoffs and unstable contracts before scheduling consumers.

## Phase 5 — Slice plan, effort, and gate decision

For each slice record its outcome, owning plane, implementation files, contract
changes, storage/deployment impact, tests and applicable coverage, rollback and
stop conditions. Estimate implementation, qualification and prerequisite effort
separately in engineer-days, distinguish elapsed calendar time, and state
whether foundations are included. Give ranges with assumptions and confidence.
Investigate material unknowns before refining estimates. Link dependencies in
the plan and epic when authorized, and preserve the owning plane's services.
Follow the target's required workflow where available. Otherwise record an
ordered implementation plan. Honor user-requested issue naming and existing
authorization.

Return one decision for the reviewed scope and record per-slice readiness.

Block `READY_FOR_WORKFLOW` if any load-bearing prerequisite depends on an
`UNKNOWN` or an unaccepted `ASSUMPTION`. Block `DONE` for the reviewed scope
and `VERIFIED` for any affected criterion if that criterion depends on either.
User acceptance of an assumption never substitutes for executed verification.

- `READY_FOR_WORKFLOW` requires testable criteria, verified applicable
  commands, clear behavior, ownership and contracts, and acyclic, executable
  ordering. Explicitly planned foundations can be included. Consumers wait for
  their prerequisite acceptance gates.
- `PROCEED_WITH_ACCEPTED_ASSUMPTIONS` applies when only documented,
  nonblocking assumptions remain. Cite the user's acceptance.
- `REQUIRES_REFINEMENT` identifies the exact blocking behavior, owner,
  contract, environment or evidence prerequisite and its resolution. Continue
  independent authorized work. Ask only for decisions or information that
  cannot be resolved within scope.

## Phase 6 — Verification and completion review

Before claiming `DONE` or closing an implemented slice, issue, or epic, rerun
the Three Amigos review against the delivered candidate. Send the updated
matrix, ledger and evidence locations to the three roles, subject to the QA
evidence ordering below. Reuse their
subagents when possible and apply the phase 2 delegation and fallback rules.
The analyst reconciles the complete acceptance scope, the architect checks the
concrete shipped path and actual prerequisites, and QA checks executed results
and exact evidence levels. Apply the phase 3 cross-check to new or changed
claims before reconciling the decision.

For critical or epic-wide acceptance, have QA independently check the raw
evidence against the criteria before seeing prior conclusions. Use a fresh QA
subagent for that role when earlier involvement risks confirmation bias and
delegation permits it. Record the choice, the reason, and any limits to
independence. Use the disclosed fallback when independent delegation is
unavailable.

Inspect commands, results, candidate source/artifact bindings, runtime
identity, substitutions, report status and limitations. Historical evidence
keeps its original scope. Unconfirmed criteria stay explicitly open with the
missing verification and owner. A `NOT_COMPLETE` report, unsupported required
operations, or missing required service blocks closure of that scope. Qualify
only the scope actually demonstrated. Track follow-on work without reducing
the original acceptance criteria.

For planning and readiness, report the gate decision, review mode and
participation, inspected revision and local changes, claim ledger, resolved
and open discrepancies, option decision, examples, matrix, prerequisite
ledger, and ordered slice plan. If a completion review runs later, report its
mode and participation separately, with the QA independence rationale when
applicable, executed evidence, and remaining open items.
