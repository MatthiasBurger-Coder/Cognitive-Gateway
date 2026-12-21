# HARD-06 · PostgreSQL transport and lifecycle (#312)

## Architecture decision

Keep synchronous postgres transactions. Use tokio-postgres-rustls with AWS-LC,
WebPKI roots by default and an optional deployment-only PEM trust bundle.
Require TLS with certificate and endpoint identity verification even for
driver prefer mode. Reject plaintext except explicit sslmode=disable on
literal loopback or Unix sockets. Reject address overrides for plaintext.
Use r2d2 with lazy bounded acquisition, discard broken clients and never
replay an operation after a disconnect. Share the selected journal pool
with session memory and experience so one host has one connection budget.

## Operator configuration and migration

Keep credentials in the protected session store file. Use a connection
string such as `host=db.internal port=5432 dbname=cognitive_gateway user=cognitive_gateway sslmode=require`
with the appropriate password. The driver accepts `require` and the gateway
enforces verify-full semantics. Omitting sslmode has the same result.
Use a host matching the certificate SAN. IP literals need IP SANs.

For local development only, add `sslmode=disable` with `host=127.0.0.1`,
`host=::1` or an absolute Unix socket directory. The name `localhost` is
excluded to avoid DNS-based redirection. The patterns CLI always selects
the explicit local Compose profile. Existing plaintext session files must
opt in or provision TLS. Memory store constructors now return DatabaseError.
Experience database errors no longer carry raw driver diagnostics.

Set these variables on the trusted daemon process before startup.

| Variable | Default | Meaning |
| --- | --- | --- |
| CG_POSTGRES_CA_FILE | bundled WebPKI roots | PEM CA file replacing the public roots. Empty, unreadable or invalid bundles fail closed. Restart after rotation. |
| CG_POSTGRES_POOL_MAX | 4 | 1–64 physical clients per pool. Budget for each independent store instance and process. |
| CG_POSTGRES_POOL_TIMEOUT_MS | 3000 | 1–60000 ms waiting for an available client. |

The pool starts empty and validates clients at checkout. Each connection
uses a 3 s TCP connect timeout and 5 s statement and lock timeouts.
Pool wait time excludes synchronous health checks and query execution.
A silent network peer can delay I/O beyond the pool wait budget.
An exhausted pool returns CheckoutTimeout. r2d2 reports categorized
Connect or Session errors through its logging facade. Application ports
retain storage errors and uncertain commit outcomes. Check server
availability, certificate SANs and CA configuration before increasing limits.

## Threat model

Network attackers may refuse TLS, redirect DNS or present a certificate for
another host. No negotiation failure permits a plaintext retry. A local
plaintext endpoint assumes trusted host networking and socket permissions.
Protect the credential file, CA bundle and process environment from edits.
A compromised trusted CA or local administrator remains outside this boundary.
Pooling caches connections only. Scope checks, row locks and commit outcomes
remain independent of which backend services a transaction.

## HARD-16 evidence matrix

[HARD-06 #312](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/312)
contributes to [RC1 gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).

| Risk | Regression |
| --- | --- |
| Downgrade, mixed hosts, hostaddr override | plaintext_is_explicit_and_local_only, network_defaults_to_verified_tls, no_fallback_to_plaintext |
| Invalid bounds or malformed DSN | bounds_reject_invalid_settings, plaintext_is_explicit_and_local_only |
| Untrusted CA or wrong server name | verified_pool_lifecycle checks both rejections and a verified pg_stat_ssl session |
| Saturation or stale sockets | verified_pool_lifecycle holds two parallel leases, times out the third, restarts PostgreSQL and checks the replacement timeout |
| Stale journal or scope leak | shared_connection_clones_read_fresh_committed_rows_and_preserve_scope |
| Local Compose compatibility | postgres_round_trip_revalidates_and_preserves_negative_evidence |

Run on Linux with Docker and OpenSSL.

```sh
export CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18
cargo build --locked -p gateway-daemon --bins
python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --lib
python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --test postgres_experience -- --ignored
python3 tests/scripts/test-database-tls.py
```

Local verification on Linux with PostgreSQL 18 and Rust 1.98 passed
211 library tests, the separately selected TLS lifecycle test (2.79 s),
the Compose round trip, 21 architecture and gate tests, formatting and
Clippy with warnings denied. Use a native Linux checkout for session
fixtures. WSL mounts reporting mode 0777 cause trusted input rejection.

The foundation CI shard runs the disposable TLS test. PR and CI links,
merge and product, architecture and QA/security approvals remain release gates.
