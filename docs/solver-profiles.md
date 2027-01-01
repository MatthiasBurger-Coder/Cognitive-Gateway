# Solver profiles

The operator command stores configuration in the existing scoped PostgreSQL
journal. It performs no inference. A configured profile still requires an
independent qualification and current session authorization. The session host reads
the same journal. The installed Pi and Codex command handlers do not yet
submit coding proposals through this path.

## Shared session command

For a single task, Pi and Codex can send `input.solver_selection` on
`cg_session_continue_v2` alongside the session ID, command ID and expected
revision. For example, use the following value to preview an explicit pin.

```json
{"schema":"solver-selection/v1","mode":"manual","candidate_id":"local-a","preview":true}
```

For automatic selection use `"mode":"auto"` and omit `candidate_id`.
A preview returns `result.solver.selected` and an empty `attempts` array.
Execution requires a new request with `preview` set to false. Inspect each
attempt's `observed` model independently of the selected candidate. A
successful proposal does not attest that an edit was verified or applied.

For the deterministic context artifact, set `sessions.artifact_solver_origin`
to `pi` or `codex` in the private host configuration and activate a scoped
profile. The operator sets this origin. It does not authenticate a client.
The built-in launcher accepts automatic selection only. It reserves one
attempt with zero model spend and no external access. The handler checks
the compiled artifact digest. The coordinator checks the session again
before executing the ordinary continuation. Read the verified session
result to confirm completion. A successful attempt alone is insufficient.

Without an origin or a custom launcher, explicit selection returns
`CG_UNSUPPORTED_CAPABILITY`. A revoked profile blocks explicit execution.
Omit the field for the existing session workflow. Model-backed tasks still
require a trusted embedding to register a launcher with
`LocalApplication::with_solver`. A custom launcher takes precedence.

A manual model pin conflicts with a sufficient deterministic handler
(`CG_SOLVER_PIN_CONFLICT`). A required but missing manual choice returns
`CG_SOLVER_MANUAL_REQUIRED`. If no handler or eligible route is available,
the response reports `CG_SOLVER_NO_ELIGIBLE_ROUTE`.

### Installed Codex check

Build `cg`, `cg-mcp`, `cg-local` and `cg-solver-profile` from the same
revision. Use the [installed client prerequisites](codex-installed-client-qualification.md)
and an unused output path on native Linux.

```sh
python3 tests/scripts/cognitive-test-host.py -- \
  python3 tests/scripts/qualify-installed-codex.py \
  --shared-session-fixture --artifact-solver --output target/installed-solver
```

The fixture uses a disposable database, synthetic profile and isolated
client home. It checks refusal of the manual pin, preview parity with the CLI,
one deterministic attempt after consent and verified evidence on reconnect.
It starts no inference turn and does not qualify a model-backed proposal.

### Installed Pi check

Use the same binaries and the direct installed Pi executable. The test
extension runs only in the temporary Pi home with offline mode enabled.
It sends fixture requests through `cg-local` on session start. The test
checks preview parity, a pin conflict, exactly one automatic attempt and
the verified result from a separate process. This tests Pi extension
execution without a prompt or provider account.

```sh
CG_QUALIFICATION_BIN_DIR="$PWD/target/debug" \
  python3 tests/scripts/cognitive-test-host.py -- \
  python3 tests/scripts/qualify-installed-pi-solver.py --pi /absolute/path/to/pi
```

## Operator profile

Build on native Linux with `cargo build --locked -p gateway-daemon --bin cg-solver-profile`.
Run as the coordinator with the migrated database connection supplied privately
in `CG_SOLVER_DATABASE`. Never pass a database password on the command line.
Restrict the connection to trusted operators. The scope argument selects a
journal and is not an authentication mechanism.

```sh
profile=target/debug/cg-solver-profile
"$profile" template project-a > proposal.json
"$profile" inspect project-a
"$profile" validate project-a < proposal.json
"$profile" activate project-a < proposal.json
"$profile" history project-a
```

