# ADR-029 — Compose deployment for a trusted checkout

Proposed for [#565](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/565).
The existing [stdio trust boundary](ADR-020-codex-local-trust-no-key-contract.md)
and [model qualification](ADR-017-replaceable-qualified-local-model-runtime.md) apply.

## Context

The local Codex hooks invoke Bash, Git and Python, and the previous Pi profile
launches a WSL executable. The pilot observed timeouts and connection failures.
Their common cause is unknown. A single container per hook would put creation,
Git publication and validation of every inspection profile in the five-second
tool budget. Running a Compose controller inside Pi would expose the daemon.

## Decision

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

## Consequences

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
