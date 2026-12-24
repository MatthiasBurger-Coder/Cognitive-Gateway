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