The example writes a disabled first revision. For subsequent updates set
`expected_revision` to the latest revision from inspect. Keep the private
source document because readback omits secret references. Each invocation
loads the database again. A stale write returns exit 1. Read history after
an uncertain store result (exit 2) before deciding whether to retry.
History contains normalized accepted revisions with their SHA-256 digests,
revocation flags and the last 256 rejected activation fingerprints. The
64 KiB input limit applies before activation. Never embed credentials.

The template preselects Qwen3. To enable it replace the unset labels with
the exact variant, quantization and runtime identifiers, set a positive
memory limit in MiB, the context limit in tokens and the artifact file's
lowercase SHA-256. Use lowercase identifiers of at most 32 characters.
Only Pi and Codex origins are supported. Automatic mode defaults to one
attempt, local only, zero spend and no fallback. Two attempts require
automatic mode, explicit fallback and at least two candidates. The total
timeout is bounded by 300 seconds.

An external candidate requires `allow_external` and a binding such as
`{"kind":"codex_cli","provider":"openai","model":"test","executable_sha256":"…","secret_ref":1}`.
Replace the placeholder with the executable digest. The reference is a
positive numeric slot, never a secret. The configuration cannot authorize
a transfer or spending.

To revoke revision 1 run `"$profile" revoke project-a 1`. Revocation leaves
history intact and does not roll back to an older revision. For legacy
behavior activate the disabled template with the current expected revision.
To restore a prior configuration submit a newly authorized revision from
the original private document.

Run the executable race and restart checks only against a fresh disposable
database using `python3 tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --test solver_profiles -- --include-ignored`.

## Check a CPU Qwen3 service

Use a dedicated, network-isolated Linux service and a separate registry.
The [candidate profile](../models/qwen3-1.7b-coding-solver-v1.json) targets
Ollama 0.40.22 on literal IPv4 loopback, one CPU slot and 2048 context tokens.
Use the [coding intent suite](../models/suites/coding-intent-v1.json) as
`CG_MODEL_SUITE` in that service. It retains the semantic reference cases
and limits, with additional tests for vague commands and missing targets.
It cannot establish independent ToolProposal qualification.
Keep the ordinary interpreter registry, selection and prompt unchanged.

After admission, the operator can check a resident snapshot without sending
a prompt. Use `CG_MODEL_TOKEN_FILE` and `CG_MODEL_TRUSTED_ORIGIN` for the
existing authenticated service. Supply the approved 64-character manifest
digest of the installed snapshot, excluding its prefix. A weights blob,
source tag and installed snapshot may each have different digests.

```sh
"$profile" probe-qwen 8091 qwen3-1.7b-coding-solver-v1 "$EXPECTED_SHA256"
```

The check uses the authenticated invoke route with a two-field observation
request. It neither warms a cold model nor changes the active profile.
The CPU supervisor also checks the runtime, template, variant, reported
parameter size, quantization and context against admitted pins. For example,
the source tag may identify variant `1.7b` while the loaded model reports
parameter size `2.0b`. Record these separately. A GPU allocation, multiple
resident models or lost residency prevents use of the CPU path. Use the
existing bounded invocation transport for proposals. The output contract ID
is `patch-v1` and the payload schema is `patch/v1`.

### Reproduce the offline CPU check

Use native Linux with Bubblewrap, the service's Python dependencies and
an existing Qwen3 1.7B Ollama model directory. Provide a trusted Ollama
installation root containing `bin/ollama` and `lib`. Supply the independently
approved source manifest SHA-256 for the local tag.

```sh
cargo build --locked --offline -p gateway-daemon --bin cg-solver-profile
python3 -IB tests/local-model/qualify_solver_cpu.py \
  --models "$OLLAMA_MODELS" --ollama-home "$OLLAMA_HOME" \
  --manifest-sha256 "$EXPECTED_SOURCE_SHA256"
```

The [test](../tests/local-model/qualify_solver_cpu.py) mounts only the
selected manifest and its verified layers from the model store. It uses
a disposable registry and a fresh credential inside a network namespace
with only loopback. It checks the reference suite, correct and incorrect
snapshot pins and an authenticated synthetic patch. The fixture fixes the
expected hashes and leaves the replacement text to the model. The test
does not edit a checkout or activate an operator profile.

