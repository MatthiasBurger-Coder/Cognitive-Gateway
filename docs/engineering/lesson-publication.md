# Share a reviewed test recommendation

The [#582 broker](../../scripts/lesson_publication.py) is an opt-in Linux
operator tool. It supports one abstraction about a missing regression check.
The destination can consider its local test job after reviewing applicability
and permissions. No source job name, prompt, code, path or run is forwarded.
No lookup scans another project's records.

## Private preparation

Run the trusted broker as the authorized operator in an isolated account.
Keep routes, ledger, source admission and signature requests outside both
projects, inaccessible to clients. Use native Linux directories mode 0700,
files mode 0600, Python 3.11 or newer and OpenSSL 3. Only the result of
`lookup` may cross the broker boundary. Never expose the route, reservation,
signing material or operator account to the recipient.

Use one private route file per publication version. The
[disposable fixture](../../tests/scripts/test_lesson_publication.py) shows
the exact structure. Set these fields.

- Set `enabled` to true only after both projects opt in. Set `purpose`
  to `pre_edit_test_selection`, choose a positive integer `version` and
  copy the broker's fixed `ABSTRACTION` object into `abstraction`.
- Pin an absolute private `ledger` directory outside the cache and restore
  set. Retain the ledger and all withdrawals across restarts. Pin `cg_local`
  to the trusted absolute publisher binary and `binary_digest` to its
  SHA-256. Copy `reference` from the eligible publisher's
  [lesson_reference](lesson-reuse.md#withdraw-dependent-advice).
- In `publish` and `consume`, provide the respective private `admission`
  path, matching `policy`, grant expiry `expires` in Unix seconds and
  independently verified owner Ed25519 public `key` as lowercase hex.
  Set `workspace` to the corresponding enabled and trusted project row
  including root and Git marker identities from
  [managed activation](../client-activation.md). Require different owners,
  keys, roots and canonical scopes. Set `consume.allowed` to exactly
  `["missing_regression_check"]` only if local policy permits that class.

## Approval, use and withdrawal

1. Run `python3 -IB "$BROKER" reserve "$ROUTE"`. The operator obtains
   two distinct statements and an opaque ID. Reservation alone releases
   no advice. Send each owner only their own statement through an
   independently authorized private channel. The publisher checks private
   lineage and audience. The consumer sees the public abstraction and its
   own scope.
2. Each owner signs their statement using Ed25519 over compact, recursively
   key-sorted UTF-8 JSON with no trailing newline. Add the respective
   lowercase hexadecimal `signature` to each endpoint. Keep owner private
   keys separate from the broker.
3. In the exact admitted destination root run
   `python3 -IB "$BROKER" lookup "$ROUTE" "$ID"` before **every** use.
   Cache only the opaque ID and version. Discard any dependent recommendation
   when a lookup is empty or unavailable. Never fall back to a foreign
   search or a stored positive result. The broker reopens the publisher's
   current review and transitive dependencies before disclosure.
4. Either owner can sign the broker's `withdrawal(ID, side)` object, where
   `side` is `publish` or `consume`. Put `side` and the hexadecimal
   `signature` in a private authorization file. Run
   `python3 -IB "$BROKER" revoke "$ROUTE" "$ID" "$AUTHORIZATION"`.
   Recovery requires a new reservation and two fresh approvals. An old cache
   or grant cannot reverse withdrawal. Pause all use if the external ledger
   is unavailable or its integrity is uncertain.

## Isolated verification

```sh
python3 -B tests/scripts/test_lesson_publication.py
cargo build --locked -p gateway-daemon --bin cg-local
CG_TEST_PUBLICATION=1 python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_development_lesson_dependencies_survive_restart
```

The first suite substitutes the publisher reply. The second uses signed
test reviews, PostgreSQL, the actual operator binary and simulated GitHub
responses. Neither authorizes real publication.
