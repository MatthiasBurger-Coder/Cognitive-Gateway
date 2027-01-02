# Observe one assigned GitHub Actions attempt

On native Linux an operator can invoke `cg-verify-development --observe-ci /absolute/watch.json`
once per observation. This is the first read-only GitHub slice of
[#659](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/659)
and [#660](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/660).
The [inventory](proactive-inventory.md) still blocks unsolicited sources and
external effects. Nothing registers a schedule, calls a model, creates a
session, captures learning evidence or sends a notification.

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
advisory output. No receipt proves delivery. Distributed claims, channel
reconciliation and governed task proposals remain open under
[#661](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/661).
