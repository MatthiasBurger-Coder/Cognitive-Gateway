---
name: rca-three-amigos-resolution
description: >-
  Orchestrate evidence-backed incident resolution from confirmed root cause
  through independent Three Amigos solution discovery, repair approval,
  regression verification, and a durable decision record. Use when asked
  to carry a bug or incident through this chain or continue from its RCA.
---

# RCA-driven Three Amigos resolution

Use the [pinned guidance](../../capabilities/routes.json) for this decision.
Run `python3 -B .agents/capabilities/resolver.py rca-three-amigos-resolution`
from the project root within local permissions. Reuse an already verified
selection. Local gates below remain mandatory. If unavailable, record the
shared evidence gap and keep local restrictions.

Read the [resolution record contract](references/resolution-record.md). Use one
incident ID and preserve the RCA evidence IDs across the run. The lead owns the
record, handoffs, and gate decisions. Capture the requested scope and whether
the assignment authorizes diagnosis, planning, or implementation. Apply target
repository governance and its implementation workflow at the execution handoff.
In Cognitive Gateway, use the hardening workflow only when its mode applies.

## 1. Confirm the cause

Run [Root Cause Analysis](../root-cause-analysis/SKILL.md) or validate an
existing RCA against its quality gates and the current incident scope. Receive
the validated report outcome, scope and baseline revision, confirmed hypotheses
and causal edges, source evidence register, known limits, and correction options.
Keep the RCA read-only. When the RCA report is the only available input, resolve
its load-bearing evidence and causal links before admitting the handoff.

Check the [RCA stop gate](../root-cause-analysis/SKILL.md#stop-gate--loop-breaker)
on entry and before every repair retry, including for existing reports.
Honor holds before proceeding even when the cause is confirmed.

**Gate 1.** Apply [review selection](../three-amigos-requirement-gatekeeper/SKILL.md#review-selection-297)
on entry and return. After R1, route an unresolved dispute after reconciliation
or a recurring systemic question through R2 to its owner. Any authorized
Five Amigos recommendation returns via R6 with vetoes and local gates intact.

At R3 require `confirmed` and causal and risk evidence for the repair scope.
For `inconclusive`, uncertain or invalidated causes, reopen Gate 1 and
dependent decisions, block repair and return the evidence gap to diagnosis.
Name the owner and next acquisition. Resume RCA only with new evidence or
access within its round limit. Missing risk evidence goes to the risk owner
before discovery. With both requirements met, route once to Gate 2. On
resumption reuse the recorded handoff for unchanged evidence and scope.

## 2. Discover, score, and challenge solutions

Read the [Three Amigos gatekeeper](../three-amigos-requirement-gatekeeper/SKILL.md)
for its claim ledger, cross-check, example mapping, readiness, and completion
review. In this workflow use the three roles below in both reviews. The
Implementation Engineer owns the implementation plan and the trace to the
shipped path. The lead preserves the original user outcome and acceptance scope
through both reviews.

| Role | Independent contribution |
| --- | --- |
| Solution Architect | Propose a change to the confirmed causal path. Explain ownership, architecture fit, alternatives, and long-term maintenance. |
| Implementation Engineer | Propose a feasible repair. Trace the concrete execution path and give dependencies, side effects, ordered implementation, effort, and rollback. |
| Quality & Risk Engineer | Propose a repair or preventive control that interrupts the causal path. Give counterexamples, regression risks, acceptance criteria, and the required evidence level. |

**Gate 2.** When delegation is available and permitted, start three dedicated,
read-only reviewers with fresh contexts. Give them the same confirmed-cause
packet, scope, and output contract. Withhold the RCA's candidate preferences,
peer proposals, and the lead's preferred answer during initial discovery.
Collect a candidate or a specific blocking finding from each role before
sharing proposals. Record role participation. If delegation is unavailable or
partial, use the gatekeeper's role-pass fallback to prepare the analysis and
identify the missing independent review. Gate 2 remains open until all three
independent contributions are available and no load-bearing blocker remains.
Record one Gate 2 decision linking the incident, evidence and proposed
regression check ID. Name missing contributors explicitly. A simulated
Quality & Risk Engineer leaves that seat open. A pass permits scoring only.
Return agreement or a block via R6 to the originating owner.

**Gate 3.** Give every role the same candidate set and have each submit an
initial scorecard before seeing peer scores. Then have each challenge the other
two roles' assumptions, causal claims, and scores by ID. Document reconciled
claims, score changes, and remaining objections. Use the
[scoring and decision rules](references/resolution-record.md#scoring-and-decision)
for the final comparison.

**Gate 4.** Require a credible, evidence-linked explanation of how the selected
repair stops the confirmed mechanism for the full repair scope. Reject options
that only mitigate symptoms, even with a higher score. Require explicit agreement
from all three roles on the same eligible option. Allow one targeted
reconciliation round for material objections. If disagreement persists or all
options fail eligibility, record the unresolved decision and escalate to the
responsible owner. Escalation leaves implementation blocked. Reopen solution
review when the owner resolves the constraint or provides material new
evidence. Record what changed before starting another decision attempt.

## 3. Lock acceptance and hand off execution

**Gate 5.** Before production edits, capture the solution decision, its rejected
alternatives and reasons, the implementation and rollback plan, and the
Three Amigos readiness decision. Use Example Mapping to bind acceptance and
regression cases to the cause and selected option. For each required check record
the command or observation, expected baseline and repaired outcomes, required
evidence level, and applicable environment. Establish a baseline with an
applicable failing test or existing incident evidence and name the observation
that discriminates between causal removal and symptom masking. Record any
remaining baseline limitations with their impact on readiness. A missing
observation that can distinguish the cause from the symptom blocks readiness.
Persist the decision where authorized before the execution handoff and track
any storage blocker separately for Gate 7.

Hand off the approved scope to the target implementation workflow only when
Gates 1–5 pass and execution is authorized. Use the named plan and record the
delivered revision or artifact identity. Keep scope changes or new causal
assumptions subject to renewed review.

## 4. Verify and preserve the result

**Gate 6.** Execute the planned causal and regression checks against the
delivered candidate at the required evidence level. Require observable evidence
that the same fault mechanism can no longer produce the incident under the
agreed triggering conditions, along with passing regression checks for affected
paths. Run the gatekeeper completion review against the recorded evidence.
If a check fails, route an implementation mismatch back to execution under
the target workflow's retry limits, a disproved solution premise back to
solution discovery, and invalidated causal evidence back to RCA. Reopen the
affected gates before resuming execution. If the target workflow has no retry
limit, record a finite repair budget in the plan. Escalate when it is exhausted.
When a check is blocked, retain the exact blocker and leave the gate open.

**Gate 7.** Save and verify the completed resolution record in the authorized
durable location defined in the record contract. Close only when all seven
gates pass. Record open or escalated outcomes in the same format, including
their owner and the next required evidence or decision.
