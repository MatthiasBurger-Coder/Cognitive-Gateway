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

## Repeated failures (#538)

The [recurrence rules](../crates/gateway-application/src/sessions/recurrence.rs)
apply only to one authorized task journal. Supply a trusted `AdvisorySource`
that resolves the admitted reader and current attempt references, including
the correlation supplied by [#524](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/524).
Call `RepairAdvisories::repair_advisories` at consultation or status time.
The host must obtain the reader identity independently of client arguments.
Withhold output when those mappings are unavailable.

The detector considers three distinct failures in the interval
`(receipt time − 600000 ms, receipt time]`. Use the committed ordinal for
ties. A backwards clock or a receipt in the future blocks counting pending
reconciliation. Check, target, normalized failure class, hypothesis and
supporting evidence revision must all match. Ignore classified transient
faults. Never join evidence across missing attempts.

The output includes one stable episode ID, three attempt references and a
route to [root cause review](../.agents/skills/root-cause-analysis/SKILL.md).
No retry, repair, budget change or permission follows. The existing two-run
RCA stop remains in force. Only an independently verified repair for the same
check and target closes the episode. Changed supporting references cannot
replace the original evidence for an already issued warning.

The first lookup records the episode and a digest of its supporting IDs under
the same PostgreSQL lock used for attempt order. Pi and Codex each claim
delivery at most once. A crash after commit can lose a client display.
Consult the repeatable Status reader to inspect the episode without consuming
either delivery. The host can use this projection alongside #485. The live
#524/#526 mapping and installed client display require separate qualification.
To suspend emission, stop requesting the advisory projection and preserve
the journal.

The shared-service checks above also exercise the lower time boundary, tied
delivery requests, replay after reopening the database, changed conditions,
clock regression, revoked references and verified reset. They use recorded
outcomes and never schedule a third repair.

## Warning before a risky edit (#584)

For an approved local #483 test recommendation, the independent reviewer can
also sign a `prevention` object on the validation statement. It contains the
`worktree`, `failed` and `repaired` digest references from the repair journal
and one bounded `risk` code. Supported codes are `compatibility`,
`incorrect_result`, `missing_validation` and `data_loss`. The current private
`experience_review.current_repairs` mapping must authorize the identical
object under that source session ID. Remove the mapping when the source
grant lapses. Old statements remain valid without a prevention claim.

The daemon checks the ordered failed and independently verified attempts,
their current #480 receipts, matching nontransient check, target and
applicability, the retention window and the exact reviewed repair assignment.
Only the risk code accompanies an eligible lesson. Missing authorization or
an unavailable pair suppresses the warning. No failed attempt becomes
cross-task advice or an example. This route uses local evidence only.

Set `warning_directory` on both [consultation profiles](edit-consultation.md)
to the same absolute private Linux directory (0700) outside the checkout.
The proposed edit must match the one reviewed module, scope, repository,
constraints and policy. On a freshly revalidated edit the shared
[warning adapter](../scripts/regression_warning.py) claims one display per
scope, risk and evidence generation by exclusive file creation. Pi and Codex
share the claim. A new approved lesson revision can produce a new warning.
The advisory changes neither the consultation decision nor effect authority.
Storage failure suppresses optional display. Remove `warning_directory` to
disable it.

A `warning-<id>` claim begins with unknown impact. A crash can prevent actual
display after a claim. Only the operator may supply an independent observation
through `observe(directory, id, effect, evidence)`, with a nonzero SHA-256
reference and either `dismissed` or `changed_decision`. The first
`effect-<id>` is immutable. Neither record establishes a verified repair or a
prevented failure. Keep the two records together for #539.

Run the shared-service tests with filter `session_store::tests::development`
after building `cg-local`. For both client contracts, build `cg-edit` and
`cg-mcp`, set `CG_EDIT_BIN` to their absolute directory and run
`python3 -B tests/scripts/check-edit-consultation.py`.
