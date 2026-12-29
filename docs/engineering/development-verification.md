# Verify a development change

[#480](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/480)
adds an operator command for a terminal [structured session](../../crates/gateway-daemon/src/session_store.rs).
The operator owns the assignment, GitHub read credential, Git installations,
checkout metadata and PostgreSQL connection. An editing client must have no
access to the private profile, database or executable configuration.
Run only for an admitted workspace with trusted Git metadata and filters.
Confirm the effective store and migration revision against #476 before use.
Capture requires a private profile with the additional admission below. The existing
[connector handoff](../../crates/gateway-daemon/src/local_sessions/experience.rs)
still requires connector evidence. Review, Sonar and delivery gates remain separate.

## Operator procedure

Build with `cargo build --locked -p gateway-daemon --bin cg-verify-development`.
Run the resulting binary with one absolute private JSON file path. On Unix
the file must belong to the verifier, mode 0400 or 0600, under trusted
directories on a native filesystem. Unsupported ACL checks fail closed.
Use a private profile outside both checkouts. Never commit or log it.

The [profile](../../crates/gateway-daemon/src/development/operator.rs) has these fields.

- `database` points to the admitted session store using the existing runtime role.
- `account` is the numeric GitHub reader ID. The PR author can supply the
  read access through a private `token`. The command authenticates the
  reader with GitHub and only uses GET requests.
- `verifier_app` pins the GitHub Actions app ID (15368 on GitHub.com).
  GitHub identifies this app as the producer of the suite and each check.
- `git` and `curl` are absolute trusted executable paths. `workspace` identifies
  the actual editing root and `checkout` a distinct independent checkout.
  Prepare both at the final revision. Verification reads them without fetching.
- `assignment` follows the [typed contract](../../crates/gateway-application/src/sessions/development.rs).
  Obtain owner, scope, session, run and revision from #271. Pin the policy SHA-256,
  repository ID, issue and PR numbers independently of PR text.
  Set `reader_account` and `verifier_app` to the corresponding operator
  settings. Pin `check_suite` to the run's numeric `check_suite_id`.
  Record full lowercase Git SHA-1 IDs for base, head, tree, synthetic merge and
  reviewed workflow blob. Supply the exact base-to-head paths with renames
  represented as deletion and addition. Pin workflow ID and path, CI run ID,
  attempt and the three distinct job names in test, architecture and aggregate
  CI order. Review the pinned workflow and its dependencies for these semantics.
  Never import a client-generated assignment as operator authority.

Only same-repository open PRs with a current base ancestor, identical head and
merge trees and an unchanged approved workflow qualify. The latest matching
pull request run and its suite must identify this PR, base and head.
For each job in the selected attempt the verifier fetches the check run by
ID and compares its app, suite, head, name, completion and conclusion.
Legacy profiles with only `verifier_account` cannot establish these facts.
Keep old receipts for audit and verify a fresh attempt. Missing associations,
partial responses, changed workflow files, hidden index entries, dirty files
and stale attempts cannot establish success. GitHub reads inherit the existing
bounded reader. Oversized responses fail closed. Checks are point-in-time
observations. Reverify after any change.

## Automatic pending capture

For [#481](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/481),
first confirm the effective session store and schema revision against
[#563](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/563).
Set `capture_admission` in the private verifier profile to the absolute path
of the current private workspace admission. Omit it for verification alone,
including measurement controls. Keep test profiles, scopes and databases
separate from production. The workspace must be the mapped repository root.
Its owner and canonical scope must match the assignment. The private
`sessions.store_file` must select the same connection string as `database`.

In that mapping enable sessions, restrict `sessions.issuers` to the bound
principal and set a positive `sessions.experience_retention_seconds` under
the operator's retention policy. For example, an hour for principal
`operator` uses these fields within the existing sessions object.

```json
{
  "enabled": true,
  "issuers": ["operator"],
  "experience_retention_seconds": 3600
}
```

With capture enabled, a verified journal commit automatically triggers the
[pending handoff](../../crates/gateway-daemon/src/local_sessions/development_capture.rs).
The entry and admission decision commit together. The scoped ID is
`experience-<run>`. Provenance references the journal key and the digest
covers the entire receipt. Identical retries reuse the original entry.
There is no automatic validation, advice publication or external dispatch.
For [independent review](../governed-memory.md#review-captured-experience),
provide a verification-only profile for each reviewable session. Keep
`capture_admission` absent in those profiles.

## Link a reviewed repair

For [#528](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/528)
first journal the failing test job with the normal verifier while its PR head
is current. Keep the same terminal session, run, repository, issue, PR,
policy and workflow for the fix. Pin a different head, tree, CI run and
check suite. The failed commit must be an ancestor of the fix in both
checkouts. Reproduce the failure on the new lineage after a history rewrite.
Use the same first job with a dedicated step running just the regression.
Set `decision.regression` to the lowercase SHA-256 of that exact UTF-8 step
name. Independently review its workflow definition. The verifier fetches both
Actions jobs by their receipt IDs and requires one matching completed step,
first with `failure`, then with `success`. A skipped, renamed or duplicated
step cannot qualify. Keep job and step output out of the evidence files.

Before the first verification of the fix, set optional `repair_grant` in
both the capture profile and the verification-only curation profile to the
absolute path of the same private [grant](../../crates/gateway-daemon/src/development/operator/repair.rs).
The grant contains the complete `failed` and `fixed` assignments,
`expires_at` in Unix seconds, the absolute `trace_profile` path for the
[failed snapshot](../../crates/gateway-daemon/src/local_sessions/forensic.rs)
and a [decision](../../crates/gateway-application/src/forensics.rs) from the
independent review owner. Keep grants and traces outside both checkouts.
Never derive approval from the trace or the editing client.

The verifier checks the authorized snapshot, failed journal and current
verification. Capture rechecks the grant while holding both receipt locks.
Only the failed receipt key, case digest and decision digest join the
existing receipt. Its content digest binds the pending experience and signed
review. Retries reuse one scoped entry. Existing receipts without this link
keep their original encoding. Do not retrofit a link to a completed attempt.

Use `--status` with the capture profile. A `linked` repair reports matching
references only. Curation and recall still require fresh admission, independent
validation and current evidence. Missing or revoked evidence withholds the
lesson. Unknown counts or `missing_or_denied` require operator investigation.
Remove the grant file to stop reuse, preserve both journal rows and leave the
optional advisory pilot running independently.

## Learning status and bounded recovery

Use the same operator profile and binary for [#485](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/485).
The example below sets a 120-second window. Choose a positive number of seconds
within the retention period. Keep the profile outside the repository.

```sh
cg-verify-development --status "$PRIVATE_PROFILE" 120
```

The [report](../../crates/gateway-daemon/src/learning_status.rs) covers one
assignment and CI attempt per invocation. It reads a consistent PostgreSQL
snapshot with the runtime role. It performs no writes, Git operations, remote
checks, replay or notification. A successful status command returns JSON even
for an outage. Check `status`, `action` and `alert`. A rejected profile or
admission exits 2 with a diagnostic code. Use the table below to correct it.

| Status | Operator response |
| --- | --- |
| `idle` | No verification receipt exists for this assignment. Confirm the selected task and attempt. |
| `capture_disabled` | The profile omits `capture_admission`. Restore it only when ready to resume. |
| `wrong_schema`, `store_unavailable`, `writes_denied` | Check migration and runtime role, connection and trust, or primary and write grants respectively. Read-only diagnostics check grants without attempting a write. |
| `zero_eligible` | The receipt records failure or cancellation. Inspect verification before expecting capture. |
| `unknown`, `disputed` | Check the window, observation time, clock, journal and evidence binding. Preserve all records. |
| `awaiting_capture`, `capture_failed`, `capture_stalled` | Compare elapsed time to the window. Inspect the consumer, admission and store. Recover once as described below. |
| `capture_expired` | Investigate the missed handoff. Do not extend retention to force a replay. |
| `acknowledgement_unconfirmed` | Admission already committed. Check for interruption after commit or a legacy capture without counters. Reverify once only if current. |
| `pending_review`, `reviewed` | Capture succeeded. Follow [curation](../governed-memory.md#review-captured-experience) and check current eligibility separately. |

Compare `counts.verified` with `counts.captured`. A capture requires both
the matching memory row and its first admission decision. Pending review
counts as captured even after a lost response. `reference` points to the
scoped verification journal. `last_verified_revision` identifies the terminal
session revision and `memory_revision` the current curation checkpoint.
`observed_at` and `last_progress` are Unix seconds for verification and
the latest verified or captured step. The capture alert starts when elapsed
time reaches the window without durable admission. Missing or zero windows
and undated receipts cannot trigger it. Deduplicate polls by `alert.id`.
The same incident stays active until capture or a change in evidence.
An outage or missing telemetry leaves counts unknown. Always retain the
last known incident until an authoritative read confirms recovery.

The existing journal stores `capture-progress-v1-<attempt key>` separately
from the immutable verification receipt. It counts failed handoff attempts,
including the bounded retry, and records successful acknowledgement. A null
failure count means no counter was observed. A crash or failed journal commit
can leave an attempt uncounted. No learning event triggers verification.

For optional lookup metrics set `consultation_receipt` to the absolute path
of the current private `turn-*` row in the [edit bridge](../../scripts/edit_consultation.py)
profile directory. Use only the authorized turn for this issue. Select the same
workspace, canonical scope and owner. Inaccessible, mismatched and older rows
yield `lookup: null`. A row covers one lookup. `lookup_ms` measures recall
and consultation through freshness checks. `hits` and `hit_rate` are 0 or 1.
For multiple assignments divide summed hits by summed lookups over distinct
receipts. `reuse` counts cached pre-edit uses and `lessons_presented` counts
advice shown. Proving a changed decision requires independent evidence under
[#483](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/483).
The report omits profile paths, prompts, credentials, source and test content.

To pause, remove `capture_admission` while retaining the original assignment
and all journal rows. After restart restore admission, inspect status, then
run `cg-verify-development "$PRIVATE_PROFILE"` once for a current missed
handoff. Read status again. Require one capture, no active alert and no extra
admission decision. Stop for reconciliation on conflicts or persistent errors.

## Recovery

Exit 0 prints a verified receipt key and outcome. Exit 1 indicates a recorded
failed or cancelled result. Exit 2 reports a bounded error. For a stop before
a PR or CI allocation exists, retain the original #271 terminal diagnostic.
Never invent identifiers to populate a profile.

Capture retries a storage failure once. After a lost response or persistent
failure, check the journal and memory decision, restore service and rerun
the same verifier profile. Each invocation verifies current evidence before
reuse. Remove `capture_admission` to pause capture. Preserve all rows.

| Capture diagnostic | Operator check |
| --- | --- |
| `CG_UNSUPPORTED_CAPABILITY` | Supply positive retention. |
| `CG_POLICY_DENIED` | Check private profile permissions, session enablement and the bound issuer. |
| `CG_SCOPE_DENIED` | Compare assignment, workspace mapping, owner and store selector. |
| `CG_STALE_REVISION` | Check for disputed evidence, conflicting run content or expired evidence. Eligibility starts at the first journal observation and ends before its expiry second. Undated legacy receipts remain historical. |
| `CG_SESSION_UNAVAILABLE` | Check the admission and store file paths, ownership and permissions. |
| `CG_STORAGE_UNAVAILABLE` | Check database availability, runtime role and migration revision before retry. |

The scoped `development-v1-` journal stores the attempt key and receipt in
one transaction. It uses the existing journal schema. Read
`PostgresSessionStore::development_history` for historical investigation only.
Reverify after uncertain commits. Identical observations leave the revision
unchanged. A conflicting tuple or stale observation quarantines the prior
entry. Hold reuse and refer disputes to the operator for reconciliation.
Do not erase evidence or manufacture a new attempt. To roll back, stop
invoking the command and retain the independent rows.

## Focused checks

Use a disposable migrated PostgreSQL instance and set
`CG_COGNITIVE_TEST_DATABASE` to its runtime connection before
`cargo test --locked -p gateway-daemon --lib development`. Database tests
return early without that variable. Set `CG_485_STATUS_BIN` to the absolute
path of the built `cg-verify-development` to compare process output with the
operator API before interruption, after restart and after recovery.
Tests exercise real Git edits, simulated
GitHub responses, transaction replay, archive lookup, concurrent capture, denied admission,
expiry boundaries and process exit after memory commit.
Installed Codex, actual PR checks and independent SYSTEM evidence remain
required for acceptance. Attach the [advisory references](advisory-receipts.md)
separately.
