# Codex local setup and operator runbook — EPIC-04.09 #244

For the containerized Windows workflow see the [Docker Compose runbook](desktop.md).

Historical evidence and removed review documents are linked to their archived Git
revision. They are not current acceptance evidence. Generate fresh reports in an
output directory or retain them as CI artifacts.


Current full-parent acceptance is governed by [EPIC-04 acceptance](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/epic-04-acceptance.md).
Shared structured services and installed-client lifecycle proof are delivered;
older evidence below retains its historical scope. Fresh full reconciliation
determines the current parent acceptance state.

This guide builds and verifies the private Codex → CG stdio connection from a
clean checkout. CG requires no OpenAI API key, Codex token, model service,
PostgreSQL instance or network listener for this path. Codex manages its own
authentication and inference. Direct OpenAI API integrations use separate provider
credentials and outbound adapters; they are not an admission fallback.

## File ownership and permissions

Use the service account to install admission JSON, connector profiles and
PostgreSQL connection files. Use a new directory with mode `0700` and files
with mode `0600` (`0400` for read-only deployments). Setup creates these
private defaults even with a permissive umask. Keep every ancestor owned by
root or the service account and remove group and other write access. A
root-owned sticky directory such as `/tmp` can contain a private directory.
Never place the file directly in the shared directory.

For an existing deployment, inspect the path with `namei -l` on Linux. If
ownership or provenance is uncertain, reinstall from verified sources under
the service account. Rotate exposed credentials. Avoid symlinks, parent
traversal and Linux 9P mounts, including WSL Windows drives. In rootless
containers check `id -u` and `stat -c '%u %a'` inside the container. Provision
files for the mapped UID and bind them read-only. Recheck with `cg-local --check`
and the original launch arguments. A rejected connector profile reports
`CredentialUnavailable` without disclosing its contents.

## Build and bootstrap

Prerequisites: current stable Rust/Cargo supporting the workspace's Rust 2024
edition and a POSIX environment providing `env -i` (Linux, macOS or WSL).
Python 3.11+ is only required for the separate smoke-test checker.
Native Windows setup and admission fail closed pending handle-based ACL support.
In WSL use native Linux storage for setup, even for a checkout on a Windows drive.
Run these commands at the checkout root:

```sh
cargo build -p gateway-daemon --bin cg-mcp --bin cg-local --locked
./target/debug/cg-local --setup \
  --repository "$PWD" --output "$HOME/.config/cognitive-gateway/codex-local-example" \
  --client-name codex --client-version 1.0
python3 tests/scripts/check-codex-local.py --setup "$HOME/.config/cognitive-gateway/codex-local-example"
```

The `codex / 1.0` pair is a reproducible synthetic fixture identity, **not a
qualified installed Codex version**. Bootstrap succeeds with a JSON object whose
`status` is `ready`, `canonical_scope` is `canonical-example`, and protocol is
`2025-11-25`. The second command ends with:

```text
Codex local smoke passed: protocol 2025-11-25, 13 tools, admitted scope, CLI/MCP results identical, no provider environment
```

The Rust infrastructure adapter `cg-local --setup` creates a new private directory containing `admission.json`,
`request.json`, `launch.json` and `config.toml`; it never edits your Codex settings
or overwrites an existing directory. Choose a new output directory when rerunning.
The admitted resource is explicitly PUBLIC synthetic smoke evidence, derived from
the checked-in [example request](../examples/codex-local/situation.inspect.request.json).
It does not scan or admit checkout files. The
[empty admission example](../examples/codex-local/admission.example.json) shows
the configuration shape without admitting content. If using `CARGO_TARGET_DIR`
or installed binaries, pass `--bin-dir /absolute/path/to/bin` to `cg-local --setup` and the smoke checker.
Neither command installs dependencies or builds binaries implicitly.

## Configure the actual client

