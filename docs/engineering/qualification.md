# EPIC-16 adoption audit

[Parent #501](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/501)
remains open. This record covers contributor guidance and contract checks.
The [policy](project-lifecycle.md) governs ordinary work. No product catalog,
process v1, host permission, database or client implementation changed.

## Real baseline

[Issue #544](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/544)
scoped a customer-search modification under TST-01 through TST-03.
[PR #547](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/547)
targeted main at `d072e49db858779cfaf56842a12a633a1ff77876` with head
`d5c976f6dc5810b66001e38e14ed738bec9dc249`. GitHub recorded merge
`e5a4c39f34e0d14a2813eb8c47ffd85e4d8732ce`.
Review [format](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496369),
[Rust and quality](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496488)
and [closure](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496331)
against that head only. The [receiver report](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/d5c976f6dc5810b66001e38e14ed738bec9dc249/docs/ordinary-input-qualification.md#customer-search-modification)
reports 16 installed cases and nine synthetic tests. It stops before completion.
No submitted PR review or attributable pair of pre-edit reads was identified.
The merge shows a delivery effect. Authority, mode selection, independent
review and use of this later policy cannot be reconstructed from that effect.

## Candidate walkthrough

The coordinator bound ordinary implementation authority to a local task
branch from the merge above, DEVELOPMENT, FULL_PATH, freeze off. Parallel
owners handled #505, #507 and #508 in isolated checkouts. The coordinator
integrated the shared policy. No publication, closure or cleanup decision
is implied. Verifier planning was unavailable. No historical results or
review suggestions were returned. Work continued unassisted using Git.

The following manual contract observations at `361d0ef` group the scenarios
by relevant EARS suffix. The #511 row adds the subsequent baseline review. Each row is PARTIAL pending
candidate review and applicable checks, except the blocked live gate.
Repeat against the proposed head and record actual results externally.

| Child and ID prefix | -1 procedure and observation | -2 countercheck and observation | Owner and source |
| --- | --- | --- | --- |
| #502 CG16.01 | Compare policy and lock, identical SHA independent of branch | Substitute a different pin on paper, dependent decision held for restoration | Maintainer, [profile](project-lifecycle.md) |
| #503 CG16.02 | Read effective settings, ordinary planning allowed, unadmitted hardening held | Walk current approval versus missing, denied, unsupported and old context, only current bounded answer allowed | Hook owner, [root](../../AGENTS.md) |
| #504 CG16.03 | Trace #479 through R4 and R6, return to owner, equivalent bounded R5 evidence reusable | Simulated key user leaves acceptance open | Requirements, [selection](../../.agents/skills/three-amigos-requirement-gatekeeper/SKILL.md) |
| #505 CG16.04 | Trace confirmed cause and risks once into independent Gate 2 | Invalidate cause or remove contributor, no repair approval | Incident lead, [resolution](../../.agents/skills/rca-three-amigos-resolution/SKILL.md) |
| #506 CG16.05 | Compare the two distinct procedures and owners | Replace A with B, old report cannot verify CG16.02-2 | QA, [matrix](project-lifecycle.md#completion-matrix) |
| #507 CG16.06 | Inspect run-file guard, declared association needs explicit selection | Remove database or shard on paper, narrower results survive, full gate held | QA, [checks](../declarative-quality-gates.md) |
| #508 CG16.07 | Apply simulated R1, timeout test added | Simulate timeout and pending P, no use or new rights | Developer, [examples](advisory-receipts.md) |
| #509 CG16.08 | In temporary Git, fast-forward B and model closed issue, skip closure, untracked file blocks cleanup | Before merge A absent from main, queued state retained, A evidence stale after B | Delivery owner, [exercise](project-lifecycle.md#disposable-recovery-exercise) |
| #510 CG16.09 | Follow profile links to five owners | Inject edit request and invented route, both reported with file and line | Maintainer, [audit](../../tests/codex-local/test_lifecycle.py) |
| #511 CG16.10 | BLOCKED, baseline lacks attributable pilot and adopted review | Old CI plus fixtures leave live acceptance open | Pilot owner, [handoff](advisory-receipts.md) |

## Review of the integrated candidate

At `04eb7ff` a clean Linux clone ran 41 Gateway hook tests, four lifecycle
tests, six resolver tests and four shard fixture tests successfully. The
first WSL run in a Windows-linked worktree could not resolve its Git path.
The native clone restored that prerequisite. These are focused contract
checks. Shard fixtures do not execute the full gate.

Separate analyst, architecture and QA reviews identified a stale README
CI description, ambiguous learning ownership and two missing negative
examples. Compare the corrected README with the [workflow](../../.github/workflows/rust.yml).
The audit now flags an inline inspection used to justify an edit and an
invented flag on a valid route. Review surrounding prose manually as well.
Repeat the focused checks after these corrections before using the results.

## Live decision

For CG16-E1 through E4, the reviewer must trace a real adopted issue and PR
from request authority, mode and review findings to applicable CI, head and
base, delivery decision and [client references](advisory-receipts.md).
Compare the separate Pi and Codex calls with Git and record their influence.
Reuse [#477](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477)
or equivalent accepted [#486](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/486)
evidence once. Both client records remain unavailable here. #479 pre-edit,
#480 linkage, #481 capture, #482 curation, #483 reuse, #484 refresh and
#485 recovery remain unverified for this task. Only #486 under #475 owns
two-task learning acceptance. Keep #511 and EPIC closure blocked.
