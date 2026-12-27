# 9. Architecture Decisions

Architecture decisions are recorded as ADRs under [`../adr/`](../adr/).

Current decisions:

- ADR-001 — Rust Core and Python Cognitive Services
- ADR-002 — Repository Documentation as Technical Source of Truth
- ADR-003 — Git Authority, RAG Knowledge, MCP Capabilities
- ADR-004 — Deterministic Resolution Before Probabilistic Retrieval
- ADR-005 — Execution Runtime Independence
- ADR-006 — Operating Mode and Execution Profile Are Independent
- ADR-007 — Execution Context IR as Integration Contract
- [ADR-008 — Hexagonal Architecture and Ports & Adapters](../adr/ADR-008-hexagonal-architecture.md)
- [ADR-009 — Git Definition Authority and Runtime State Persistence](../adr/ADR-009-git-definition-authority-runtime-state-persistence.md)
- [ADR-010 — Request-Scoped Project Context and Retrieval Provenance](../adr/ADR-010-request-scoped-project-context-and-retrieval-provenance.md)
- [ADR-011 — Modular Retrieval Plane](../adr/ADR-011-modular-retrieval-plane.md)
- [ADR-012 — Governed Memory Eligibility](../adr/ADR-012-governed-memory-eligibility.md)
- [ADR-013 — Bounded Retrieval Sufficiency](../adr/ADR-013-bounded-retrieval-sufficiency.md)
- [ADR-014 — Versioned Evaluation and Learning Export](../adr/ADR-014-versioned-evaluation-and-learning-export.md)
- [ADR-015 — SemanticTaskIR as the Natural-Language Semantic Boundary](../adr/ADR-015-semantic-task-ir-boundary.md)
- [ADR-016 — Separate Inbound Client MCP from Outbound Connector MCP](../adr/ADR-016-mcp-inbound-outbound-boundaries.md)
- [ADR-017 — Replaceable and Qualified Local Model Runtime](../adr/ADR-017-replaceable-qualified-local-model-runtime.md)
- [ADR-018 — Governed, Immutable Learned Procedures](../adr/ADR-018-governed-learned-procedures.md)

- [ADR-019 — Governed Offline Model Learning](../adr/ADR-019-governed-offline-model-learning.md)
- [ADR-020 — Codex Local Trust Boundary and No-Key Contract](../adr/ADR-020-codex-local-trust-no-key-contract.md)

- [ADR-021 — Shared Structured-Session Ownership (Proposed)](../adr/ADR-021-shared-structured-session-ownership.md)

- [ADR-022 — Outbound Connector Core and Adapter Ownership](../adr/ADR-022-outbound-connector-ownership.md)
- [ADR-028 — Production ingress and semantic-to-session handoff](../adr/ADR-028-semantic-to-session.md)

ADRs are append-only records of architectural intent. If a decision changes, a new ADR supersedes the old one rather than silently rewriting history.

## Proposed acceptance testing architecture

- [ADR-031 — Trace requirements to executable acceptance tests](../adr/ADR-031-acceptance-tests.md)
  proposes a test-only Rust Cucumber runner and evidence mapping for
  [quality requirement 10.4](10-quality-requirements.md#104-testability).

## ADR-015 implementation refinement (2026-10-17)

[ADR-015](../adr/ADR-015-semantic-task-ir-boundary.md) remains the semantic boundary
decision. CGSL 1.0 chooses strict JSON and a closed 20-construct registry, while
SemanticTaskIR retains the existing typed domain model and canonical encoding.
The offline frontend returns shapes; application hosts admit reference truth and
completeness. These choices are specified in the [language contract](../cgsl-language-v1.md)
and [implementer guide](../cgsl-implementer-guide.md), with portable conformance
vectors. No new process DSL, authority model or competing Prompt IR is introduced.
