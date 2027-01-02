# Observe one assigned GitHub Actions attempt

On native Linux an operator can invoke `cg-verify-development --observe-ci /absolute/watch.json`
once per observation. This is the first read-only GitHub slice of
[#659](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/659)
and [#660](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/660).
The [inventory](proactive-inventory.md) still blocks unsolicited sources and
external effects. Observation registers no schedule, calls no model and
creates no session. Local notification needs separate enrollment below.

## Enrollment

Provide two operator-owned private JSON files (0400 or 0600) outside the
editing workspace. The existing [development profile](../crates/gateway-daemon/src/development/operator.rs)
identifies a read-only GitHub account, token, absolute trusted curl executable
and one assigned PR attempt. The separate [watch](../crates/gateway-daemon/src/development/operator/ci.rs)
accepts these fields only.

| Field | Value |
|---|---|
| `profile` | Absolute development profile path |
| `assignment` | Independently approved [Assignment](../crates/gateway-application/src/sessions/development.rs) matching the entire profile assignment including owner, project, scope, revision, policy, run and attempt |
| `revision` | Positive operator watch revision |
| `cutoff`, `expires_at` | Inclusive start and exclusive end in Unix seconds, at most 24 hours apart |
| `automation_actor` | Positive GitHub user ID whose triggered runs should be ignored |
| `goal_branch` | Exact PR head branch, or null when the goal needs clarification |
| `local_notification` | Optional boolean, defaults to false. Allow one local file for a relevant failure or timeout |

Use one stable private profile directory per operator deployment. Review
the watch and profile together. Removing the watch blocks new reads.
An in-flight read checks both files again before assessment. No live
session policy or consent decision is inferred from these files.

## Output and restart

One call reads the account, repository, PR, check suite and latest workflow
run for the assigned head through [bounded HTTPS GETs](../crates/gateway-daemon/src/github_connector/http.rs)
(up to five calls of 20 seconds and 98,304 bytes each). A mismatched
assignment, missing provenance, invalid time, conflict, unavailable source
or failed checkpoint returns a session error and exit 2. A newer attempt
requires fresh enrollment.

The result includes an opaque attempt key, watch revision, observation
time, reason and `dispatch=false`. A self-trigger or unrelated branch
yields `NO_ACTION`. An incomplete relevant run yields `MONITOR`. A missing
goal or inconclusive result yields `CLARIFY`. A relevant failure or timeout
yields an advisory `NOTIFY`. Success yields `NO_ACTION`.

Only terminal runs create a private `ci-REPOSITORY-RUN-ATTEMPT.receipt`
beside the profile before output. Retain that file across invocations.
It stores the assignment, normalized observation and disposition without
credentials. Redelivery after a fresh source check yields `NO_ACTION`
with reason `replay`. Conflicting or partial records block processing.
Preserve them for operator review. Changing directories or losing storage
breaks local deduplication. A crash after checkpointing can lose the
advisory output. The checkpoint alone does not prove notification delivery.

## Private operator notification

For [#661](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/661)
set `local_notification` to true **before the first observation**. The
terminal receipt then binds the notice identity and payload to that
assignment and watch. Existing receipts cannot gain permission retroactively.
`--observe-ci` still only checkpoints. Use
`cg-verify-development --notify-ci /absolute/watch.json` for local delivery.
It uses the same bounded source read, then rechecks the watch, profile and
expiry immediately before publishing. Removing the watch blocks new
publication at that check. Revocation cannot retract an existing notice.

The [local channel](../crates/gateway-daemon/src/development/operator/ci/notification.rs)
is a private `ci-REPOSITORY-RUN-ATTEMPT.notice` file beside the receipt.
It contains the numeric repository, pull request, run and attempt, the
failure conclusion, timestamp and opaque correlation references. Use the
attempt key to review the enrolled assignment. Keep both files together.

* `PUBLISHED` confirms the file and directory were synced. It cannot confirm
  that a person read the message.
* `ALREADY_PRESENT` means the file matched byte for byte after a restart or
  retry. A missing file can be created from a matching revalidated receipt.
  Deleting it loses this local deduplication guarantee.
* `NOT_APPLICABLE` means the assessment did not qualify for notification.
* `CG_OUTCOME_UNKNOWN` stops delivery on an incomplete or conflicting
  channel record or uncertain write. Preserve the file for investigation.

The report's `dispatch=false` concerns task execution. A notice confers
no execution authority. No task, session claim or budget is created.
EPIC-08 still owns admission, reservations, current policy and consent
for any task handoff. Distributed delivery and external reconciliation
remain unqualified. This local channel cannot establish exactly-once
delivery across hosts or directory changes.
