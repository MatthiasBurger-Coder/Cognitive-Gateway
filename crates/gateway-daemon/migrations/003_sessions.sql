CREATE TABLE IF NOT EXISTS cg_cognitive_journals (
    scope TEXT NOT NULL, kind TEXT NOT NULL,
    revision BIGINT NOT NULL CHECK (revision >= 0),
    payload TEXT NOT NULL CHECK (octet_length(payload) <= 33554432),
    digest TEXT NOT NULL, PRIMARY KEY(scope, kind)
);

CREATE TABLE IF NOT EXISTS cg_consent_keys (
    scope TEXT PRIMARY KEY, secret BYTEA NOT NULL CHECK (octet_length(secret) = 32)
);
