# ADR-024 — Authenticate persisted consent before use

Proposed for #309 under ADR-021. Human review pending.

Keep the v2 request and receipt contracts. Store signed decision format 1
in the existing scoped journal. Authenticate the version, receipt, full
action binding, issuer and decision using HMAC-SHA-256 with a random key
per database scope held separately from the journal. This symmetric tag
authenticates the trusted store, without providing issuer non-repudiation.
Only the operator path authenticates a principal and admits issuance.

Checkpoints retain evidence only. Require a matching ledger entry even
for non-connector approvals. Retain expired and withdrawn history for
audit. Recheck live status, owner, exact pending or accepted action, time,
issuer policy and revision before use. Withdrawal replaces the signed
decision under the journal lock. Never silently sign unsigned history.

The trusted PostgreSQL role and monotonic journal are trust anchors.
Journal-only edits cannot generate tags. Database administration, key
disclosure and rollback of an entire valid snapshot remain trusted
operations. See the operator guidance before upgrade or restore.
