# Verify a development change

[#480](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/480)
adds an operator command for a terminal [structured session](../../crates/gateway-daemon/src/session_store.rs).
The operator owns the assignment, GitHub read credential, Git installations,
checkout metadata and PostgreSQL connection. An editing client must have no
access to the private profile, database or executable configuration.
Run only for an admitted workspace with trusted Git metadata and filters.
Confirm the effective store and migration revision against #476 before use.
This command grants no permissions and performs no capture. The existing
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

## Recovery

Exit 0 prints a verified receipt key and outcome. Exit 1 indicates a recorded
failed or cancelled result. Exit 2 reports a bounded error. For a stop before
a PR or CI allocation exists, retain the original #271 terminal diagnostic.
Never invent identifiers to populate a profile.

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
return early without that variable. Tests exercise real Git edits, simulated
GitHub responses, transaction replay, archive lookup and fresh-process recovery.
Installed Codex, actual PR checks and independent SYSTEM evidence remain
required for acceptance. Attach the [advisory references](advisory-receipts.md)
separately.
