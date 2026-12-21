# HARD-07 · Migration ownership (#313)

## Decision

Use an external install or upgrade job before Swarm rolls out replicas.
Compose start owns the same step after database health. A startup runner
would expose migration credentials to every worker. Only the job owns
schema changes. Runtime checks compatibility on each pool checkout.

## Installation and upgrades

Reserve a dedicated database and its public schema for the gateway.
Drain workers and stop writers. Take and verify a protected backup
before each upgrade. For local [Compose](postgres-compose.md), run
`operations/postgres/start.sh`. This provisions a separate login and
revokes the default TEMPORARY privilege from PUBLIC in this database.
Do not use the Compose bootstrap on a shared database.

For Swarm, provision a dedicated `cg_runtime` LOGIN with its own secret,
no memberships, object ownership, administrative attributes or CREATE
privileges. Revoke TEMPORARY from PUBLIC on the dedicated database
and CREATE from PUBLIC on schema public before running the job.
Grant CONNECT if the cluster restricts it. Use a separate database
owner with permission to create schemas and manage the existing tables.
Keep the owner's credentials in the job alone. Configure libpq through
a protected service file and passfile with verified TLS for network access.

```bash
set -euo pipefail
bash operations/postgres/migration.sh | PGSERVICE=cg_migrate psql -X -v ON_ERROR_STOP=1
PGSERVICE=cg_runtime psql -X -v ON_ERROR_STOP=1 -c 'SELECT version FROM public.cg_schema_version'
```

Require successful exit and version 3 before releasing replicas. Change
existing session DSNs to `user=cg_runtime` and the new password. Custom
search paths and the old owner login are unsupported. Each run takes
a transaction advisory lock (313, 7) with a 5 s lock timeout and a 30 s
per-statement timeout. Pending migrations install verified executions
(1), governed memory (2), and journals and consent keys (3). Existing
unversioned installations may have only some tables. The job compares
column layout, required constraints and unique index definitions against
a scratch schema inside a savepoint before publishing the version.
Keep the schema name `cg_expected` available. All changes commit together.

## Failure and recovery

Stop deployment on any error. A disconnected client before commit rolls
back pending changes. After an uncertain commit, inspect the version and
rerun the same job. Resolve contention or privilege errors before retry.
For incompatible layouts, inspect the failed table and qualify a forward
fix against a restored copy. Never edit the version row to bypass admission.

Back up the whole database with `pg_dump -Fc`, protect the dump like a
credential and retain the prior binary and role configuration. Restore
into an empty isolated database with matching roles using
`pg_restore --exit-on-error --single-transaction -d cg_restore gateway.dump`.
Reapply database-level privileges, including TEMPORARY restrictions.
Verify journals and consent keys together, check scope and memory reads,
then switch endpoints with writers stopped. For rollback use the matching
previous release and its credentials. Reconcile any post-backup writes
and external effects before resuming. Isolate scopes that may have lost
withdrawals or consumed commands and require fresh approval in a new scope.

## Threat model and HARD-16 evidence

A compromised runtime can mutate granted data, including journal rows.
The deployment owner, PostgreSQL administrator and secret distribution
remain trusted. A version check cannot detect arbitrary administrator
changes after deployment. Re-run validation after restores or manual
maintenance. Protect job logs and avoid SQL statement logging of credential
bootstrap. Test-only administration is confined to disposable clusters.

[HARD-07 #313](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/313)
contributes to [HARD-16 #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).

| Risk | Regression |
| --- | --- |
| Partial upgrade, lock timeout, conflicting runners, invalid grants, DDL, repeat installation | tests/scripts/test-database-migrations.py |
| Old, future, empty or missing marker on reused pool, owner login | runtime_rechecks_schema_and_rejects_migration_login |
| Data compatibility and restarts | postgres_experience, worker_fabric, offline_learning and daemon library tests |

Run from a native Linux checkout with Docker. The Rust Quality foundation
job also runs the migration and schema checks.

```bash
export CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18
cargo build --locked -p gateway-daemon --bins
python3 tests/scripts/test-database-migrations.py
python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --lib
python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --lib database::tests::runtime_rechecks_schema_and_rejects_migration_login -- --ignored --exact
python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --test worker_fabric --test offline_learning --test postgres_experience -- --ignored
```

### Local verification · 2026-12-21

On Linux with Rust 1.99.1 and PostgreSQL 18, the daemon library passed
211 active tests. Both isolated tests passed separately (schema rejection
and verified TLS with server restart). Three simultaneous migration clients
preserved the legacy journal. A held advisory lock triggered the bounded
failure, and incompatible legacy DDL left no version table. A version 1
upgrade retained the execution row. Two Compose starts against one
disposable volume authenticated the restricted login at version 3.
PostgreSQL experience, offline learning and worker restart tests passed,
as did all 12 shell entrypoint tests, daemon formatting and all-target
Clippy with warnings denied. Hosted CI and human release approvals remain
separate gates.