Identify the installed client with `codex --version`. Pin the exact name and
version it sends in MCP `initialize.clientInfo`; the displayed CLI version alone
does not establish that wire pair. Verify it in a controlled, non-sensitive client
qualification session. There is no wildcard, guessed version or silent downgrade.
The installed `codex-cli 0.162.1` has been exercised with wire identity
`codex-mcp-client / 0.162.1` and MCP `2025-06-18`. This result applies to
inspection, the optional canonical host and the registered v2 context-artifact
shared sessions; see the separately retained lifecycle evidence. Re-run the
[installed-client qualification](codex-installed-client-qualification.md) for your candidate and client version.

Generate a new setup using that verified pair, then copy its server table into
`~/.codex/config.toml` or a trusted project's `.codex/config.toml`. Merge the table
with existing settings instead of replacing the file. A checked-in
[configuration template](../examples/codex-local/config.example.toml) is also
available. The generated table follows
[official Codex MCP configuration](https://developers.openai.com/codex/mcp/):

```toml
[mcp_servers.cognitive_gateway]
command = "/usr/bin/env"
args = ["-i", "/absolute/path/to/cg-mcp",
  "--client-name", "codex-mcp-client", "--client-version", "VERIFIED_WIRE_VERSION",
  "--principal", "operator", "--workspace", "workspace-example",
  "--project", "project-example", "--binding", "binding-example",
  "--admission", "/absolute/path/to/admission.json",
  "--cwd", "/absolute/path/to/project",
  "--repository", "/absolute/path/to/project",
  "--session", "codex-session-example"]
env_vars = []
startup_timeout_sec = 10
tool_timeout_sec = 35
enabled_tools = ["cg_situation_inspect_v1", "cg_situation_assess_v1"]
```

Bootstrap uses the local absolute `env` path. Its `-i` clears inherited variables
before CG starts; `env_vars = []` alone is not an environment-clearing guarantee.
Keep credentials out of the table, admission, request and CG environment. Absolute
binary and admission paths avoid dependence on Codex's PATH or cwd. Protect the
executables and admission/configuration files against unauthorized edits.

Run `codex mcp list` to verify registration, then restart the Codex session to
initialize the server. Registration alone does not prove a successful handshake.
Use tool discovery and read `cg://runtime/health` to confirm protocol readiness;
invoke `cg_situation_inspect_v1` with the generated `request.json` envelope to
verify application access. Codex starts CG as a child process; do not start a
separate daemon or send shell output onto its protocol stdout.

## CLI fallback and effective scope

`cg-local` accepts the same ten launch options as an admitted `cg-mcp` connection.
Use the generated launch array to avoid manually changing scope or identity:

```sh
python3 - <<'PY'
import json, subprocess
from pathlib import Path
setup = Path.home() / '.config/cognitive-gateway/codex-local-example'
launch = json.loads((setup / 'launch.json').read_text())
binary = str(Path('target/debug/cg-local').resolve())
subprocess.run([binary, '--check'] + launch, env={}, check=True)
subprocess.run([binary, '--operation', 'situation.inspect', '--request',
                str(setup / 'request.json')] + launch, env={}, check=True)
PY
```

`--check` revalidates the admission file and reports effective workspace, project,
binding, canonical CG scope, principal, client session, mapping revision, expected
client pair, schema/protocol versions and default limits. It prints no repository
path, resource contents or credential values. `ready` means local admission
passed; it does not claim a live Codex handshake or permission for every operation.
The version field is the server's supported version, not a negotiated CLI protocol.

`--operation OP --request FILE` reads one bounded, duplicate-key-free JSON
envelope and returns the canonical facade response as JSON. One-shot canonical
operations use frozen v1 envelopes; the explicitly enabled shared-session path
uses separate v2 envelopes. The successful smoke
response has `status: "ok"`, `operation: "situation.inspect"`, the admitted scope,
PUBLIC source provenance and a scope trace in `explainability`. Exit codes:
0 success/check, 1 canonical facade failure, 2 setup/input failure. Diagnostics are
fixed text on stderr; rejected arguments and documents are never echoed.
`cg-local --help` documents all options. File input/output is limited to under
1 MiB and dispatch receives a 30-second cooperative application deadline.
This immutable local host provides no external dispatch; it does not qualify
hard preemption of arbitrary injected hosts or blocked CLI output pipes.

Both paths construct `CodexFacade::with_binding` through the same `admit_local`
function. Validation, sensitivity, references, scope, provenance, policy and
canonical use cases are shared. CLI fallback grants no extra authority and makes
no automatic retries. The default immutable admission enables situation
inspect/assess and scoped resource reads. Optional [canonical admission](codex-canonical-host.md)
also enables resolve/explain/context through existing application services.
Explicit [shared-session admission](shared-session-implementation.md) adds the
six separate v2 start/inspect/clarify/approve/continue/cancel tools to the frozen
thirteen-tool catalog (nineteen tools total). Frozen v1 session operations keep
their unsupported behavior. Shared sessions support only the registered verified
context-artifact goal; other capabilities return `CG_UNSUPPORTED_CAPABILITY`.
Trusted [consent issuance](shared-session-implementation.md) remains a separate
operator authority path; discovery and client approval cannot grant CG authority.
The CLI operation interface accepts corresponding canonical/v2 tool operations;
resource reads remain available through MCP. The unrelated `cg` declarative CLI is not this
fallback and does not establish Codex admission.

## Workspace scoping

For another project, create a separate operator directory and explicitly update
its mapping: absolute repository root, distinct workspace/project/canonical scope,
principal, session, binding and revision. Update the launch options and request
scope to match. Sibling repositories can use distinct mappings; nesting or
duplicating roots makes admission ambiguous and is rejected. `--cwd` may identify
an existing subdirectory inside exactly one admitted canonical root. Relative
paths, symlink escapes, mismatched repositories and foreign sessions fail closed.
There is no ambient current-directory or most-recent-project fallback.

Binding/session IDs are local opaque identifiers, not Codex account credentials.
For a fresh connection, provision a new binding/session in trusted admission and
launch/request configuration. Reconnecting never restarts durable tasks. Changing
resource content requires its exact canonical JSON SHA-256 digest and classified
provenance to be updated; do not admit real sensitive content merely to make a
smoke test pass. See [scope isolation](codex-scope-isolation.md) and
[secret isolation](codex-secret-isolation.md).

## Compatibility and troubleshooting

| Layer | Supported contract |
| --- | --- |
| Transport | Private newline-delimited JSON-RPC 2.0 stdio; stdout protocol only |
| MCP | Explicit `2025-11-25` or `2025-06-18`; initialize then `notifications/initialized`; other versions fail closed |
| Application envelopes/resources | Frozen v1 canonical contracts; separate `schema_version: "2.0"` shared-session contracts when explicitly enabled |
| Admission file | Integer `schema_version: 1`; strict fields and unique scope mapping |
| Client | Exact trusted name/version pair must match initialize claims; installed-client qualification #295 |
| Discovery | 13 frozen v1 tools; six additional v2 session tools when enabled (19 total); discovery grants no authority |

| Symptom | Diagnostic/action |
| --- | --- |
| Bootstrap fails | `CG_BOOTSTRAP_FAILED`: build both binaries, supply an existing repository and new output directory; use `--bin-dir` for a custom target |
| Credential environment rejected | `CG_CREDENTIAL_ENV_DENIED` in CLI or fixed MCP credential diagnostic: run via `env -i`; do not dump environment values |
| Invalid MCP launch binding | Run `cg-local --check` with the same launch array; check required unique flags, admission JSON and matching identities |
| Unsupported admission schema | `CG_UNSUPPORTED_VERSION`: use admission version 1; do not downgrade a foreign configuration |
| Scope denied | `CG_SCOPE_DENIED`: verify explicit roots, unique mapping, canonical scope and matching workspace/project/binding/principal/session |
| Invalid configuration/request | `CG_INVALID_INPUT`: check strict fields, bounded JSON, duplicate keys, operation and frozen request shape |
| Client/protocol initialization rejection | Check exact wire identity and MCP version; restart with a newly admitted connection after correction |
| Resource stale/unavailable | Check revision/digest/provenance in trusted admission; unavailable/foreign/SECRET resources deliberately share sanitized errors |
| Unsupported capability | Check trusted canonical/session admission; the shipped shared host supports the registered verified context-artifact task. Other intents and semantic/model/connector paths remain unsupported |
| Policy/sensitivity/consent/evidence denial | Preserve the canonical denial; correct trusted authority or disclosure classification, never change client claims to bypass it |
| Timeout/cancellation/lost response | Do not retry mutations; consult durable session state and reconcile uncertain dispatch through shared services |
| Transport closes | Check bounded frames, deadlines and credential-free sanitized stderr; keep stdout free of banners and shell diagnostics |

`cg-mcp --diagnostics` prints default runtime limits to stderr without admission.
For MCP calls, retain generated correlation IDs and typed failure classes from
sanitized stderr, not raw payloads or auth stores. Runtime health reports counters
and bounds without paths or resource contents. Optional `--runtime-limits FILE`
belongs to MCP and is documented in [runtime operation](codex-runtime.md);
CLI checks report its own defaults rather than claiming to inspect that file.

## Architecture and verification

```mermaid
flowchart LR
  C[Codex owns authentication and inference] --> E[Trusted launcher: empty environment]
  E --> M[cg-mcp private stdio adapter]
  O[Operator / headless smoke] --> L[cg-local CLI]
  M --> A[Shared workspace admission]
  L --> A
  A --> F[Canonical application facade]
  F --> P[Current CG policy and sensitivity gates]
  P --> S[Existing canonical services / immutable local host]
```

Regression commands from the checkout root:

```sh
cargo test -p gateway-daemon --test codex_local_cli --test codex_isolation --test local_mcp --locked
cargo test -p gateway-application --test codex_facade --locked
python3 -m unittest discover -s tests/codex-local
python3 tests/scripts/check-local-mcp-protocol.py
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
bash tests/scripts/check-architecture.sh
```

The smoke checker exchanges frames one at a time before closing stdin, verifies
initialization, 13-tool discovery, successful admitted inspection and exact
CLI/MCP canonical response equality in empty environments. It uses no Codex
account or provider. Automated tests cover setup diagnostics, foreign scope,
policy and classification denial, credential/duplicate input rejection and
bootstrap configuration. Setup uses the existing Rust admission validator; Python is
only needed for the separate smoke test. This evidence establishes local reproducibility; it
does not claim live Codex qualification, which is provided separately by #295.

| #244 acceptance criterion | Evidence |
| --- | --- |
| Clean setup needs no OpenAI key in CG | Bootstrap/check subprocesses use empty environments; no provider dependencies or calls |
| MCP and CLI share the canonical facade | Shared `admit_local`, `CodexFacade::with_binding`, exact response parity smoke |
| Reproducible smoke tests | Build/bootstrap/check commands above and headless CLI/MCP protocol exchange |
| Actionable non-sensitive diagnostics | Fixed CLI/bootstrap/check codes; malformed input, credentials and foreign scope regression tests |
| Example configuration has no secrets | Empty admission and TOML templates; PUBLIC synthetic sample; inherited fake key never enters artifacts |
| Effective workspace/protocol visible | `cg-local --check` reports the bound identities and supported protocol/schema versions |

Prior EPIC-04.09 verification on 2026-10-10: workspace tests passed 780 tests with three existing
optional tests ignored. Formatting, workspace Clippy, architecture guard and 17
architecture tests, 11 contract tests, independent 13-tool MCP conformance and
operator bootstrap/parity tests passed. All 13 files in the local MCP coverage
gate exceed 95%; `cg-local` measured 96.46% and shared workspace admission 97.54%.
Local reports are `target/epic-04-09-workspace-tests.log`,
`target/epic-04-09-clippy.log` and `target/epic-04-09-coverage.json`. The release
manifest now includes the operator tests and CLI in the existing coverage gate.
This verification does not claim execution of the separate full release gate.
