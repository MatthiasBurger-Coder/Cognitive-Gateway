# Windows Compose runbook for #565

This deployment is under qualification. See [ADR-029](adr/ADR-029-compose-desktop.md)
and the [evidence matrix](#qualification). Use a trusted full clone with
a real .git directory and Linux containers. Keep credentials outside the clone,
including Git history, reflogs and mounted subdirectories. Keep standard LF
checkout settings. Review the [adapter](../operations/desktop/entry.py),
[PowerShell transport](../operations/desktop/desktop.ps1) and Compose files
before granting project trust.

## Prepare and start

Use Windows PowerShell 5.1 or later, Codex and Docker Desktop with Compose,
BuildKit, Linux containers and access to this drive. The test engine ran
Docker 29.10.2 and Compose 5.8.1 on Linux amd64. Use Compose supporting
`!reset`, `!override`, `--wait` and tmpfs options. No user-distribution tools are required
by the Windows launchers. Allow room for the Rust build and image layers.
Verification has 6 GiB and two CPUs, warm clients 1 GiB and two CPUs each.
Allocate additional memory for optional inference. Check actual limits with
`docker stats --no-stream`.

From the root in PowerShell, check that your Codex wire identity is
`codex-mcp-client / 0.180.0` or set `$env:CG_CODEX_VERSION` to your independently
verified wire version before starting. Never substitute an unverified version.
The [image](../operations/desktop/Dockerfile) pins Rust 1.98.0, Node 24.14.0,
Pi 1.10.0, Debian trixie and base digests. Cargo uses Cargo.lock. OS packages,
npm transitive packages and Python dependencies can change across builds.
Retain built image IDs for rollback.

```powershell
$cg = "$PWD\operations\desktop\desktop.ps1"
$private = & $cg prepare
& $cg compose config --quiet
& $cg start
& $cg compose ps
& $cg pi mcp list
& $cg verify plan python:architecture test_dependencies
& $cg verify run python:architecture test_dependencies
& $cg verify plan-file tests/architecture/test_dependencies.py
& $cg verify run-file tests/architecture/test_dependencies.py
& $cg verify run gateway-domain evaluation
& "$PWD\tests\desktop\smoke.ps1"
```

Check each exit status before continuing. Preparation writes private random
credentials and candidate settings in the user's LocalAppData under
CognitiveGateway and a hash of the clone path. Restrict its ACL to the operator
and trusted system accounts. Keep the existing credential files across runs.
Start builds the tools, starts isolated PostgreSQL, validates SCRAM, applies
the existing migration and checks schema and admission. Expect version 3,
healthy services and a connected Pi profile. Each invocation of Pi has a
fresh home. For interactive use run `& $cg pi` and use Pi's interactive login
for that invocation. Provider credentials belong to Pi alone. Read the exit
status immediately with `$LASTEXITCODE`. A tool success cannot establish
the final Pi exit status.

Verification accepts the same arguments as [codex_verify.py](../scripts/codex_verify.py).
A plan prints before a run. Only a unique executed association can select
run-file. Use an explicit authorized suite for ambiguous or declared links.
Run only trusted suites. They share the runtime account, have no admin
credential or external network, and can write disposable build files.
The mount list covers the dependency suite, desktop tests and focused Cargo
tests. Suites needing other services, writable source or host settings need
their own environment. The warm hook has no verification credentials.
Use explicit verification to retrieve history.

## Connect Codex

1. Close active clients. Save existing .codex/hooks.json and .codex/config.toml
   outside Git, including whether either was absent. Review both generated
   files under `$private`. On a fresh clone copy the candidate files as below.
   For custom files merge unrelated settings unchanged and replace the old
   Cognitive Gateway registrations. Never run both hook transports together.
2. Keep the generated absolute launcher path. Do not commit machine-specific
   settings. The checkout tracks hooks.json. Restore the original before
   staging other changes. Restart Codex, review the project and hook trust
   prompts and verify the effective server and both command hooks.
3. From the project root and a subdirectory check an ordinary request, then
   a separate explicit inspection. The latter must return only the approved
   context or a refusal. Capture tool denial outside the inspection turn.
   A changed HEAD requires `& $cg start` again, including after rollback.

```powershell
Copy-Item -LiteralPath "$private\hooks.json" -Destination .codex\hooks.json
Copy-Item -LiteralPath "$private\config.toml" -Destination .codex\config.toml
```

The generated Codex entry uses Docker exec with stdin and no TTY. Pi uses
`cognitive_gateway_prod` and launches its own cg-mcp with an empty environment.
Both publish the two Cargo facts from pinned Git via
[the existing publisher](../scripts/publish-local-project-facts.py).
Use the matching scope, session and full reference for each read. Inspect
the admission only as an operator outside attribution runs. Do not use the
old production JSON as current evidence.

## Optional model and worker

Keep inference disabled until the operator approves sending ordinary prompts
to the local model. The [overlay](../compose.desktop.model.yaml) reuses the
[existing runtime](../compose.model.yaml) in the checkout project. It exposes
no host port. Use the separate qualified Qwen registry and model token.
Installation downloads weights. Check the registry before repeating any
operation. Stop on a failed qualification. Only promote a reviewed passing
candidate. The service runs the ordinary suite on Ollama 0.11.10.

```powershell
& $cg model up -d --build --wait model-service
& $cg model exec -T model-service python service.py inspect
& $cg model exec -T -e CG_MODEL_TIMEOUT=1800 model-service python service.py install /models/qwen3-1.7b-ordinary-candidate-v1.json
& $cg model exec -T -e CG_MODEL_TIMEOUT=90 model-service python service.py test qwen3-1.7b-ordinary-candidate-v1
& $cg model exec -T model-service python service.py promote qwen3-1.7b-ordinary-candidate-v1
& $cg model exec -T model-service install -m 444 /state/registry.json /qualified/registry.json
& $cg model up -d --force-recreate --wait hooks
```

For a live check submit an ordinary request to inspect rules. Confirm that
the advisory task says validated. In a disposable project pause only the
model service with `& $cg model pause model-service`. Expect advisory
unavailability within 25 seconds. Always run `& $cg model unpause model-service`
and repeat the check with a fresh turn. Never use a real confidential prompt.
Repeat the registry export and recreate hooks after any promotion or rollback.
The installer checks evidence, alias and protocol before use. Restore the
base hook with `& $cg start` to opt out. Use `& $cg model stop model-service runtime`
after opting out. Never promote unqualified or timed-out output. See
[ordinary model guidance](natural-language-ingress.md) for semantics.
Build the optional offline worker with `& $cg compose build worker`.
For approved MODEL or EVALUATION JSON use the project Compose command
`run --rm -T worker` with that JSON on stdin. The worker has no mounts,
authority or provider credentials.

## Recovery

- For unavailable Docker or a cold service check the daemon, context,
  `& $cg compose ps -a` and `& $cg compose logs --tail 20 hooks codex`.
  No automatic local launcher runs. The PowerShell hook maps errors to exit 2
  and bounds Docker execution inside Codex's 5 and 25 second budgets.
  Restart with a fresh turn. Never manufacture a permit.
- For admission errors check HEAD, the clone path, wire identity, workspace
  and session. A full checkout is required. Rebuild after reviewed changes.
  The generated admission and catalog disappear with the container. Decision
  state persists in the project volume. Keep that volume private. Replay
  denials survive a restart. Permits expire with the service instance.
  After a restart or restore begin a fresh session and turn.
- For database failures check health, SCRAM and runtime credentials. Restore
  the matching credentials from backup. A failed plan exits 2. A confirmed
  failing test exits 1. Treat startup, incomplete verdicts and store failures
  as infrastructure failures. Keep stage, elapsed time and status on stderr
  separate from protocol output.
- Before an upgrade stop clients and verification. Retain the previous Git
  revision, Docker image IDs and settings. Take a protected snapshot of
  stopped volumes and credentials together. For a logical backup with
  PostgreSQL running, use the commands below. Copy the backup out before
  recreating the database container. Protect the backup like the database.
  Rehearse restore in a separate project with the same PostgreSQL major,
  role credentials and empty destination database. Reapply migration and
  compare schema version, execution count and selected plans. Never attach a
  legacy trust-authenticated cluster to this deployment.
- To stop use `& $cg compose stop` or `& $cg model stop` with optional services.
  Preserve volumes. For rollback stop clients, restore the pinned checkout,
  settings and matching saved images and data in a separate project. Use
  `compose up --no-build` with restored image tags. Restore the saved host
  hook and MCP files to return to the legacy workflow. Avoid mixed launchers.
  Never use volume removal as recovery.

```powershell
& $cg compose exec -T postgres bash -ec 'export PGPASSWORD=$(cat /run/secrets/admin); umask 077; pg_dump -U cognitive_gateway -Fc -f /tmp/gateway.dump cognitive_gateway'
& $cg compose cp postgres:/tmp/gateway.dump "$private\gateway.dump"
# In the disposable destination project after provisioning its roles
& $cg compose cp "$private\gateway.dump" postgres:/tmp/gateway.dump
& $cg compose exec -T postgres bash -ec 'export PGPASSWORD=$(cat /run/secrets/admin); createdb -U cognitive_gateway rehearsal && pg_restore --exit-on-error -U cognitive_gateway -d rehearsal /tmp/gateway.dump'
```

## Qualification

Record Git SHA and clean status, Docker context and versions, client wire
identities, image digests, Compose config hash, scenario, elapsed milliseconds,
exit code and sanitized result for each trial. Exclude raw prompts, credentials
and private paths. Repeat on clean Windows and a restored upgrade. Use the
[smoke script](../tests/desktop/smoke.ps1) as an operator check only.

| Criterion | Required evidence | Current scope |
| --- | --- | --- |
| CG19-01 | Clean Windows start and installed clients | Linux Compose and Pi connection exercised, Windows pending |
| CG19-02 | Cold and warm parallel sessions across checkouts within budgets | Parallel Docker calls exercised, installed timing pending |
| CG19-03 | Ordinary permit, denied inspections, replay, loss and foreign binding | Component and Docker checks, installed enforcement pending |
| CG19-04 | Explicit plan, observed selection, separate plan and test faults | Disposable database and focused suites exercised |
| CG19-05 | Restart, daemon loss, model timeout, database outage, upgrade and rollback | Model timeout and recovery, database recovery and logical restore exercised, full rehearsal pending |
| CG19-06 | Fresh installed pilot after recovery | Open |
| CG19-07 | Independent reproduction and review | Open |

For #477 reserve an untouched open task after recovery. Obtain two independent
`cg_situation_inspect_v1` results per installed client before edits or direct
source reads. Record the tool exchange IDs and Pi process status. Have a
separate reviewer recompute source facts and canonical digests at that SHA,
check provenance, scope and session, and reject stale, substituted or foreign
results. Link the resulting decision to a real PR and check. Require a second
operator's reproduction before closing #565.