## Check a local Codex executable

On Linux x86-64 use a trusted installation of Codex with a SHA-256 pin
from the operator. The offline probe requires Bubblewrap, a system binary
owned by root, immutable parent paths for ordinary users and the system
libraries under `/usr/lib/x86_64-linux-gnu`.

```sh
"$profile" probe-codex /snap/codex/current/bin/codex "$EXPECTED_SHA256"
```

The probe runs only `--version` in a fresh PID and network namespace.
It has no credentials, project checkout or inherited hooks. The output
`provider_and_model_unverified` leaves dispatch blocked. A CLI install
alone supplies no evidence about the provider or actual model.

## Session upgrades and recovery

The first successful reservation binds the session step to one solver
journal in the same PostgreSQL transaction. Changing the checkout base
cannot start a second budget. Both reservation and patch release check
the binding. The original journal remains available for readback.

Before upgrading, stop all older writers and retain a consistent backup
of the session and solver journals. Use matching builds of the coordinator,
`cg-local` and `cg-mcp`. Older readers can reject the new session field.
A session created before this change has no trustworthy step mapping.
The new host still supports ordinary session operations and history reads,
but denies new solver reservations and patch claims for that session.
Historical solver keys cannot reconstruct the mapping on their own.

If a binding or ledger is missing, keep dispatch disabled for the affected
work until the evidence and any uncertain effects have been reconciled.
Do not reset the session, delete a ledger or populate an empty mapping to
bypass this check. On rollback stop dispatch and preserve both journals.
Do not mix writer versions or downgrade writers against updated journals.

## Host contract and recovery

The [session host](../crates/gateway-daemon/src/solver_profiles/host.rs)
requires an existing fenced session, a worktree digest, current limits,
a trusted runtime and, for inference, a qualified registry. The worktree
digest is the content digest of the absolute canonical UTF-8 repository
root. Bind the base to the content digest of the lowercase Git commit ID.
The [selection contract](../crates/gateway-application/src/model_routing/solver.rs)
takes one of the following objects per task.

```json
{"schema":"solver-selection/v1","mode":"auto","preview":true}
```

```json
{"schema":"solver-selection/v1","mode":"manual","candidate_id":"local","preview":false}
```

Preview invokes the CG-26 resolver without preparing or reserving an
attempt. Execution requires fresh compilation and an acknowledged durable
reservation. The runtime must check the actual identity under the resource
claim and revalidate consent immediately before release. It may permit
fallback only for a rejected proposal or confirmed out-of-memory failure with proof
of no effect. An unclassified model failure or missing attestation stops the task. A successful
route indicates a proposal. Development verification is a separate step.

The [Linux patch adapter](../crates/gateway-daemon/src/solver_profiles/patch.rs)
accepts replacements for existing files in an exclusively held checkout.
It validates the exact paths, base and content hashes before writing.
Multiple file changes are not atomic. A crash may leave a partial edit.
Keep the checkout and journal for inspection. A reserved attempt, a pending
write or a pending readback blocks another delivery. Do not retry by
creating a different base, clearing the ledger or rotating the session.
Use the [session recovery rules](issue-276-acceptance.md) and obtain a new
admission after reconciliation. Automatic recovery of uncertain workspace
edits is not available.

The [local Qwen transport](../crates/gateway-daemon/src/solver_profiles/qwen.rs)
requires the admitted loopback model service, a supervisor that observes
the loaded artifact and capacity, and exact token accounting for the final
rendered payload. It accepts a single approved source path and no tools.
A generic Ollama health check cannot supply those observations.

The [operator projection](../crates/gateway-daemon/src/local_sessions/solver_evidence.rs)
joins retained attempts to an independently admitted forensic timeline.
A positive lesson additionally requires the corresponding Git readback,
a fresh independent development verification and current signed curation.
Use the [offline learning report](learning-report.md) for paired summaries.
