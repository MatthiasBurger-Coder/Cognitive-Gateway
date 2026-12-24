# PostgreSQL with Docker Compose

The repository root [`compose.yaml`](../compose.yaml) runs PostgreSQL 18 from
the official image by default. It mounts the named `postgres_data` volume at
`/var/lib/postgresql`, the data mount used by the PostgreSQL 18 image. The
database and migration owner are both `cognitive_gateway`. Runtime uses `cg_runtime`. The host port defaults to
`127.0.0.1:55432`; other Compose services can use `postgres:5432`.

## Connection policy

The patterns CLI pins the local Compose address and explicitly disables TLS.
For a session credential file targeting this service include
`host=127.0.0.1 sslmode=disable port=55432` with the database, user and
password. Existing local files without this option now require a TLS server.
See [TLS, private CAs and pool sizing](hard-06-database.md) for network hosts.

## Start

The CLI installer only installs binaries. Start the database separately:

```bash
./operations/postgres/start.sh
```

On first start, the script creates
`~/.config/cognitive-gateway/postgres.env` containing a random password and
requires owner-only file permissions. An existing credential file is
preserved. To configure the service manually, copy `.env.example` to that
location, replace its example password, then run the start script. Set
`CG_POSTGRES_ENV_FILE` to use another secure path. The credential file stays
outside the checkout because repositories on Windows-mounted drives may not
support Unix file permissions.

The image can be fetched through `tiny-swarm-nexus-cache` by setting the full
mirror image reference in the credential file:

```text
CG_POSTGRES_IMAGE=<your-nexus-registry>/<path>/postgres:18
```

The mirror must contain the official PostgreSQL 18 image for the configured
platform. `CG_POSTGRES_PORT` changes the host port if `55432` is occupied.
`CG_COMPOSE_PROJECT_NAME` changes the Compose project and therefore the volume
namespace. Keep the project name stable to reuse the same data volume.

## Migration and runtime credentials

For an existing installation, first resolve the effective admission's
`sessions.store_file` and compare the host, port, database and login with
the running Compose service and its mounted volume. Keep passwords private.
Check the installed client against the target revision on a restored copy.
Stop if the target or client is uncertain. Both
[`start.sh`](../operations/postgres/start.sh) and the
[patterns CLI](../crates/gateway-daemon/src/declarative_cli/patterns_cli.rs)
select `cognitive_gateway`. A session store can select another database on
the same volume. For that case follow the [upgrade and recovery procedure](hard-07-migrations.md)
and pipe [the migration job](../operations/postgres/migration.sh) to the
owner's `psql -X -v ON_ERROR_STOP=1` with an explicit database. The login is
cluster-wide but table grants and schema versions belong to each database.

For the default database, use `start.sh` before first use and after upgrades. Direct Compose startup
only starts the database. The script runs the [migration job](hard-07-migrations.md)
and verifies the runtime login. Reserve `postgres.env` for administration.
Use the separate mode-600 `postgres-runtime.env` for patterns and its password
with `user=cg_runtime` in session files. For custom paths, the script replaces
the final `.env` with `-runtime.env`. Set `CG_POSTGRES_ENV_FILE` for the
patterns command to that runtime path only. Keep both port settings in sync.
Restore a lost runtime file from secure storage or reset the role password
with psql `\password cg_runtime` and update its file with the same 64 lowercase
hex characters. Restart all consumers after rotation.

## Inspect and stop

Run these commands from the repository root:

```bash
./operations/postgres/compose.sh ps
./operations/postgres/compose.sh exec postgres pg_isready -U cognitive_gateway -d cognitive_gateway
./operations/postgres/compose.sh down
docker volume ls
```

`./operations/postgres/compose.sh down` leaves the named volume intact. Adding `-v`
removes the volume and its data; use it only when intentionally deleting the
database. Changing the image to another PostgreSQL major version requires a
database upgrade, not just a tag change.

## Direct Compose and IDE launches

Compose interpolates `POSTGRES_PASSWORD` even for `start`. A direct invocation
must pass the same credential file used by the scripts:

```bash
docker compose --env-file ~/.config/cognitive-gateway/postgres.env -f compose.yaml -p cognitive-gateway up -d --wait postgres
```

Configure the IDE's Compose environment file to this path. For a WSL Docker
launcher, use the WSL path. Alternatively, in a WSL checkout, link the existing
credential file as the Git-ignored project `.env` so the default Compose lookup
finds it without copying the password:

```bash
ln -s ~/.config/cognitive-gateway/postgres.env .env
```

If Docker reports that an existing Compose network does not exist, recreate
the project network with `./operations/postgres/compose.sh down`, then run
`./operations/postgres/start.sh`. The named data volume is retained by `down`.

## Backup

Before upgrades or volume changes, make a logical backup to a protected
location outside the Compose volume:

```bash
./operations/postgres/compose.sh exec -T postgres pg_dump -U cognitive_gateway -d cognitive_gateway -Fc > cognitive-gateway.dump
```

The dump may contain sensitive data. `PostgresMemoryStore` persists governed
memory entries and curation decisions; `PostgresExperienceStore` persists
verified-execution references. Both stores are needed for restart-safe pattern
inspection. The memory adapter accepts reference-only payloads, so inline
payload bytes are never stored in this database. A forget decision removes the
reference from the current entry; erasing the referenced content remains the
responsibility of its owning store. Run the integration test with
`./tests/scripts/test-postgres.sh`. `cg patterns --scope <project-scope> --json`
inspects stored experience directly. The CLI does not write verified executions;
callers use the Rust adapter after verifying a runtime outcome.

## Development migration record · 2026-12-24

For [#476](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/476)
both Codex admissions selected the same dedicated session database on
PostgreSQL 18.6. A comparison of the journal through the loopback endpoint
and inside the Compose container confirmed the target on the project's
`postgres_data` volume. The original login was the owner. The installed MCP
binary lacked the v3 checks. The replacement came from a locked offline
build of [7ead95b](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/7ead95bab4fbcb006bd7998af5713f37eafc78d9).
The local launcher dropped the unsupported `--persistent-stdio` flag.
The new server has a five-minute idle timeout. Existing clients need to
reconnect to load the new binary.

| Public schema | Before | After migration and scoped read | After repeat and restart |
| --- | --- | --- | --- |
| Schema version | absent | 3 | 3 |
| Journals / sessions | 1 / 3 | 1 / 3 | 1 / 3 |
| Consent keys | absent | 1 | 1 |
| Memory entries / decisions | absent | 0 / 0 | 0 / 0 |
| Verified executions | absent | 0 | 0 |

With no other clients connected, the operator workflow used a protected
custom-format dump and a single-transaction restore into a disposable
cluster using the same image. The restored journal matched byte for byte.
The explicit migration and a repeated run both supported scoped reads
there. The isolated cluster was removed. The prior client, launcher,
credentials and dump were retained outside Git for recovery.

On the development store the restricted `cg_runtime` login read all six
tables. It had no database CREATE or TEMP, schema CREATE, version writes,
key updates or deletes, or journal deletes. The first scoped read initialized
one 32-byte key. All six tables matched across a second migration and
PostgreSQL restart. Fresh MCP processes launched through the Windows project configuration used
[`session.inspect`](../tests/codex-local/test_sessions.py) to read all three
existing sessions at revision 4. The journal remained at revision 12 with
its original contents.

The separate unversioned default database held 85 executions, 85 memory
entries and 170 decisions of unverified origin. It was left unchanged.
Keep qualification in disposable clusters. These checks establish session
persistence only. They do not establish learning, default database readiness
or full qualification.
