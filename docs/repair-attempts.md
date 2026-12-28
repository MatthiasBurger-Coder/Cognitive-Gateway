# Scoped repair diagnostics

[#537](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/537)
adds a task-local [application port](../crates/gateway-application/src/sessions/attempts.rs)
to the [PostgreSQL session adapter](../crates/gateway-daemon/src/session_store_attempts.rs).
An admitting host calls `AttemptJournal::record_attempt` with its immutable
owner, worktree digest, session, run, repository, issue and scope. The attempt
ID and all diagnostic references must be canonical, nonzero SHA-256 digests
of versioned redacted references. Keep prompts, source, paths, credentials,
command output and arbitrary labels outside this journal.

## Source and authorization

The host must supply a trusted, current, local `AttemptSource` for the
[#526 case feed](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/526).
Authorize the exact task, including its worktree, independently of any client
request. Resolve the scoped attempt ID to the reviewed boundary and its
references. An acquisition failure returns an error. Return `None` only for
a definitively revoked reference. This interface performs no remote work
under the journal lock. Live feed integration remains with #526. An old
development receipt alone supplies no attempt ID.

Use the exact [#480 receipt](../crates/gateway-daemon/src/session_store_development.rs)
key. The adapter checks the current terminal session and locks the scoped
receipt in the same transaction as the ordinal. A failed result requires a
failure class. A verified repair has no failure class and cannot be transient.
Missing checks or time, cancellation, quarantine and scope mismatches prevent
use. No successful-execution, lesson or training write occurs. The separate
#482 review and #483 recall path controls any later advice.

## Read and retention

Call `AttemptJournal::diagnostics` again for every use. The original task
and current source must still authorize each reference. Return values are
point-in-time observations. Discard cached output on denial or failure.
The ordinal is the one-based immutable position in a per-run journal of at
most 256 slots. PostgreSQL serializes arrivals and supplies UTC milliseconds
under the row lock. Identical replay returns the original ordinal. A changed
binding or another ID for the same receipt is rejected.

Failed diagnostics become ineligible after 30 days or earlier on revocation.
Readback removes expired and revoked diagnostic references while retaining
the slot and receipt digest to prevent replay or renumbering. A full journal
refuses new attempts. Disable the caller to roll back without rewriting
existing sessions or development receipts.

## Focused shared-service checks

From a trusted Linux checkout with Docker and the test toolchain, run

```sh
python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_repair_
```

The [tests](../crates/gateway-daemon/src/session_store_attempt_tests.rs)
use PostgreSQL, separate connections, archived sessions and a controlled
attempt source. They exercise equal timestamps, reverse replay, concurrent
failures, receipt disputes, expiry, revocation and zero positive projections.
Installed-client advice and production case capture require separate evidence.
