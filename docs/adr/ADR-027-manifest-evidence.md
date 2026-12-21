# ADR-027 — Connector manifest evidence (#314)

Decision for implementation, pending architecture and security review.

The HARD-16 finding points to ConnectorManifest. Its v1 digest is embedded in
mapping identities and configured pins. Preserve those bytes. Under ADR-022
the host owns trust, the application owns deterministic validation. Keep
the schema-specific canonical profile. General JCS would admit a broader
number and Unicode model than this contract permits.

Use a separate, versioned evidence ID and detached HMAC-SHA-256 proof for
origin checks inside a shared trust domain. Bind the expected domain, key
identifier and canonical content. The host supplies keys independently of
the evidence, including any previous keys still authorized during rotation.
Unsigned inputs never satisfy this check. Existing local manifest authoring
and compatibility checks make no origin claim.

A writer can replace both a document and its SHA-256. A valid MAC requires
a trusted key holder, including any verifier. It provides neither public
attribution nor freshness. Pin the expected connector and revision separately.
Compromise requires revocation and independent revalidation. See the
[wire and rotation contract](../connector-manifest-v1.md#authenticated-evidence).
