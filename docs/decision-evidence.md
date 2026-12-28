# Evidence for a development decision

The [#585 operator view](../crates/gateway-daemon/src/development/operator/decision.rs)
joins a private [consultation receipt](engineering/advisory-receipts.md)
to an independently maintained work record. Viewing a suggestion does
not establish use. Keep the decision record and current grants outside
the model's control. Neither file trains a model or updates the journal.

## Operator procedure

Use a private [status profile](engineering/development-verification.md)
with the active capture admission and a selected consultation receipt.
Add absolute private paths `decision_record` and `decision_grants`.
Use a separate profile per task and decision. Before each invocation
refresh the grants from the current source, including both owners for
a shared publication. Remove revoked references immediately. Keep
the profile and selected files stable while reading.

The record has these fields.

| Field | Source |
| --- | --- |
| task | Exact development assignment key |
| decision | Opaque ID of the selected work record decision |
| client | `pi` or `codex` |
| receipt | The selected turn's `key` |
| direct_observation | Optional independent client observation ID |
| observations | Up to 256 objects with recommendation, source and revision IDs, optional presentation and independent review IDs |
| changes | Up to 256 independently observed changes with decision, presentation, evidence and boolean applied |

Use lowercase SHA-256 reference IDs throughout. For a publication use
only its opaque publication ID. The private grants object must contain
the same `task` and `decision`, boolean `display` and `export` permissions,
an exclusive UTC Unix second `expires_at`, and the currently disclosable
IDs in `references`. Only the admitting operator can establish that a
change occurred and was caused by the recommendation. Include an
explicit rejection only with separate rejection evidence.

Run either command for a fresh read.

```sh
cg-verify-development --explain /private/operator.json
cg-verify-development --export-decision /private/operator.json
```

Export requires both permissions. Neither command sends the result.
A missing or mismatched receipt leaves the lookup unavailable. The
report keeps direct client observations separate from CG contributions.
Repeated presentations of one recommendation count once per task. A
missing or ambiguous change receipt leaves influence unknown. Revoked
sources are omitted, so a restricted result cannot establish zero use.
Independent review remains separate from the observed decision.

## Focused check

Build `cargo build --locked -p gateway-daemon --bin cg-verify-development`.
Set `CG_485_STATUS_BIN` to the absolute binary path and run
`python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_development_capture_is_pending_and_replay_safe`.
The fixture uses disposable PostgreSQL and synthetic work records.
