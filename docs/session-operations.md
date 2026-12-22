# Session operations on Linux and WSL 2 (#278)

The local CLI and private stdio MCP server use the shared Rust session coordinator
and the PostgreSQL journal. A trusted admission binds the repository, workspace,
project, client owner and principal. Process, Policy and the current consent
record govern each operation. See the [v2 session contract](shared-session-contract.md)
and [operator authority and recovery](shared-session-implementation.md#operator-authority-and-recovery).

## Install and configure

On native Linux or in a WSL 2 Linux distribution, use the existing installer.
Choose an absolute prefix. Use the same build for both session entrypoints.

```bash
./install/linux-cli.sh --with-sessions --root /absolute/install-prefix
/absolute/install-prefix/bin/cg-local --help
./operations/postgres/start.sh
./operations/postgres/compose.sh exec postgres pg_isready -U cognitive_gateway -d cognitive_gateway
```

The installer requires Linux and Cargo. Starting the database requires Docker
with Compose. The qualification commands also require Python 3 and
`jsonschema`. Keep the admission and database connection file on a Linux
filesystem under a directory writable only by the operator. Supply the connection
file via the admission's absolute `store_file` path. Keep Git definitions and
the database credential separate. Keep the admitted owner and scope stable
across process restarts. Configure only registered capabilities and pin the
current plan, policy, projection and task as described in
[Enable a registered task](shared-session-implementation.md#enable-a-registered-task).

The repository container carries the same `cg-local` and `cg-mcp` executables.
Use a Linux Docker Engine from WSL 2 for the documented host-network path.
Bind the repository and admission files at the same absolute paths used by
the launcher. Bind the credential file read-only and use the operator UID/GID.
The database stays on its loopback port. In a separate Linux container network
use its PostgreSQL service address in the private connection file.

```bash
docker build -t cg-session:local .
docker run --rm --entrypoint /usr/local/bin/cg-local cg-session:local --help
```

Use `docker run --rm -i` and `--entrypoint /usr/local/bin/cg-mcp` for MCP
so stdin and stdout remain the private protocol transport. Forward the same
admission arguments, path mounts and database network. The Docker default
entrypoint continues to run `cg`.

## Session capacity and retention

Each project scope shares one PostgreSQL live journal across owners and hosts.
The validated read cache follows the committed row digest. Reopening a host
does not reset limits, grant state, command IDs, fences or audit ordinals.

| Resource | Limit |
| --- | --- |
| Live sessions | 64, including at most 8 dispatching |
| Live command outcomes, records and grants | 4,096 each, shared across sessions |
| Policy audits | 4,096 per journal, 64 KiB each, 4 MiB total raw data |
| Immutable record | 1 MiB raw, at most two new records per append |
| Serialized journal | 32 MiB per live row or archive batch, including JSON expansion |
| Per session | One current checkpoint, up to 4,096 authority events and 4,096 resource reservations, subject to the session budget and all shared limits |
| Total live and archived sessions | 65,536 per scope by default |

At full admission, or on writes near a collection limit or at 24 MiB,
the adapter can move one batch of up to 64 settled sessions out of the
live row. Command pressure starts at 4,032 entries to reserve cancellation
space for unfinished sessions. The trusted host can also call
`PostgresSessionStore::archive_terminal()` to compact early and get the count
moved. This operation is outside the MCP surface.

Only completed, failed or cancelled checkpoints with no pending interaction,
no lease and dispatch knowledge of none, verified or stopped qualify.
Idle time, expired consent and expired leases never authorize removal.
Runnable, pending, cancelling, dispatching and uncertain work stays live.
Inspect and resolve outstanding interactions, explicitly cancel at the current
revision where appropriate, or follow [dispatch recovery](issue-276-acceptance.md).

The scope lock covers the split, both validations, index inserts and triggering
write in one synchronous transaction. Archive rows retain the original
checkpoints, outcomes, associated records, consent and audit bytes. Lookup
rows preserve session identity and owner-scoped replay and record uniqueness.
Inspection, evidence reads and terminal withdrawal use the same ports after
archival. Withdrawal changes only grant status and authentication data.
There is no automatic deletion or time-based expiry of evidence or replay keys.
Back up and restore the whole scope including consent keys, archive and index
rows together. Upgrade all readers and writers before enabling compaction.
Older readers reject the optional retention metadata after the first split.

### Monitor capacity and recover admission

Run this read-only query as an authorized database operator with the psql
variable `scope` set to the admitted scope. It reports counts and live payload
size without returning session content.

```sql
WITH live AS (
  SELECT payload::jsonb AS j, octet_length(payload) AS live_bytes
  FROM cg_cognitive_journals WHERE scope = :'scope' AND kind = 'task-sessions-v2'
)
SELECT live_bytes, jsonb_array_length(j->'sessions') AS live_sessions,
       (SELECT max(octet_length((s->'checkpoint')::text))
        FROM jsonb_array_elements(j->'sessions') s) AS largest_checkpoint_json_bytes,
       (SELECT max(n) FROM (
          SELECT count(*) n FROM jsonb_array_elements(j->'commands') c
          GROUP BY c#>>'{outcome,session}'
        ) grouped) AS most_commands_per_session,
       jsonb_array_length(j->'commands') AS commands,
       jsonb_array_length(j->'records') AS records,
       jsonb_array_length(j->'grants') AS grants,
       coalesce(jsonb_array_length(j->'observation_policy_audits'), 0) AS audits,
       coalesce((j#>>'{retention,batches}')::bigint, 0) AS batches,
       coalesce((j#>>'{retention,archived_sessions}')::bigint, 0) AS archived_sessions
FROM live;
```

On `CG_LIMIT_EXCEEDED`, inspect the original command and check these counts,
the dispatch pool and the individual budget. A refused start consumes no ID.
Retry it after eligible work settles. If live plus archived sessions reach
the durable ceiling, compaction cannot release that quota. Provision storage
and raise the limit for all coordinators together. For example, a database
administrator can run `ALTER ROLE cg_runtime SET cg.max_retained_sessions = '131072'`
and reconnect all pools. Zero pauses starts. Lowering the limit leaves existing
work and history intact. Monitor PostgreSQL disk space separately, since
session sizes vary and indexes, WAL and backups also consume storage.
On storage failure restore service or the consistent backup. Never edit
journal rows to recover space. After an ambiguous commit inspect by command
ID before retrying.

## Operate a session

Supply the v2 request file and exact launch binding to
`cg-local --operation OP --request FILE`. Launch with an empty environment
using `env -i` and an absolute binary path. The MCP client submits the same
request to the corresponding v2 tool. Keep the returned task ID and latest
revision with each command. A new task has its own `start` command ID. A
retry after an ambiguous response first inspects the original command ID.

| Operator action | Shared operation |
| --- | --- |
| Start | `session.start` takes the admitted structured Intent. |
| Status | `session.inspect` accepts a session ID or committed command ID and reports state, revision, pending interaction and budget. |
| Explain | Inspect the state and pending interaction through `session.inspect`. An authorized operator can inspect the metadata trace described below. |
| Continue | `session.continue` takes the exact current revision. Answer registered questions with `session.clarify` and apply an issued grant with `session.approve` when required. |
| Cancel | `session.cancel` is an explicit revision-bound operation. An uncertain external effect remains visible in the outcome. |
| Result | Read the scoped session result to see the outcome and any confirmed partial work. Resolve `final_evidence` through the owner-scoped MCP evidence resource. |

The MCP `resources/templates/list` method publishes the result URI template.
Use the admitted workspace, project and binding IDs and the task session ID
returned by `session.start`.

```text
cg://workspaces/{workspace_id}/projects/{project_id}/bindings/{binding_id}/sessions/{session_id}/result/1.0
```

Pass the URI to MCP `resources/read` or to `cg-local --operation session.result
--request FILE` with a JSON document containing only `uri`. MCP returns the
`cg.session-result` 1.0 document as resource content. The CLI wraps the same
document under `result`. Both read the current journal revision. The outcome
is `in_progress`, `blocked`, `verified`, `failed` or `cancelled`. For `blocked`,
`state` identifies a pending clarification, pending consent or unknown effect.
The document marks `partial` when the goal remains unverified and at least one
connector step has an independently validated readback. A provider acknowledgement
increments `acknowledged_effects`. An independently validated readback increments
`verified_effect_steps`. `final_evidence` identifies a verified complete goal.
Reading this resource applies current owner-scoped disclosure checks and leaves
the journal and providers untouched.

The supported structured walkthrough starts a context-artifact task, continues
it through the CLI, reconnects MCP, checks CLI and MCP status parity, and
loads verified evidence with the exact revision and digest. Run it against
a fresh scope and disposable database using the qualified binaries.

```bash
CG_QUALIFICATION_BIN_DIR=/absolute/install-prefix/bin \
  python3 tests/scripts/cognitive-test-host.py python3 -m unittest discover \
  -s tests/codex-local -p test_sessions.py -v

CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/cognitive-test-host.py \
  python3 tests/scripts/qualify-session-container.py --image cg-session:local \
  --output target/session-container-evidence
```

## Health, readiness and trace

`cg-local --check` validates the launcher binding and reports whether the
session boundary is advertised. The MCP resource `cg://runtime/health`
reports transport state, limits and request counters. A missing database
can coexist with a healthy transport. For qualified readiness of the
registered structured task, require the scoped walkthrough and its
`SATISFIED` evidence receipt. Requalify after changing the installation,
admission, definitions or PostgreSQL profile.

MCP transport logs contain the same generated correlation ID as the reply
metadata. For task-level investigation, use
`cg-local --operation session.authority --request FILE` with the admitted
operator binding and this request.

```json
{"session_id":"<task-session-id>","issuer":"<admitted-operator>","decision":"inspect-trace"}
```

`cg.session-trace` version `1.0` is a read-only checkpoint projection. It
joins the registered Intent ID (`task`), task session, run, revision, state,
dispatch and final evidence to the ordered step IDs. The model entry records
invocation, revision and proposal digest. The tool entry records dispatch,
claim revision, request digests and the independent readback digest. A missing
entry is null. The projection
uses an allowlist of identifiers and digests. Raw prompts, model output,
connector arguments, credentials and evidence bodies stay outside the trace.
The current issuer and storage selection are checked again before returning
it. A revoked issuer receives `CG_POLICY_DENIED`; an unavailable store
connection returns `CG_STORAGE_UNAVAILABLE`.

## Shutdown, recovery and upgrades

Close the client input and wait for the stdio process to exit before stopping
PostgreSQL. EOF detaches observation. Use explicit Cancel when the session
itself must stop. On restart reconnect with the same admitted owner.
Inspect the original command and dispatch before making a new attempt.
For expired dispatch leases follow the [recovery runbook](issue-276-acceptance.md).

Follow the [PostgreSQL backup instructions](postgres-compose.md#backup) using a
protected directory and owner-only dump permissions. Restore into an empty
database, with a separate copy of the admitted connection file.

```bash
./operations/postgres/compose.sh exec -T postgres createdb -U cognitive_gateway cognitive_gateway_restore
./operations/postgres/compose.sh exec -T postgres pg_restore -U cognitive_gateway \
  --exit-on-error -d cognitive_gateway_restore < /protected/cognitive-gateway.dump
```

Verify the restored session's state, revision, consumed budget and evidence
digest before cutover. Check that a stale revision, a foreign scope, an
unsupported wire version and revoked operator authority are still denied.
For a version-to-version rehearsal, set `CG_SESSION_PREVIOUS_BIN_DIR` when
running the native qualification. It writes the checkpoint with the previous
`cg-local` before verifying it with the replacement binaries.
Preserve the previous binaries, admission and backup for rollback. Switch
the binary pair together and use the previous admission and database only
after stopping the replacement processes. PostgreSQL major upgrades follow
the database upgrade procedure in [PostgreSQL with Docker Compose](postgres-compose.md).
