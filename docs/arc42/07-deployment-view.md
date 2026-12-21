# 7. Deployment View

## 7.1 v0.1

v0.1 is a local developer-side deployment.

```mermaid
flowchart TB
    HOST[Developer Workstation]
    HOST --> CG[Cognitive Gateway CLI / Core<br/>Rust]
    HOST --> REPO[Project Repository]
    HOST --> CFG[Local Request Configuration<br/>and Runtime Context]
```

No external AI service is required for deterministic validation and resolution.

## 7.2 Planned daemon deployment

```mermaid
flowchart TB
    HOST[Developer Workstation / Host]
    HOST --> CLIENTS[Clients]
    CLIENTS --> CLI[CLI / IDE / CI]
    CLIENTS --> CODEX[Codex<br/>planned EPIC-04]
    HOST --> CG[Cognitive Gateway Daemon<br/>Rust]
    CG --> CORE[Registry / Process / Policy]
    CG --> PLAN[Planning / Context Compiler]
    CG --> RET[Retrieval / Evidence Ports]
    CG --> INF[Local Inference Port]
    CG --> MCP[MCP Connector Client / Runtime<br/>planned EPIC-07]
    HOST --> MODEL[Optional Local Model Runtime<br/>separate container/process]
    MODEL --> PROFILE[Qualified Model Profile]
    MODEL --> VOL[Persistent Model Volume]
    MODEL --> HW[CPU Baseline / Optional GPU]
    HOST --> COG[Optional Cognitive Services]
    COG --> EMB[Embeddings]
    COG --> RAG[Retrieval]
    COG --> GRAPH[Graph / Index Services]
    MCP --> EXT[External MCP Servers]
    EXT --> GH[GitHub]
    EXT --> CJ[Confluence / Jira]
    EXT --> FW[Filesystem / Web]
    EXT --> CUSTOM[Custom Enterprise Services]
```

## 7.3 Model deployment

Local cognitive models run behind a stable provider-neutral port and may be
hosted in a separate container/process. CG-27.01 requires an independently
upgradable model service with persistent artifacts, health/readiness,
CPU-only baseline operation, optional GPU acceleration, explicit model profile
and qualification/rollback lifecycle.

Qwen3-8B quantized is a reference profile only. Replacing it with a compatible
future model must not require changes to authoritative Gateway domain contracts.
The daemon launches system curl directly with a cleared environment for
local inference. Host tokens, curlrc, proxy variables and TLS debug settings
could otherwise disclose prompts or redirect traffic. The child receives
request and transport configuration on stdin. The daemon discards stderr
and reports typed errors without provider text. This boundary assumes a
trusted OS installation and operator-controlled endpoint and trust roots.
See [transport isolation](../local-model-runtime.md#local-inference-transport-decision-hard-04).

The daemon admits a bounded number of local inference calls per process.
It supervises curl, caps encoded responses and limits gzip expansion before
deserializing proposals. The application maps transport failures to unavailable
attempts and rejects invalid output. See the [limits and threat model](../local-model-runtime.md#response-limits-and-threat-model-hard-05).

## 7.4 Portability

The target is a local cross-platform developer tool. Packaging should favor a self-contained Rust binary for the control plane, with optional separately installable cognitive services.

## 7.5 MCP deployment boundary

[ADR-023](../adr/ADR-023-local-file-trust.md) places ownership and permission
checks in the daemon filesystem adapter. Initial admission, current session
checks and connector reconnects validate opened handles before reading.
The Linux project-facts tools enforce the same private file policy when
preparing and checking candidate admissions.

EPIC-07 MCP servers are external dependencies. Their credentials, process
lifecycle and transport configuration remain outside the deterministic core.
A connector may run locally, in another container or remotely as allowed by the
selected MCP transport and security profile. Connector admission is explicit
and scope-isolated.

The CG-27.01 reference deployment, provider-neutral port and qualification lifecycle
are implemented; see [the operator guide](../local-model-runtime.md).
EPIC-05.11 supplies optional interpretation proposal adapters at component level;
complete hosted interpretation and model invocation remain separate integration work.
