# Compose runbook for #565

This deployment is under qualification. See [ADR-029](adr/ADR-029-compose-desktop.md)
and the [evidence matrix](#qualification). Use a trusted full clone with
a real .git directory and Linux containers. Keep credentials outside the clone,
including Git history, reflogs and mounted subdirectories. Keep standard LF
checkout settings. Review the [adapter](../operations/desktop/entry.py),
[PowerShell transport](../operations/desktop/desktop.ps1) and Compose files
before granting project trust.

## Test environments and startup

Run qualification exclusively on **WSL** and **native Linux**, each with
its own local Linux Docker Engine and Compose plugin. Record the host kernel
and engine separately. A Linux container on WSL provides WSL evidence only.
Use a trusted Linux filesystem checkout, Bash, GNU coreutils and a local
Docker socket. Run the following in a fresh shell from the checkout root.
Use a new private directory for each disposable trial. Keep the directory
and project name together for restarts and recovery.

```bash
set -euo pipefail
uname -sr
docker info --format '{{.OSType}} {{.OperatingSystem}}'
docker compose version
export CG_HOST_ROOT="$(pwd -P)"
export CG_DESKTOP_ID="cg-$(cat /proc/sys/kernel/random/uuid)"
export CG_SECRET_DIR="$(mktemp -d)"
(umask 077
 for name in admin runtime model; do
   od -An -N32 -tx1 /dev/urandom | tr -d ' \n' > "$CG_SECRET_DIR/$name"
 done)
compose() { docker compose --env-file /dev/null -p "$CG_DESKTOP_ID" -f compose.desktop.yaml "$@"; }
compose config --quiet
compose build hooks pi verify
compose up -d --wait --wait-timeout 90 postgres
compose exec -T postgres bash /deploy/migrate.sh
compose up -d --force-recreate --wait --wait-timeout 90 hooks codex
bash tests/desktop/smoke.sh
bash operations/desktop/desktop.sh verify run python:desktop test_transport
# Keep the services running for the installed client check below.
```

The client containers run as UID 1000. Use a matching Linux account for
the private bind-mounted runtime secret. Keep mode 0600. The smoke check
exercises both hook events via Compose, checks Pi's connection and exit
status and runs the dependency plan and suite. Record installed client
observations separately. For recovery tests use the same `compose` function
before stopping the services. For the optional model set
`CG_MODEL_TOKEN_FILE=$CG_SECRET_DIR/model` in the environment and append
`-f compose.model.yaml -f compose.desktop.model.yaml` before the subcommand.

## Installed Linux client and second operator check

Use Codex 0.180.0 with direct access to the selected Unix socket. Review
[the Linux transport](../operations/desktop/desktop.sh) first. Use a fresh
disposable clone without personal Codex settings. Generate both candidates
outside Git, inspect the absolute path, socket, two hooks and five enabled
MCP tools. A changed checkout path, daemon or project needs new profiles.

```bash
cg=operations/desktop/desktop.sh
bash "$cg" profile hooks > "$CG_SECRET_DIR/hooks.json"
bash "$cg" profile mcp > "$CG_SECRET_DIR/config.toml"
cat "$CG_SECRET_DIR/hooks.json" "$CG_SECRET_DIR/config.toml"
```

With Codex closed, install only in that fresh clone. Preserve an existing
custom profile by merging the registrations manually. Never stage the
machine-specific hooks file.

```bash
test ! -e .codex/config.toml
git diff --exit-code HEAD -- .codex/hooks.json
cp .codex/hooks.json "$CG_SECRET_DIR/original-hooks.json"
install -m 600 "$CG_SECRET_DIR/hooks.json" .codex/hooks.json
install -m 600 "$CG_SECRET_DIR/config.toml" .codex/config.toml
codex mcp list
```

Review and trust the project **and both individual hooks** in Codex.
Check the effective commands and trust status in `/hooks` before sending
requests. Project trust alone can leave the hooks inactive. Stop on any
untrusted, missing or duplicate registration. Confirm that an ordinary
request to print a fixed word runs. In a separate turn use
`CG: inspect workspace dependencies`. Expect inspection context and no
tool effects. Check rejection with `CG: unsupported`. Use a new turn after
any outage. Restart both services on HEAD changes. To check the verifier
use `bash "$cg" verify run python:architecture test_dependencies`. The
launcher requires a matching final status. Exit 2 with stage `startup`
means there was no reliable verdict, even if Docker returned 1.

For independent reproduction record the SHA before installation, kernel,
Docker and Compose versions, image IDs, configuration hash, client versions,
exit statuses, timings and expected versus observed effects. Include
`compose config | sha256sum` and `compose images`. Exclude credentials,
personal paths and raw prompts. Report any deviations and return the
sanitized record to the reviewer. After closing Codex, check that only
your generated files are being restored.

```bash
cmp "$CG_SECRET_DIR/hooks.json" .codex/hooks.json
cmp "$CG_SECRET_DIR/config.toml" .codex/config.toml
cp "$CG_SECRET_DIR/original-hooks.json" .codex/hooks.json
mv .codex/config.toml "$CG_SECRET_DIR/used-config.toml"
compose stop
git status --short
```

## Windows client installation reference

This section describes the optional client configuration outside the test
matrix. All verification and acceptance runs use the Linux commands above.

Use Windows PowerShell 5.1 or later, Codex and a Docker CLI with Compose,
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
3. A changed HEAD requires `& $cg start` again, including after rollback.

```powershell
Copy-Item -LiteralPath "$private\hooks.json" -Destination .codex\hooks.json
Copy-Item -LiteralPath "$private\config.toml" -Destination .codex\config.toml
```

Both Docker clients register `cognitive_gateway`. The [desktop allowlist](../operations/codex/desktop-tools.json)
selects five inspection tools from the [v1 catalog](../schemas/codex/v1/catalog.json).
Linux and Windows Codex use `enabled_tools`. Pi uses codemode with other tools hidden.
Each client has its own binding, session, catalog snapshot and admission.

Rebuild the client, Pi and verifier images, recreate hooks and Codex, then
regenerate the Codex MCP profile using the steps above. On Windows run
`prepare` again before `start`. Merge the updated registration into any
custom settings and restart the clients. Replace Docker Pi references to
`cognitive_gateway_prod` with `cognitive_gateway`. The optional standalone
Pi profile remains separate.

The [canonical host](codex-canonical-host.md) admits the default read-only
dependency analysis in DEVELOPMENT / FULL_PATH. Inspect a Cargo fact by
reference and assess the admitted `assembly`. Resolve the pinned plan, rules
and process. Use the resulting `local-resolution` reference for explain and
compile. Compile also requires the admitted projection, `step-condition.0`
and an empty candidate list. References belong to the issuing binding.
No session mutation or additional inspection route is granted. Explicit
Codex inspection prompts retain their hook restrictions.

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

```bash
export CG_MODEL_TOKEN_FILE="$CG_SECRET_DIR/model"
model() { compose -f compose.model.yaml -f compose.desktop.model.yaml "$@"; }
model up -d --build --wait model-service
model exec -T model-service python service.py inspect
model exec -T -e CG_MODEL_TIMEOUT=1800 model-service python service.py install /models/qwen3-1.7b-ordinary-candidate-v1.json
model exec -T -e CG_MODEL_TIMEOUT=90 model-service python service.py test qwen3-1.7b-ordinary-candidate-v1
model exec -T model-service python service.py promote qwen3-1.7b-ordinary-candidate-v1
model exec -T model-service install -m 444 /state/registry.json /qualified/registry.json
model up -d --force-recreate --wait hooks
```

For a live check submit an ordinary request to inspect rules. Confirm that
the advisory task says validated. In a disposable project pause only the
model service with `model pause model-service`. Expect advisory
unavailability within 25 seconds. Always run `model unpause model-service`
and repeat the check with a fresh turn. Never use a real confidential prompt.

The desktop service preloads the active qualified model at startup. After
idle eviction the first ordinary request returns advisory unavailability
and schedules a prompt-free preload. Allow up to 90 seconds for that load.
The service checks the loaded snapshot name, digest and remaining lifetime
before inference. It leaves a different loaded model alone. Check readiness
inside the service and submit a fresh turn after it reports ready.

```bash
model exec -T model-service python -c "import urllib.request; print(urllib.request.urlopen('http://127.0.0.1:18093/ready', timeout=5).status)"
```

Container health alone only confirms that the process is live. A slow
generation may still exceed the 12 second service deadline. For quarantined
capacity follow the [inflight job recovery procedure](local-model-runtime.md).
Stop hooks and registry operators first. A service restart alone leaves the
marker in place. See [RCA565](incident-resolutions/RCA565.md).

This upgrade changes the service implementation hash for all profiles.
Keep the previous image and registry together for rollback. Use a fresh
registry or new candidate IDs and qualify again before promotion.

Repeat the registry export and recreate hooks after any promotion or rollback.
The installer checks evidence, alias and protocol before use. Restore the
base hook with `compose up -d --force-recreate --wait hooks` to opt out. Use `model stop model-service runtime`
after opting out. Never promote unqualified or timed-out output. See
[ordinary model guidance](natural-language-ingress.md) for semantics.
Build the optional offline worker with `compose build worker`.
For approved MODEL or EVALUATION JSON use the project Compose command
`run --rm -T worker` with that JSON on stdin. The worker has no mounts,
authority or provider credentials.

## Recovery

- For unavailable Docker or a cold service check the daemon, context,
  `compose ps -a` and `compose logs --tail 20 hooks codex`.
  No automatic local launcher runs. The smoke test checks the 5 and 25 second
  budgets and fails on unexpected exits or timeouts.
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
- To stop use `compose stop` or `model stop` with optional services.
  Preserve volumes. For rollback stop clients, restore the pinned checkout,
  settings and matching saved images and data in a separate project. Use
  `compose up --no-build` with restored image tags. Restore the saved host
  hook and MCP files to return to the legacy workflow. Avoid mixed launchers.
  Never use volume removal as recovery.

```bash
compose exec -T postgres bash -ec 'export PGPASSWORD=$(cat /run/secrets/admin); umask 077; pg_dump -U cognitive_gateway -Fc -f /tmp/gateway.dump cognitive_gateway'
compose cp postgres:/tmp/gateway.dump "$CG_SECRET_DIR/gateway.dump"
# In the disposable destination project after provisioning its roles
compose cp "$CG_SECRET_DIR/gateway.dump" postgres:/tmp/gateway.dump
compose exec -T postgres bash -ec 'export PGPASSWORD=$(cat /run/secrets/admin); createdb -U cognitive_gateway rehearsal && pg_restore --exit-on-error -U cognitive_gateway -d rehearsal /tmp/gateway.dump'
```

## Qualification

Record Git SHA and clean status, Docker context and versions, client wire
identities, image digests, Compose config hash, scenario, elapsed milliseconds,
exit code and sanitized result for each trial. Exclude raw prompts, credentials
and private paths. Repeat clean start and restored upgrade on WSL and
native Linux. Use the [smoke script](../tests/desktop/smoke.sh) as an
operator check only. The script measures elapsed time using Linux uptime
at 10 ms resolution. Hook deadlines still use Unix time.

The native Linux trial used Ubuntu 26.04.1, Engine 29.1.3 and Compose 2.40.3
at `66ff3e9`. On WSL and native Linux, isolated Codex 0.180.0 installations
read both published Git facts through the app server. Both clients received
a denial for a foreign binding.
The host's confined Snap could not launch Docker. Pi connected through
`pi mcp list` and exited successfully. These operator checks used known
inputs and do not qualify for the fresh-task pilot.

The [PR #566 evidence matrix](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/566)
records host versions, image IDs, configuration hashes and failure timings
for `36aeee1`. Installed hook tests used an offline provider fixture. The
separate pilot used real MCP calls.

| Criterion | Required evidence | Current scope |
| --- | --- | --- |
| CG19-01 | Clean start and installed clients on WSL and native Linux | Compose, Pi connection and installed Codex MCP exercised on both hosts |
| CG19-02 | Cold and warm parallel sessions across checkouts within budgets | Installed clients on both hosts. Maximum measured Docker call 1488 ms at submission and 622 ms before tool use |
| CG19-03 | Ordinary permit, denied inspections, replay, loss and foreign binding | Installed hooks blocked explicit writes, delegation and MCP calls. Discarded submission replies stopped before provider invocation |
| CG19-04 | Explicit plan, observed selection, separate plan and test faults | Disposable database and focused suites exercised |
| CG19-05 | Restart, daemon loss, model timeout, database outage, upgrade and rollback | Both hosts recovered and matched restored logical dumps. Live isolated daemon loss on WSL, simulated socket loss on native Linux |
| CG19-06 | Fresh installed pilot after recovery | Four observations for #540 at `e0e5902` independently checked against Git. See PR #566 for the decision and CI |
| CG19-07 | Independent reproduction and review | Second operator report pending |

For #477 reserve an untouched open task after recovery. Obtain two independent
`cg_situation_inspect_v1` results per installed client before edits or direct
source reads. Record the tool exchange IDs and Pi process status. Have a
separate reviewer recompute source facts and canonical digests at that SHA,
check provenance, scope and session, and reject stale, substituted or foreign
results. Link the resulting decision to a real PR and check. Require a second
operator's reproduction before closing #565.
