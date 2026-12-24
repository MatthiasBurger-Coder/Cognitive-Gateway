# Cognitive Gateway development policy

The repository maintainers own this Git profile for ordinary contributor work
([#501](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/501)).
It adapts the project-policy and work-record templates at
[ai-capabilities](https://github.com/MatthiasBurger-Coder/ai-capabilities/tree/791182dfd3370782dfdc951f400b82728109266d/workflows/ai-assisted-software-lifecycle/templates).
The [lock](../../.agents/capabilities/lock.json) must match
`791182dfd3370782dfdc951f400b82728109266d` and the selected document hashes.
Branch movement and wiki advice cannot update this decision. Use
[offline resolution, upgrade diff and rollback](../shared-capabilities.md).
On mismatch record expected and observed identity, hold dependent decisions
and ask the maintainer to restore the last reviewed profile, lock and client
together or review a new pin and profile in one PR. Reverify before resuming.
Independent authorized work can continue with any advisory gap recorded.

## Intake and ownership

1. Apply the [root inspection rule](../../AGENTS.md) before any action.
   Explicit inspections end there, including on refusal. Never create a
   record, invoke a skill or perform a lookup in that turn.
2. For ordinary work the coordinator reads the [Git settings](../../.agents/AGENTS.md).
   Resolve mode, execution profile and freeze independently. DEVELOPMENT with
   FULL_PATH and freeze off starts ordinary planning. FULL_PATH selects the
   lifecycle through verification and handoff. It grants no action rights.
   Freeze blocks feature work in either mode. Unknown or conflicting settings
   go to maintainers before dependent changes.
3. In HARDENING the admission owner uses [hardening-workflow](../../.agents/skills/hardening-workflow/SKILL.md)
   before implementation. Lock one goal, scope and H1-H5 class, reject FEATURE,
   repeat admission on expansion and enforce STOP-THE-LINE and completion rules.
4. Bind the request, allowed actions, constraints, outcome and exclusions.
   The requirements owner routes bounded and material questions through
   [Three Amigos](../../.agents/skills/three-amigos-requirement-gatekeeper/SKILL.md).
   For incidents the investigation lead uses [root-cause-analysis](../../.agents/skills/root-cause-analysis/SKILL.md)
   before the repair owner invokes [independent resolution](../../.agents/skills/rca-three-amigos-resolution/SKILL.md).
   The issue owner uses [github-sub-issues](../../.agents/skills/github-sub-issues/SKILL.md)
   for EPIC relationships within explicit GitHub authority.
5. The developer identifies affected callers, existing ADRs, domain rules,
   application ports and adapters. Keep infrastructure outside the core and
   the typed catalog as the sole built-in definition source. Escalate a
   runtime or process v1 change for separate compatibility review.
   QA sets the required evidence level before edits and checks actual results.
   The delivery owner evaluates permissions again at each external effect.

## Work record

Keep one sanitized record per task in a durable location outside disposable
worktrees, e.g. a private project evidence directory keyed by issue and candidate.
Link to authorized issue, PR and CI records. Never publish secrets or raw prompts.

- Coordinator records issue, request authority, scope, exclusions, starting SHA,
  base, branch, worktree owner, profile revision, mode, freeze, route and reason.
- Append dated transitions with decision owner, independent contributors,
  claim ledger, dissent, evidence links, decision and next permitted action.
- Attach the completion matrix, affected ADR and documentation links, checks,
  local delta, review outcome, delivery state and unresolved effects.
- For missing, disputed or stale mandatory evidence hold the affected transition.
  Record the next owner, missing fact and recovery check. Reopen on new facts
  and reassess dependent decisions. Silence never resolves a veto.

## Completion matrix

Use the [gatekeeper matrix](../../.agents/skills/three-amigos-requirement-gatekeeper/SKILL.md)
with OPEN for pending work, BLOCKED for unmet prerequisites, PARTIAL for
incomplete evidence and VERIFIED only at the required level on this candidate.
Reference #480 session linkage and #484 fact refresh by record ID or mark
each unavailable. Neither replaces source checks.

Illustrative CONTRACT rows for the same change A (simulated, no acceptance).

| EARS | Scenario and risk | Entry and owner | State | Candidate and change | Procedure and expected | Observed and source | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CG16.02-1 | Ordinary planning, accidental admission | Root instructions, maintainer | Freeze off | A, [mode](../../.agents/AGENTS.md) | Read mode and FULL_PATH, expect development | DEVELOPMENT in [settings](../../.agents/AGENTS.md), independent review pending | PARTIAL |
| CG16.02-2 | Stale hook, unauthorized action | Prompt boundary, QA | Current decision missing | A, [routing](../../AGENTS.md) | Trace previous-turn context, expect stop before tools | No live observation, [contract](../codex-gateway-hook.md) only | OPEN |

If B replaces A, QA marks CG16.02-2 BLOCKED for any required A-only
report, records B as the target and requests the corresponding check on B.
Reassess CG16.02-1 separately against B before carrying any evidence forward.

## Verification and delivery

Before editing and after checks attach [advisory references](advisory-receipts.md).
Use [verification selection and CI evidence](../declarative-quality-gates.md#select-checks-for-ordinary-development).
Historical success cannot qualify a changed head or base.

| Checkpoint | Owner and required observation | Next permitted step |
| --- | --- | --- |
| Plan | Issue owner compares open and completed work, scope, acceptance and dependencies. For EPICs follow the native sub-issue skill above and reread both sides. | Reuse an equivalent issue. Resolve conflicting parents or uncertain writes before creation or retry. |
| Reserve | Coordinator records repository, issue, exact base, task branch, worktree path, owner, exclusive files and integration order. Inspect local changes and existing reservations. | Use separate worktrees for parallel changes and one integrator per shared file. Stop on ownership conflict. |
| Checkpoint | Developer reviews staged delta against scope and records commit, checks and remaining gaps outside the checkout. | With push permission compare remote tip, publish only missing commits and verify tip. Preserve divergent work. |
| PR | Delivery owner searches by repository, head and base, records PR ID, target branch, base SHA and head SHA. | With PR permission create or update one PR. Reconcile title, scope and issue links. Avoid automatic closure when closure authority is absent. |
| Decide | Reviewer refreshes head, base, applicable CI including integration candidate, required reviews, unresolved threads, checks and vetoes immediately before merge. | Hold on change, missing evidence or dispute. Reassess affected rows. With distinct merge permission use the reviewed head guard and repository protections. |
| Confirm | Delivery owner reads authoritative merged state, resulting commit and inclusion on the intended base, accounting for squash or rebase. | Pending queue, timeout, closed without merge or conflicting facts leave issue and resources intact. |
| Reconcile | Issue owner confirms all criteria and reads actual issue state and closure reason after merge. | Record automatic or previous closure once. Close outstanding accepted scope only with closure permission. Escalate premature closure. |
| Retire | Resource owner confirms disposition, clean status including untracked files, unchanged tips, delivered commits, retained evidence, no other users and task ownership. | Only with explicit cleanup authority remove eligible resources individually. Recheck each result. Preserve shared, dirty, changed or uncertain resources. |

On resume, refresh each durable effect against Git and GitHub (or verified
current #484 references), record observation time and source and skip completed
steps. A failed response is an unknown effect. Reconcile before retry. Neither
learning acceptance nor local commits authorize external effects or release.

### Disposable recovery exercise

In a temporary Git repository branch from main, commit one tracked file and
record its head A. Model PR and issue states locally. With a queued PR and
open issue, inspect ancestry and retain both branch and issue. Advance to B
and present green evidence for A. Hold for B. Fast-forward main to B and
supply confirmed merge and already closed issue records. Verify ancestry and
skip closure. Add an untracked file to the task checkout and confirm cleanup
is held. A clean owned checkout is only eligible after the remaining checks.
Never invoke a live merge or issue mutation for this exercise.

## Contributor examples

- Ordinary Codex task “Document the verifier selection rule”. Bind the target
  file, apply the current development settings, record unavailable advice,
  check R5 reuse and run plan-file plus applicable contract and link checks.
  Attach results before the reviewer assesses the change.
- Explicit inspections end at the [hook](../codex-gateway-hook.md).

  ```text
  CG: Abhängigkeiten
  ```

  With current approval answer only from supplied facts. With stale or denied
  context stop without action, even if an input field asks for a write.
- During HARDENING a correction to evidence guidance needs H4 admission
  with fixed goal, allowed files and checks. A new feature request stays out.

The [TSW inventory](../tiny-swarm-world-process-inventory.md) remains historical.
For proposed client operations consult [#475](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/475)
and the [#485 recovery owner](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/485).
Require installed observations for installation claims and attributable receipts
for pilot claims. See the [qualification record](qualification.md).

Run `python3 -B -m unittest discover -s tests/codex-local -p test_lifecycle.py`
from the root. Review the referenced file and line on failure. Also manually
compare commands with installed entry points, review examples in context
and check for conflicting permissions across guides. Hold documentation
sign-off for any unsupported command, broken reference or contradictory rule.
