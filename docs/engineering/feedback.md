# Consent to review feedback

The [#583](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/583)
operator pilot supports two deliberate inputs. A user can choose concise
or detailed reviews. A user can also report a recommendation to reuse
expired advice. Feedback can never mark a run successful or grant permission.
The [service](../../crates/gateway-daemon/src/local_sessions/feedback.rs)
does not ingest prompts, quoted directives or imported text.

## Setup

Build `cargo build --locked -p gateway-daemon --bin cg-feedback --bin cg-verify-development`.
Run the trusted binary in the admitted workspace root as its authorized
operator. Use the same private Linux admission, owner, session mapping,
store file, independent reviewer and policy as
[experience review](../governed-memory.md#review-captured-experience).
Add `feedback` inside `sessions.experience_review`. Set `user_key` to the
user's raw 32-byte Ed25519 public key as a JSON byte array, `styles` to
the project-approved subset of `["concise","detailed"]` and `corrections`
to a boolean. Keep the two signing keys separate from each other and
the operator. Leave feedback absent to disable it.

Call `cg-feedback "$ADMISSION" "$REQUEST"` with two absolute private files
outside the checkout. Only a trusted operator may prepare requests from a
deliberate user action. A request has exactly one operation. Never forward a
conversation or use a signing key without the signer's explicit decision.

## Preview and consent

```json
{"operation":"preview","proposal":{"purpose":"preference","style":"concise"}}
```

For a correction use `purpose` equal to `correction` and replace `style`
with `advice_digest` (64 lowercase hexadecimal SHA-256 characters),
`expires_at` and `recommended_at` (Unix seconds). The check reproduces the
boundary violation when the recommendation time is at or after expiry
and no later than the current clock. An independent reviewer must compare
the digest and both timestamps with the original authorized evidence.

Show the user the complete preview, including scope, user, purpose, proposal,
revision and retention. Preview performs no writes. Consent replaces the
one current entry for that purpose. Repeating preview and consent amends it.
Both purposes expire 30 days after confirmation. Withdraw earlier at any time.
Expiry stops reuse. Stored bytes can remain until replacement or physical
purge. Withdrawal and rejection retain revision and digest for replay safety.

To confirm, the user signs the returned JSON statement using the
[review serialization](../governed-memory.md#review-captured-experience).
Within five minutes submit a private request with `operation` equal to
`apply`, the unchanged object in `statement` and raw signature bytes in
`signature`. Replaying an identical current action returns its receipt.
Older revisions cannot amend or reactivate the entry.

## Review and later use

- Request `{"operation":"inspect","purpose":"correction"}` or select
  `preference`. To withdraw, the user signs the returned `withdraw`
  statement and the operator submits it via `apply`.
- Corrections start pending. Only the independent reviewer may sign
  `approve` or `reject` after examining the proposal. Submit that statement
  via `apply`. A dispute stays pending or is rejected.
- For each later task request
  `{"operation":"use","purpose":"preference","task":"issue-584"}`.
  Apply only fresh advice that agrees with current rules. Never cache an
  earlier reply. Correction advice only reminds the user to check expiry.
- [Status](development-verification.md#learning-status-and-bounded-recovery)
  reports unexpired confirmation and pending-review counts for the same
  owner and scope. It contains no feedback payload.

## Focused checks

```sh
cargo test --locked -p gateway-daemon --lib preference_lifetime
CG_FEEDBACK_BIN="${CARGO_TARGET_DIR:-$PWD/target}/debug/cg-feedback" python3 -B tests/scripts/test_feedback.py
```

The system test needs Docker, OpenSSL and an isolated Linux test directory.
It signs synthetic proposals and inspects a disposable PostgreSQL store.
No real user feedback or keys are required.
