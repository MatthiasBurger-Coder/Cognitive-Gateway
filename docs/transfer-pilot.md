# Two-task development pilot

Run `python3 -B scripts/transfer_pilot.py < private-summary.json` offline.
The [synthetic example](../tests/scripts/test_transfer_pilot.py) defines the
pilot-v1 input. Use scoped lowercase 64-digit hexadecimal evidence IDs.
Keep the mapping private. Only positive issue and PR numbers, client names,
evidence references and comparison results enter the local report.

Before exposure, register two related tasks and freeze the comparison
controls, isolation record and separate authorization. Keep task A's PR
open and preserve both checkouts. Record the ordered events with independent
evidence. After restart admit task B separately and recheck both checkouts,
client permissions, owner and lesson at lookup time. Record an actual change.
Collect separate proofs for denied access, changed owner, stale advice,
ordinary ongoing use and opt-out. Re-run after any drift.

For the comparison, use an isolated previously unassisted control.
Keep mandatory protections enabled and exclude control data from learning.
Use the same decision coding in both arms. Record direct reads separately
from assisted retrieval. Each metric lists control, assisted and the signed
difference. Missing measurements stay null. Retain unfavorable outcomes.

The tool checks consistency of operator attestations. It cannot grant access,
authenticate evidence or establish causality. QA must verify each reference
against its source. No comparison runs or data publication occur here.
A real pilot and separately authorized redacted report remain due under #475.

## Check a proposed pair and reconcile consultation evidence

Run `python3 -B scripts/transfer_pilot.py --assess < private-check.json`
before exposing either arm. Repeat with the signed module choice and
observed edit target after the run. The ordinary pilot-v1 command above
keeps its existing input and output. Inspect the JSON status even when
the command exits successfully.

Use the [assessment fixture](../tests/scripts/test_transfer_pilot.py)
for the structure of `transfer-check-v1`. Generate opaque references
consistently within one authorized comparison. Keep the mapping private.

* Each of `source` and `target` has positive integer `issue` and `pr`,
  a scoped `revision` reference and a `paths` array of scoped exact path
  references. Supply A's changed files and B's single intended edit target.
  Bind `session`, `owner`, `scope` and `constraints` to independent
  assignment and profile evidence. Use the same ordered constraints as
  [lesson reuse](engineering/lesson-reuse.md). Omit unavailable bindings.
  A client session label alone does not establish a session assignment.
* Use `provenance` of `inspect-experience` for the intended review route.
  Recheck the actual route against its receipt. A project fact or manual
  handoff cannot fill this role. Preflight can identify an incompatible
  pair even before a lesson is chosen.
* Supply `pilot` as a pilot-v1 input with an extra `scope` reference on
  each task. Supply `consultation` from independent evidence. Its
  `source` and `target` must repeat issue, PR, revision, owner, scope and
  session. Its `module`, `constraints` and `lesson` bind the signed choice
  to the edit target, constraint set and applied lesson. Its `retrieval`
  and `decision` identify the timeline proofs. Its `assisted` and `applied`
  identify the assisted retrieval and resulting decision.

| Status | Meaning |
|---|---|
| `blocked` | Unsuitable setup, inconsistent evidence or unchanged decision. Inspect the reasons before continuing. |
| `awaiting_evidence` | Preliminary bindings agree. The pilot or consultation evidence is absent. |
| `attestations_consistent` | References agree and decisions differ. Independent QA must still authenticate the records and assess attribution. |

No status authorizes capture, approves a lesson or proves automatic
learning. Do not copy a project fact, inferred identifier or mock receipt
into a missing field. Keep the original artifacts when a new pair is needed.
