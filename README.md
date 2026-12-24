# Cognitive Gateway

[![Watch the Cognitive Gateway trailer in English (41 seconds)](media/preview.jpg)](https://cdn.jsdelivr.net/gh/MatthiasBurger-Coder/Cognitive-Gateway@8fdc051b3286cfb52d7e87b3c6964a5ef27e0482/media/cognitive-gateway.mp4)

Cognitive Gateway is a local, model-independent **AI Context & Agent Control Plane** between clients such as IDEs, CLI tools and CI/CD systems and one or more execution runtimes such as Codex, PraisonAI, local LLMs or cloud models.

The gateway is not another agent framework and not merely a RAG system. Its responsibility is to determine which workflows, agents, skills, policies, knowledge and capabilities are relevant and allowed for a task, then compile a minimal execution context for the selected runtime.

> **Authority defines the boundaries. State describes the situation. Cognitive routing determines what is needed. Retrieval supplies knowledge. MCP/tools supply capabilities. The execution runtime acts inside those boundaries.**

## Architecture

The deterministic Rust core follows **Hexagonal Architecture / Ports & Adapters**. Dependencies point inward toward domain and application abstractions. RAG, MCP/tool integrations and execution runtimes attach through ports and remain replaceable adapters.

Cargo workspace:

```text
crates/
├── gateway-domain/
├── gateway-catalog-fs/
├── gateway-cgsl/
├── gateway-application/
├── gateway-process/
├── gateway-registry/
├── gateway-policy/
├── gateway-context/
└── gateway-daemon/
```

See [the shell entry-point catalog](docs/shell-entry-points.md) for responsibilities,
arguments, prerequisites and side effects.

## Installation on Linux

The workspace tracks [the latest stable Rust release](docs/rc1.md#rust-compiler-contract-hard-18-381).
Run `rustup update stable` to refresh the compiler selected by this checkout.
With Rust and Cargo installed, run the installer from the repository root:

```bash
./install/linux-cli.sh
export PATH="$HOME/.cargo/bin:$PATH"
cg --help
cg-registry --help
```

The script installs `cg` and `cg-registry` from this checkout. By default,
it uses `CARGO_INSTALL_ROOT`, `CARGO_HOME`, or `$HOME/.cargo` as the install
root, in that order. The executables are placed in the root's `bin` directory.
The `PATH` command above applies to the `$HOME/.cargo` default.
For a custom location, run `./install/linux-cli.sh --root /absolute/path`
and add `/absolute/path/bin` to `PATH`. Rerunning the script updates both CLIs
to the current checkout. The script can also be called from another directory
by its absolute path.

Use `./install/linux-cli.sh --with-sessions` to install `cg-local` and
`cg-mcp` as well. See the [session operator guide](docs/session-operations.md)
for the supported Linux and WSL 2 container setup.

### Optional PostgreSQL service

Installation and service startup are separate operations. To start PostgreSQL
with persistent storage, use:

```bash
./operations/postgres/start.sh
```

The first start creates a private
`~/.config/cognitive-gateway/postgres.env` with a random password. Compose
stores database files in a named Docker volume, which survives container
recreation and `./operations/postgres/compose.sh down`. The service
listens on `127.0.0.1:55432` by default. See
[`docs/postgres-compose.md`](docs/postgres-compose.md) for configuration,
Nexus image override, checks and backup instructions.

The CG-22 PostgreSQL adapters persist governed memory and verified-execution
references; `./tests/scripts/test-postgres.sh` exercises restart-safe revalidation
against this service. `cg patterns --scope <project-scope> --json` inspects the
stored experience. Verified outcomes are written through the Rust adapter.
See the adapter boundary in
[`docs/experience-patterns.md`](docs/experience-patterns.md).

### Run the registry CLI

To install only the read-only `cg-registry` CLI manually, run from the repository root:

```bash
cargo build --workspace
cargo install --path crates/gateway-daemon --bin cg-registry --locked --force
```

Cargo installs binaries into `$HOME/.cargo/bin`. Rustup normally adds that
directory to `PATH`; if it is not already present, add it for the current
shell before verifying the installation:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
command -v cg-registry
cg-registry --help
```

Run the installed CLI from the repository root so the default `catalog`
directory is found. Use `--catalog <dir>` when running it elsewhere:

```bash
cg-registry agent list
cg-registry agent show system-architect
cg-registry skill list
cg-registry skill show architecture-hexagonal
cg-registry skill graph architecture-hexagonal
cg-registry capability list
cg-registry capability show architecture.dependency-analysis
cg-registry capability resolve architecture.dependency-analysis
```

The same commands can be run without installation through Cargo with
`cargo run --bin cg-registry -- <command>`, but the installation flow above
makes `cg-registry` directly resolvable from the shell.

For ordinary development follow the [project lifecycle](docs/engineering/project-lifecycle.md)
and its [verification and delivery rules](docs/engineering/project-lifecycle.md#verification-and-delivery).
Explicit inspections end at the current-turn hook boundary.

## Build and quality

Run the complete declarative v0.1 gate from the repository root:

```bash
python3 tests/scripts/quality-gate.py
```

Requires Bash, Python 3.11+, Git, Rust with `rustfmt`, `clippy` and
`llvm-tools-preview`, and `cargo-llvm-cov`. The command runs every workspace
and architecture test, the CLI installation/replay checks and all established
95% coverage gates. It retains logs, coverage reports, external-project proof
and a machine-readable summary under `target/release-evidence/`.

[Quality gates and the release checklist](docs/declarative-quality-gates.md)
describe evidence review and focused commands. The `Rust Quality` GitHub
Actions workflow runs the same command and uploads evidence on success or
failure. Markdown-only pushes and pull requests skip this workflow; manual
`workflow_dispatch` runs remain available. A green gate qualifies the tested revision for release review.

## Documentation

The technical architecture is maintained in the repository as the canonical source of truth.

**Start with [`docs/current-architecture-state.md`](docs/current-architecture-state.md)** for the dated implemented-vs-planned status map. It distinguishes implemented CGSL components and local model services from pending host/runtime and MCP connector integration.

Canonical entry points:

- [`docs/arc42/`](docs/arc42/) — arc42 architecture documentation
- [`docs/README.md`](docs/README.md) — complete technical documentation index
- [`docs/current-architecture-state.md`](docs/current-architecture-state.md) — current implementation/plan status matrix
- [CGSL implementer guide](docs/cgsl-implementer-guide.md) — normative language/task specifications, compiler stages, reference examples, migration and conformance
- [`docs/semantic-language-and-interpretation.md`](docs/semantic-language-and-interpretation.md) — implemented semantic components and remaining runtime boundaries
- [Interpretation Context](docs/interpretation-context.md) — request-scoped contract, resolution precedence, conflict and lifecycle specification (#181); deterministic resolver implemented, host integration separate
- [Ambiguity, conflict and knowledge-gap contracts](docs/semantic-resolution-contracts.md) — EPIC-05.04 domain types, stable diagnostics and mandatory compilation blockers.
- [`docs/codex-local-integration.md`](docs/codex-local-integration.md) — Codex -> CG local no-key MCP trust contract
- [Codex local setup and operator runbook](docs/codex-local-setup.md) — bootstrap, secret-free configuration, CLI fallback and reproducible smoke tests (#244).
- [Local Cognitive Gateway project facts](docs/local-project-facts.md) — reproduce the Git evidence and read it through the default Pi profile (#439).
- [`docs/codex-scope-isolation.md`](docs/codex-scope-isolation.md) — explicit workspace/session admission, provenance and isolation (#240)
- [`docs/codex-secret-isolation.md`](docs/codex-secret-isolation.md) — no-key credential admission, sensitive-data disclosure and fixed diagnostics (#241)
- [`docs/local-mcp-server.md`](docs/local-mcp-server.md) — implemented stdio MCP lifecycle/discovery and injectable application facade
- [Connector admission and lifecycle](docs/connector-scope-lifecycle-v1.md) — explicit project/session/request allowlist, runtime revocation and deterministic rebuild (#232).
- [`docs/mcp-connector-runtime.md`](docs/mcp-connector-runtime.md) — CG -> external MCP architecture and [implemented protocol runtime](docs/mcp-client-runtime.md), [deterministic mapping](docs/connector-mapping-v1.md), [canonical normalization](docs/connector-result-v1.md) and [credential isolation boundary](docs/connector-credentials-v1.md); policy and live provider integration remain pending
- [`docs/local-model-runtime.md`](docs/local-model-runtime.md) — optional containerized local model service, CPU qualification and model lifecycle
- [`docs/offline-learning.md`](docs/offline-learning.md) — CG-28 governed signals, offline dataset/training interfaces and model release/rollback.
- [`docs/learned-procedures.md`](docs/learned-procedures.md) — implemented CG-21 learning-domain foundation
- [`docs/procedure-evaluation.md`](docs/procedure-evaluation.md) — CG-23 validation, replay, simulation and evaluation evidence
- [`docs/procedure-promotion.md`](docs/procedure-promotion.md) — CG-24 registry, promotion, bounded canary, supersession and rollback
- [`docs/adr/`](docs/adr/) — Architecture Decision Records
- [`docs/registry-inspection-cli.md`](docs/registry-inspection-cli.md) — `cg-registry` installation and inspection commands
- [`docs/process-application-api.md`](docs/process-application-api.md) — Rust process application ports, simulation and explainability
- [`docs/declarative-planning.md`](docs/declarative-planning.md) — CG-07 declarative planning IR and capability requirements
- [`docs/plan-graph.md`](docs/plan-graph.md) — CG-07.06 Plan DAG, deterministic order and verification semantics
- [`docs/deterministic-planner.md`](docs/deterministic-planner.md) — CG-07.07 deterministic rule-based planner and fail-closed diagnostics
- [`docs/plan-validation.md`](docs/plan-validation.md) — CG-07.08 plan validation, canonical serialization and explainability
- [`docs/planning-application.md`](docs/planning-application.md) — CG-07.09 declarative planning application APIs and snapshot boundaries
- [`docs/planning-end-to-end.md`](docs/planning-end-to-end.md) — CG-07.10 end-to-end planning acceptance proof and boundary matrix

The GitHub Wiki is intended for simplified end-user documentation, tutorials and usage guidance. If Wiki content and repository architecture documentation ever conflict, the repository documentation is authoritative.

## Current product direction

- Rust for the deterministic gateway core and long-running daemon
- optional cognitive services behind stable ports; local SLM/LxM inference is available as a separately deployable, replaceable reference service with CPU baseline and explicit model qualification
- Kotlin only if a dedicated IntelliJ integration becomes necessary
- deterministic workflow/agent/skill resolution before probabilistic retrieval
- Git as source of truth
- RAG as knowledge retrieval, not authority
- consuming-project configuration as request-scoped application input, never
  as catalog membership or execution authority
- MCP/tool adapters as controlled capabilities; EPIC-07 defines the external connector/plugin runtime while EPIC-04 separately defines Codex as an inbound local client
- execution runtimes remain replaceable
- CGSL/SemanticTaskIR is the formal boundary from natural language into deterministic task semantics; the [IR v1 contract](docs/semantic-task-ir-v1.md), offline compiler and application handoff components are implemented; complete hosted runtime integration remains partial
- learned procedures are governed, immutable/versioned artifacts and never create policy authority

See [`docs/current-architecture-state.md`](docs/current-architecture-state.md) for the authoritative dated status and the relevant Epic/issue anchors.

### Policy authorization (CG-09)

The deterministic Policy Engine evaluates resolved plan steps against canonical
capability contracts, governance, explicit authorization, consent and evidence.
It preserves Inspect/Mutate separation and feeds decisions into Process Engine
gates. See [Policy Engine](docs/policy-engine.md) for the API and trust boundary.

### Context compilation (CG-10)

The [Context Compiler](docs/context-compiler.md) assembles one authorized plan
step into a typed semantic context and the existing ExecutionContextIR. It
preserves source/trust metadata, minimizes selected context and keeps original
input separate from gateway-generated material.

## Declarative CLI

Use `cg assess`, `cg plan`, `cg resolve`, `cg explain` and `cg compile` to drive
the deterministic application APIs with structured external context. The
Linux installation script above installs `cg`; a manual alternative is
`cargo install --path crates/gateway-daemon --bin cg --locked`.
See the [CLI contracts and runnable walkthrough](docs/declarative-cli.md).

The [CG-12 external project proof](docs/declarative-end-to-end.md) carries
architecture and coverage evidence through planning, resolution, authorization
and compilation, with an exportable CLI replay.

## Closed-loop execution (CG-14)

The [closed-loop application API](docs/closed-loop-execution.md) dispatches
authorized steps through a replaceable runtime port, reassesses observed
evidence, and continues or replans within explicit iteration and retry limits.

The optional local model service can be started with `operations/local-model/service.sh start`;
see [the operator guide](docs/local-model-runtime.md) for installation, qualification,
promotion, rollback and the independent Gateway container.

EPIC-07.05 #228 implements [canonical connector result normalization](docs/connector-result-v1.md),
with CG-06 lineage, scope/quality propagation, acknowledgement/read-back separation
and reference-only context adapters. Application port revision 2 requires manifest
and inventory regeneration. Production credentials/policy and live effects remain
separate qualification work.

The optional [GitHub MCP reference connector](docs/github-reference-connector.md)
provides repository-bound reads through the existing scoped connector runtime.
Build `cg-github-mcp` and export its pinned manifest/mappings with `describe`.
