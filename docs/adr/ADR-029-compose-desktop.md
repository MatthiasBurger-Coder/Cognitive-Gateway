# ADR-029 — Run Cognitive Gateway through Docker Compose on Windows

**Proposed · 25 December 2026 · [EPIC-19 #565](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/565)**  
Follows [ADR-028](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/adr/ADR-028-semantic-to-session.md). Source snapshot [main at b67adb1](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/b67adb1a2865131fe5eb312286cb074ea552b658). Scope is a single developer workstation. Approval, implementation and live qualification are open.

## Scope of the proposal

[Draft PR #566 at cc2055dd](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/566) already implements a related WSL and native Linux profile. Its [desktop build](../../operations/desktop/Dockerfile) includes cg-verify and cg-prompt. The inventory below describes the earlier main snapshot. Verify the candidate build, its digest and compatibility before accepting it. The PowerShell adapter still needs installed Windows qualification.

The Windows proposal below assumes reuse of external services. The Linux candidate uses a dedicated PostgreSQL volume and local model endpoint. In 19.1 record the approved topology, migration path and actual ports before packaging. Do not repoint existing storage automatically. Keep Linux observations separate from Windows acceptance. Use a disposable failing transport on installed Codex for the initial decision, then repeat against the integrated profiles in 19.3 and 19.4.

## Decision

Keep Windows Codex and a small native Docker transport on the host. Start a ready, isolated hook container per checkout before enabling the profile. Start a separate stdio process per client session. Run Pi and its own MCP child together in a Pi container. Run verification in a disposable container against a pinned workspace snapshot. Keep the existing database and model projects independently upgradeable.

The reason to keep hooks warm is the **five-second PreToolUse deadline**. Image pulls, compilation, database migration and model loading cannot be on that path. Docker can still use WSL2 internally. No supported launcher invokes wsl.exe, enters a user distribution or requires its binaries, home directory, tokens or /mnt paths.

[The pilot](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477) reported three PreToolUse timeouts and two WSL connection failures. Pi returned tool results before its outer command failed. No verifier plan was visible. These are separate observations. A common cause and a latency improvement remain unproven.

## Source inventory

This inventory describes repository declarations. Installed versions, local overrides, running services, permissions and volume contents require a machine inventory at rollout.

| Existing source | Runtime, identity and state | Deployment implication |
|---|---|---|
| [Root Dockerfile](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/Dockerfile) | rust:latest builder, locked release build, debian:trixie-slim runtime, CA certificates and curl. Ships cg, cg-registry, cg-local, cg-mcp, local-model-proposal and /app/catalog. No USER declared. Default cg --help exits. | Reuse build stages. Add explicit non-root roles, digests and a foreground readiness process. A successful help command proves no service readiness. |
| [PostgreSQL](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.yaml) and [wrapper](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/operations/postgres/compose.sh) | Project cognitive-gateway, postgres:18, DB and bootstrap user cognitive_gateway, loopback 55432 to 5432, postgres_data at /var/lib/postgresql, pg_isready, unless-stopped. Private postgres.env via XDG or override. | Preserve actual project and volume names. Create scoped runtime grants separately. Check schema and permissions after connectivity. |
| [Model project](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.model.yaml) and [service image](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/services/local-model/Dockerfile) | cg-local-model. Optional gateway profile uses root image on internal clients network. Python 3.12.11-slim service joins clients and backend, loopback 8091, /health, model_state at /state, ./models read-only, model_token secret. No explicit service USER. | Reuse service and trusted origin http://model-service:8091. Relocate default /etc token source to a private provisioned path. Keep published loopback compatibility optional. |
| [Runtime](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.model.yaml), [NVIDIA](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.model.gpu.yaml), [AMD](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.model.amd.yaml), [Vulkan](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/compose.model.vulkan.yaml) | Ollama 0.11.10 CPU digest pinned, backend only, 11434, model_artifacts at /root/.ollama, ollama list, one loaded model and parallel slot. NVIDIA requests all GPUs, ROCm uses kfd and dri, Vulkan requires an explicit image and dri. | Default CPU. Select at most one qualified overlay. Keep GPU access with runtime. Check model identity and an admitted probe separately. The 180 s model timeout cannot govern hooks. |
| [Offline worker](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/services/cognitive-worker/Dockerfile) | Digest-pinned Python 3.12 slim, UID/GID 10001, isolated pipeline.py execute. No service in the two base files. | Optional offline job with approved input and separate output only. No automatic learning or promotion. |
| [Linux installer](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/install/linux-cli.sh), [shell inventory](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/shell-entry-points.md), [model wrapper](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/operations/local-model/compose.sh) | CLI and registry, optional session binaries. Shell helpers orchestrate credentials, model operations and tests. | Retain for existing Linux users. Supply native Docker invocations for Windows. Run shell helpers only in appropriate Linux environments without nested Docker control. |
| [Codex template](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/examples/codex-local/config.example.toml), [hooks](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/.codex/hooks.json), [implementation](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/scripts/codex_gateway_hook.py) | Clean env stdio, verified wire pair, scoped admission and session. MCP startup/tool limits 10/35 s. Both hooks use Bash, Git and isolated Python with 25/5 s limits. Hook reads local TOML, validates env or WSL launcher, derives sibling executables and uses target/codex-gateway markers. | Generate distinct host transport and internal validated env profiles from one binding. Changing only the command breaks validation. Package cg-prompt for ordinary guidance and cg-local for one-shot decisions. |
| [Pi template](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/examples/pi-local/mcp.example.json) and [setup](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/pi-local-setup.md) | Optional cognitive_gateway_prod profile, pi 1.10.0 example, pi-session binding, pi-session-prod session. Windows uses wsl.exe and Ubuntu. | Pin Pi, its runtime and MCP integration from verified packages. Recheck actual initialize.clientInfo. Disable duplicate registrations. |
| [Verifier](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/scripts/codex_verify.py), [hook guide](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/codex-gateway-hook.md), [CI](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/.github/workflows/rust.yml) | Python front end expects sibling cg-verify and PostgreSQL. CI uses Python 3.11, Rust stable with Clippy, rustfmt and LLVM tools, contract requirements, coverage 7.15.2, bubblewrap and libseccomp2. | **Supply gap**. No reproducible cg-verify target was identified in the inspected tree. Require source or an approved versioned artifact and compatibility proof. A wrapper alone cannot satisfy acceptance. Keep Docker-dependent fixture provisioning on the host. |

The supported ingress is private stdio. Other binaries such as cg-invoke, cg-github-mcp and cg-conformance-mcp are outside the default profile. No new public listener or general-purpose daemon is required.

## Alternatives

Expected behavior only. Compare on the same host, image set and revision.

| Option | Isolation | Startup | User WSL | Resources | Failure behavior |
|---|---|---|---|---|---|
| Existing direct launch | Shared distro state | Process plus possible distro wake | Required on current Windows path | Shared tools and caches | Distro failure can affect several clients |
| One persistent toolbox | Hooks share writable build state and credentials | One cold start, cheap subsequent exec | None | One large resident image | Restart interrupts all roles |
| New container per call | Strong per-call separation | Creation and mount cost on every hook | None | Low idle, high concurrent churn | Marker continuity needs external coordination |
| **Warm hooks, session processes, disposable verifier** | Separate role mounts and session identities | Preflight once, bounded exec for hooks | None | Idle hook cost per checkout, test peaks on demand | Verifier failure stays local. Engine loss still affects all roles |

Prefer the last option because it separates the strictest deadline from the highest privilege and resource demand. Reconsider if measured warm exec misses budget or per-checkout idle cost exceeds the agreed workstation budget. Do not extend hook deadlines to hide failures.

## Target architecture

```mermaid
flowchart TD
  subgraph Host["Windows host"]
    C["Codex UI"] --> T["Native Docker transport"]
    O["Operator"] --> T
  end
  subgraph Work["Compose workspace"]
    H["Warm hook service"] --> V["Private turn state"]
    M["Codex cg-mcp"]
    P["Pi"] --> I["Pi cg-mcp child"]
    J["Disposable verifier"]
    M --> A["Existing application ports"]
    I --> A
    H --> A
    J --> D["Scoped PostgreSQL adapter"]
    A --> D
    A --> L["Qualified model adapter"]
  end
  T -->|"exec -T"| H
  T -->|"stdio"| M
  T -->|"run"| P
  T -->|"authorized run"| J
  D --> DB["PostgreSQL"]
  L --> SVC["Model service"]
  SVC --> R["Ollama"]
```

Application ports in the diagram are in-process abstractions. Each composition root wires only authorized adapters. Keep Docker, process launch, path mapping, clocks, credentials and persistence in infrastructure per [ADR-008](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/adr/ADR-008-hexagonal-architecture.md). Preserve one session owner per [ADR-021](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/adr/ADR-021-shared-structured-session-ownership.md) and isolation per [ADR-025](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/adr/ADR-025-process-isolation.md). The host alone controls Docker. Pi starts its bundled cg-mcp directly with private pipes. Giving Pi Docker access to launch a sibling would violate this boundary.

## Operating contract

1. **Provision.** A trusted host launcher selects a fixed Compose file, context, project and allowlisted entry point. Never interpret prompt text as flags. Validate engine identity, Compose version, pinned images, client versions, lock hashes and free resources. Record a redacted manifest. Build from the reviewed revision with Cargo.lock, frozen Python and Pi dependencies and digests for every base and final image. Refuse missing pins. No build or pull from a hook.
2. **Bind.** Map one canonical Windows checkout to /workspace. Resolve case, symlinks, junctions and Git worktree metadata before admission. Reject escapes, conflicting aliases or missing Git objects. Mount only the matching metadata read-only or stage a validated self-contained snapshot. Regenerate scoped admission for the new path and check with cg-local --check. Preserve principal, workspace, project, binding, session, Git revision and digest. Verify both profiles agree with actual wire identity. Never trust a profile supplied by the inspected branch.
3. **Start.** Keep both existing projects. Attach authorized consumers to explicitly resolved external networks for postgres:5432 and model-service:8091. Never guess project prefixes or use container localhost for peer services. Keep runtime backend private. Check DB role and schema, model readiness when required, hook state permissions and a round-trip stdio handshake. Enable clients only after required checks. A disabled optional model cannot change solver selection.
4. **Serve.** Use non-TTY pipes, one MCP process per session, protocol-only stdout, sanitized stderr and exact exit propagation. Forward EOF and cancellation. Only the interactive Pi shell may have a TTY. Launch both hook decisions inside the warm service. Use a monotonic end-to-end watchdog including Docker startup, leaving a proposed 500 ms return margin within 5/25 s. Cancel timed-out work and reject late results. A transport failure must produce the client's verified blocking response for protected work. Disable rollout if the installed client continues on transport failure.
5. **Protect turns.** The current marker records an explicit restriction. Absence alone cannot establish that an ordinary turn was evaluated. Use private per-checkout, per-principal storage with restricted ownership, separate from build targets. Atomically bind completion and restriction to binding, session, turn and service generation. Validate before tool use. Reject stale, missing, corrupt or foreign state. Never replay a previous approval. On restart invalidate outstanding turns and require fresh submission. Preserve the explicit restriction even on failed parsing. Optional ordinary guidance may be absent without granting authority. Review any new decision semantics separately before enabling the profile.
6. **Verify.** Only an authorized ordinary session can request a plan and then the selected suite. Pass an immutable revision plus approved diff digest. Give the runner a disposable writable copy, isolated caches and test fixtures. Keep database credentials in the trusted verifier adapter and out of test subprocesses. No production writes from tests. The existing session owner alone applies an approved diff after checking the base again. An explicit inspection cannot start a session, edit, delegate or invoke extra tools.
7. **Stop and recover.** Stop admission, drain or cancel sessions, reconcile uncertain effects, then stop workspace services. Leave shared projects and volumes intact. Back up profiles, grants, schema, database, model registry and artifact identities before upgrade. Test restore to separate volumes. On failure disable the new profile, restore the previous image/configuration set and compatible data in isolation, verify counts, digests and grants, then rebind fresh sessions. Never use down -v, silently switch to WSL or attach an older database major to upgraded storage.

### Least privilege and capacity

| Role | Permitted access | Denied by default |
|---|---|---|
| Hooks | Read-only checkout, immutable trusted scripts and admission, private marker volume, bounded temp space | Editable policy, Docker socket, solver credentials and unrelated homes |
| Codex MCP and Pi | Separate read-only inspection snapshots, private session directories and role-specific credentials | Other bindings, marker writes, direct Ollama and unrestricted network access |
| Verification | Disposable workspace, selected test data, bounded scratch and scoped adapter | Host checkout writes, developer tokens, Docker control |
| Edit owner | Explicitly admitted patch and one matching writable worktree | Cross-workspace edits and inherited inspection permissions |

Run non-root with read-only image filesystems, dropped capabilities and no privilege escalation. Validate Linux ownership on named volumes. Scope model tokens to the adapter that needs them. A shared Pi process boundary assumes trusted installed Pi and approved extensions. Require a separate broker design review before admitting untrusted extensions. Prove sandbox support under the selected engine without privileged mode.

Initial **trial limits**, subject to measurement, are 1 CPU and 512 MiB per hook service, 1 CPU and 1 GiB per client container, one verifier at 4 CPUs and 6 GiB. Keep model concurrency at one. Size DB, model RAM and VRAM against the selected model and host before activation. Record aggregate headroom, idle RSS, peak memory, CPU time, disk growth and OOM events. Reduce concurrency first.

### Ownership boundaries

- [EPIC-15 #475](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/475) owns fact publication, reuse and verified learning. [#477](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477) owns the live pilot. Deployment supplies transport evidence only.
- [EPIC-16 #501](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/501) owns contributor policy. Resolve [ai-capabilities](https://github.com/MatthiasBurger-Coder/ai-capabilities/tree/791182dfd3370782dfdc951f400b82728109266d) using the [consumer lock](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/.agents/capabilities/lock.json) and [lifecycle](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/engineering/project-lifecycle.md). Verify document hashes offline. Hold dependent decisions on mismatch. Keep the typed catalog as the sole built-in definition source. No floating Git fetch or second registry.
- [EPIC-17 #522](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/522) and [#382](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/382) own event schemas, correlation and RCA. Emit sanitized stage, elapsed time, outcome, exit status, revision and opaque correlation ID through existing ports. Exclude prompts, tokens and raw configuration.
- [EPIC-18 #549](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/549) owns CG-26 routing, solver qualification, escalation and fallback. [#249](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/249) owns model packaging. Preserve Codex and qualified Qwen integrations. Never infer solver identity from an image tag or route directly to Ollama.

## Review record

Single-author design assessment. No independent sign-off. All four reviews are required before implementation.

| Perspective | Finding | Evidence needed for acceptance |
|---|---|---|
| Architecture | Role isolation fits the ports. Lost markers and launcher parsing affect trust. | Approve the binding translation and state contract. Separate compatibility review for policy or v1 changes. |
| Developer | Existing wrapper assumes sibling executables and local paths. | Identify cg-verify provenance, reproduce a clean build and compare plan and suite outputs. |
| Operator | Existing storage can be orphaned by project renaming. Docker remains a shared failure domain. | Verify actual volume IDs, measured capacity and recovery from a restored copy. |
| QA | Successful MCP replies can mask a failed client process. | Prove terminal status, adversarial state cases, deadline enforcement and independent replay. |

## Proposed child issues for #565

The local IDs map to the native children of #565. Keep the parent and all existing issues open until independently evidenced. Each story owns one deliverable. All scenarios below are specifications, currently unexecuted.

### 19.1 — Approve the deployment contract

**Depends on** this proposal. **Owns** manifest and decision review. No runtime changes.

**EARS** When a deployment profile is proposed, the maintainer shall record each executable origin, identity, version, path, volume, network, limit and rollback owner and hold approval for unresolved dependencies.

```gherkin
Scenario: Missing verifier provenance
  Given the profile names cg-verify without a reproducible source or approved digest
  When the four perspectives review the manifest
  Then packaging remains blocked with a named evidence gap
  And no installed host binary is substituted
```

### 19.2 — Build role images and compose existing dependencies

**Depends on** 19.1. **Owns** Dockerfiles, dependency locks, Compose roles, health probes and capacity settings. No client policy.

**EARS** When the operator starts a pinned profile, Compose shall reuse the selected database and model projects, verify required dependencies and expose readiness only for usable roles.

```gherkin
Scenario: Upgrade an existing CPU deployment
  Given recorded database and model volume identities and an approved verifier
  When the operator starts the workspace with the CPU profile
  Then the recorded volumes remain attached to their original owners
  And a wrong database schema prevents verifier readiness
  And the offline worker and GPU overlays remain disabled
```

### 19.3 — Connect Windows Codex and containerized Pi

**Depends on** 19.2. **Owns** native transport, profile generation, path translation, watchdog and exit handling. No admission policy changes.

**EARS** When either client connects, the adapter shall preserve its verified wire identity and v1 binding across private stdio and report transport and final process status separately.

```gherkin
Scenario: Pi exits after successful replies
  Given Windows has Docker and Codex with no configured user distro
  When containerized Pi receives two valid replies and exits with status 1
  Then the launcher reports both replies and status 1 separately
  And no diagnostic appears on the MCP protocol stream
  And no direct WSL or local CG command runs
```

### 19.4 — Isolate turns and workspace permissions

**Depends on** 19.2 and the reviewed state contract. **Owns** marker lifecycle, mount policy, permissions and denial tests. Integrates with 19.3.

**EARS** If the current protected turn lacks a trustworthy matching decision, the hook shall block the action before any effect.

```gherkin
Scenario Outline: Reject unsafe state
  Given two workspaces with concurrent sessions
  When PreToolUse observes <state> for a protected action
  Then the action is blocked without a write, tool call, delegation or new session
  And the other workspace remains unaffected
  Examples:
    | state |
    | approved inspection |
    | denied inspection |
    | missing decision |
    | stale generation |
    | foreign binding |
    | corrupt marker |
```

### 19.5 — Execute admitted verification and classify failures

**Depends on** 19.2 and 19.4. **Owns** verifier execution and comparison with the native reference suite. Reuse existing logging.

**EARS** When a verification request is admitted, the runner shall emit a visible plan before running its selected suite and identify the first failing stage without disclosing inputs.

```gherkin
Scenario: Distinguish planning from a failed assertion
  Given the same snapshot and the architecture test_dependencies reference suite
  When planning fails in run A and an assertion fails after planning in run B
  Then A records a plan failure and starts no suite
  And B records a test failure with the suite exit code
  And both records include elapsed time and a correlation ID
```

### 19.6 — Rehearse operations and recovery

**Depends on** 19.3–19.5. **Owns** installation, troubleshooting, backup and rollback guides plus fault rehearsal. No new retry policy.

**EARS** If a required dependency is unavailable, the deployment shall stop affected operations within their budgets, preserve durable data and require fresh readiness before resumption.

```gherkin
Scenario: Restore an interrupted upgrade
  Given a tested backup and a recorded previous release
  When the upgraded service restarts during an inspection and recovery fails
  Then the old turn cannot authorize tools
  And the operator restores the previous release against a separate compatible copy
  And counts, grants and artifact identities match the recorded baseline
```

### 19.7 — Qualify the integrated deployment and repeat the pilot

**Depends on** 19.6. **Owns** evidence matrix, second-operator reproduction and closure recommendation. Reuse #477 without creating another pilot.

**EARS** When qualification completes, QA shall link each criterion to revision-specific evidence and withhold closure if a required observation, independent review or reproduction is missing.

```gherkin
Scenario: Reject incomplete attribution
  Given a recovered stack and an open CG task before edits
  When both installed clients inspect two Git facts each without direct reads
  Then an independent check compares all four observations against pinned Git
  And a stale, synthetic or foreign observation keeps qualification open
  And a valid fact must inform a decision linked to the actual PR and check result
```

## Acceptance and measurement plan

Run on clean and upgraded Windows installations. Record commit, image digests, engine/backend, Compose version and redacted configuration digest, hardware, actual client versions, active profiles and reviewer. Proposed sample per installation is ten cold starts and 100 warm calls per hook across at least two workspaces and two sessions each. Separate image acquisition, stack readiness, transport, decision and total elapsed times. Report p50, p95, maximum and every deadline breach. A percentile cannot excuse a missed healthy deadline.

| Parent criterion | Delivery and evidence | Status |
|---|---|---|
| CG19-01 | 19.1–19.3. Clean start transcript, execution locations, process trace and absence of distro fallback | Not run |
| CG19-02 | 19.3–19.4. Concurrent ordinary and explicit calls, cold and warm timings, strict 5 s and 25 s healthy limits, bounded cold denial | Not run |
| CG19-03 | 19.4. Approved inspection stays read-only, ordinary control behaves as admitted, negative matrix, mount and credential inventory, no socket | Not run |
| CG19-04 | 19.5. Compare plan, selected tests and exit with python3 -m unittest discover -s tests/architecture -p test_dependencies.py. Inject startup, admission, database, plan and test faults separately | Not run |
| CG19-05 | 19.6. Docker offline, restart, model timeout, DB outage, Pi final status, backup, upgrade and rollback transcript in disposable environment | Not run |
| CG19-06 | 19.7. Four fresh cg_situation_inspect_v1 observations for cg-project-cargo-workspace and cg-project-cgsl-dev-edge. Independently validate commit, digest, scope and session per [fact guide](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/b67adb1a2865131fe5eb312286cb074ea552b658/docs/local-project-facts.md) | Not run |
| CG19-07 | 19.6–19.7. Second operator follows guides, records deviations and residual risks. Independent reviewer checks matrix before closure | Pending |

**Next decision:** confirm the verifier supply chain and demonstrate that installed Codex blocks protected operations on Docker transport failure. If either is unresolved, retain proposed status and keep the new profile disabled.

## Existing Linux and WSL candidate from PR #566

Proposed for [#565](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/565).
The existing [stdio trust boundary](ADR-020-codex-local-trust-no-key-contract.md)
and [model qualification](ADR-017-replaceable-qualified-local-model-runtime.md) apply.

### Context

The local Codex hooks invoke Bash, Git and Python, and the previous Pi profile
launches a WSL executable. The pilot observed timeouts and connection failures.
Their common cause is unknown. A single container per hook would put creation,
Git publication and validation of every inspection profile in the five-second
tool budget. Running a Compose controller inside Pi would expose the daemon.

### Decision

Use [a separate Compose project](../../compose.desktop.yaml) per absolute checkout.
Keep Codex and Docker control on the host. On WSL and native Linux the
[transport](../../operations/desktop/desktop.sh) uses Bash and GNU timeout,
pins a local Unix socket in the generated profiles and requires a successful
container receipt. An unavailable CLI blocks with exit 2. The separate
PowerShell adapter remains available outside this qualification matrix.
Run a warm hook service and a distinct Codex stdio service. Pi runs in a
disposable container with its own local stdio child. Verification is an explicit
one-shot command. Both clients use the same path inside their own namespaces.
The existing publisher derives resources from the mounted HEAD. Recreate
services on revision changes. Preserve v1, the typed catalog, scope checks,
the existing restricted database role and the model qualification procedure.

| Component | Owner, mounts and transport |
| --- | --- |
| Codex UI | Operator account, generated MCP and hook entries. Host edits require separate authorization. |
| hooks | UID 1000, read-only source, private admission and catalog in tmpfs, SQLite decision volume. No DB secret. Optional ordinary model shares the qualified service's loopback. |
| codex | UID 1000, read-only source and private admission, Docker exec stdin/stdout with no network. |
| pi | UID 1000, read-only source, ephemeral home, provider network, clean environment for the MCP child. |
| verify | UID 1000, trusted tests, extra read-only test sources, disposable build files, runtime secret and database loopback. |
| postgres | PostgreSQL 18, dedicated data volume and SCRAM on port 5432 inside an isolated namespace. Admin credential confined to PostgreSQL. |
| model-service, runtime | Optional local inference on 127.0.0.1 port 18093, private Ollama backend on 11434, separate model registry and weights. |
| worker | Optional existing offline evaluator, UID 10001, JSON over stdin, no network or credentials. |

### Consequences

The [runbook](../desktop.md) covers setup, rollback and qualification. Active
profiles require a trusted full clone. Code in mounted scripts, tests and Git
history must be reviewed before use. The project hides local Git configuration
and excludes host home, project secrets, socket, local Pi and Codex files from
the source mounts. Docker administrators retain full control. A positive
ordinary decision does not authorize an edit. Losing state, missing identifiers,
expired calls and foreign bindings block tool use. The inspection path cannot
start a session. Legacy settings remain an explicit rollback option.

Keep the desktop database separate from legacy volumes to avoid changing
credentials or authentication on an existing cluster. An operator can rehearse
migration on a restored copy. No automatic import, fallback or deletion.
Qualification uses local Docker Engine on WSL and native Linux only.
