# C530 pilot measurement

## Decision before implementation

DEVELOPMENT, FULL_PATH, freeze off. The requested repair covers the offline
report and preflight. Baseline e99bee2a29430e09dd0349d821b39d8a0949a125
and Ubuntu pilot helper 868995c30e0354ac0ced237543cac04caa719f0ab0791fb1cd5c3152e3cf9dd9.
Gate 1 confirmed the reporting error in one independently checked RCA round.
E-tr-4, local check-pair.py lines 9 and 27–37, always reports false even
when checks change. E-rt-1/2, proof/build.py lines 6–25 and the saved
reply for pilot530-b-recheck-646, show a selected Git fact and a separate
manual lesson. E-cfg-1, all three admission mappings, lack sessions.
E-av-1/2, Git path lists from ebb81bf to 58e7fb1 and ef3d5af, have no
intersection. The exact module rule is in scripts/edit_consultation.py
lines 94–97 and local_sessions/curation.rs line 96.

The recurring RCA530-2 live hold remains MISSING_LIVE_ARTIFACT. The
operator owns the independent session assignment, protected #480 profile
and journal receipts. QA needs the matching failed and fixed workflow
steps and signed review. No live repair, retrospective admission or
change to the matching rule is authorized by this decision.

## Independent review and readiness

Gates 2–4 used three fresh read-only reviewers. Architecture proposed
separating consultation from transfer, engineering linked evidence and
QA distinct missing and inconsistent outcomes. A shares offline checks
with a local adapter. B keeps them only in WSL. C derives success from CI
and all three vetoed it because no CI result proves consultation.

| Role | A initial → final and score | B and score |
|---|---|---|
| Architecture | 5555535 → 5544535 (92) | 3332445 (62) |
| Engineering | 5554524 (93) | 4333445 (71) |
| QA | 5545535 (95) | 3333345 (63) |

Ratings follow the seven resolution criteria in order. Architecture
accepted engineering's adapter cost and QA's scope risk. Engineering
retained higher B elimination credit for the immediate case and higher
A regression credit conditional on negative tests. QA retained lower
B testability despite offline replay and challenged both reviewers on
cross-run attribution. All agreed on A (93.33 vs 65.33) for reporting
only. B risks divergence. Gate 5 requires the following local checks.

1. REG1. Preserve the old status and checksum. Run the new assessment on
   the original pair. Require blocked reasons for incompatible paths,
   missing sessions and project fact provenance, independent of CI.
2. REG2. Run Python unittest discovery for test_transfer_pilot.py and
   test_learning_report.py in tests/scripts. A matching pair without
   evidence awaits it. Reject changed scope, paths, constraints, sessions,
   revisions, provenance, recall or application links. Consistent synthetic
   links may only establish consistency of attestations.
3. REG3. Exercise the CLI and adapter with sanitized inputs. Preserve
   pilot-v1 behavior, exclude raw evidence and never claim live success.

Implement tests, offline checks, then adapter and documentation. Two
repair retries maximum. Restore the original checked helper and manifest
and revert this slice to roll back. Preserve the dated evidence.
The initial disposition was READY_FOR_IMPLEMENTATION for reporting only.

## Execution and completion

The new test first failed to import the missing assessment operation.
The previous constant and saved report establish the behavioral baseline.
The delivered [offline evaluator](../../scripts/transfer_pilot.py) has
SHA-256 `cade7c508630e5d144785de55295dc83dc59f74019ba871eb38a9266b061db64`.
The local adapter has SHA-256
`778cb30702bfcf137ff5f118319c57e0fe19a91b306e57099a8d020a108a0e2c`.
The Ubuntu pilot directory retains the original helper, manifest and
instructions under reporting-v1. The updated manifest check passed.

* REG1 passed. Under Ubuntu, `python3 -I -B check-pair.py` checked the
  original published heads 662d126 and 854092f. The local report at
  reporting-v1/current.json lists missing authenticated constraints,
  owner, scope and session, incompatible modules and unsupported origin.
  The adapter handles this project's historical fact receipts only.
* REG2 passed. The project verifier was unavailable for planning and
  execution. Prior verifier history was unavailable. Native
  `py -3 -B -m unittest discover -s tests/scripts -p test_transfer_pilot.py`
  passed eight tests. The same command with test_learning_report.py
  passed four. A fresh QA reviewer independently reran the eight pilot
  tests under WSL to avoid relying on the initial scoring discussion.
* REG3 passed. The [fixture](../../tests/scripts/test_transfer_pilot.py)
  was piped as JSON to the CLI. The legacy output matched reconcile.
  With --assess, the complete sample, omitted consultation and manual
  route gave attestations_consistent, awaiting_evidence and blocked
  respectively. Only status and reason codes were returned. Local links
  and whitespace were checked.

Architecture and engineering reviewed the delivered adapter, evaluator
and tests. Fresh QA verified the pinned evaluator and observed hold.
All three accepted this measurement change. Gate 6 passed for focused
verification. Gate 7 records CLOSED for C530 reporting alone. Use the
[pilot guide](../transfer-pilot.md) for future checks. Full qualification
was NOT_RUN. The #530 acceptance and #480 operator run remain BLOCKED.
