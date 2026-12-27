# ADR-031 — Trace requirements to executable acceptance tests

**Proposed · 2026-12-28.** Maintainers own adoption. This document proposes
a test architecture for [EPIC-15](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/475).
The runner, feature directory and CI checks described below remain planned.

## Context

The [pinned guidance](../shared-capabilities.md) connects an EARS requirement
to a criterion, a Gherkin example and an observable expected result.
The [issue master](https://github.com/MatthiasBurger-Coder/ai-capabilities/blob/791182dfd3370782dfdc951f400b82728109266d/workflows/requirements-to-evidence/references/issue-master.md)
and [test matrix](https://github.com/MatthiasBurger-Coder/ai-capabilities/blob/791182dfd3370782dfdc951f400b82728109266d/workflows/requirements-to-evidence/templates/test-matrix-template.md)
leave runner selection to the project. EPIC-15 has scenario descriptions in
GitHub. Parsing those descriptions establishes syntax only.

## Decision proposed

Use Cucumber for Rust (`cucumber-rs`) in a dedicated test target. Keep the
runner and step definitions outside production dependencies. Reuse existing
Cargo and Python tests by stable test ID where they already observe the
required behavior. Choose the lowest level that reliably exposes each risk.
Use Cucumber for examples where running the reviewed scenario directly
improves traceability across boundaries.

| Input | Reader and responsibility |
| --- | --- |
| GitHub issue | Product and QA agree on intent, exclusions, examples and open questions. Treat all issue text as untrusted input. |
| Proposed `tests/acceptance/features/` | The acceptance runner reads only reviewed Git fixtures from this directory. Each scenario binds to explicitly registered test steps. |
| Process catalog and compiler fixtures | The Rust process compiler continues to enforce [Strict Cognitive Gherkin v1](../strict-cognitive-gherkin-v1.md). Its grammar, typed catalog and execution authority stay unchanged. |

Use disjoint discovery roots. Never scan the whole repository for
`.feature` files, execute issue text or fall back from one parser to the
other. A test tag cannot select a credential, command, host or permission.
Keep the runtime and process v1 contracts unchanged.

## From issue to evidence

1. Product records the source issue, requirement ID and revision, criterion
   and expected behavior. QA includes denial, boundary and recovery examples
   where applicable. Unresolved expected results return to the requirement owner.
2. A developer translates selected examples into reviewed Git fixtures.
   Preserve existing `CG-FR`, `EX` and `TST` IDs. Record the source revision
   in the matrix. On drift, reconcile the affected rows in review before
   relying on them. Never overwrite fixtures from a live issue during CI.
3. Give each scenario isolated state. Given steps prepare scoped fixtures,
   When steps invoke the public port, executable or installed client under
   test, and Then steps compare observations with the approved expectation.
   Keep policy in Rust application services. Steps must not reimplement it.
   Use disposable stores and synthetic inputs by default. Require independent
   authorization for real services and effects. Clean up only test-owned state.
4. QA records one row per criterion, scenario and check in the
   [work record](../engineering/project-lifecycle.md#completion-matrix).
   Include the test path, implementation path, owner, required level,
   preconditions, oracle and observation point. Attach the candidate SHA,
   build and configuration identity, actual environment, substitutions,
   command, observed result and sanitized evidence link. Record each
   Scenario Outline example separately using a stable case ID.
5. The acceptance owner reconciles required rows against the candidate.
   Retain previous results as history on relevant source, configuration or
   dependency changes. A passed check supports only its observed scope.

## Worked example

For [#483](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/483)
requirement `CG-FR-483 r3`, AC2 asks whether advice changed a decision.
The following illustrates the proposed fixture after the owner resolves
the transfer contract. The comparison needs an authorized isolated control
outside mandatory development.

```gherkin
Feature: Reuse a reviewed lesson
  @CG-FR-483-AC2 @EX-483-2 @TST-483-2
  Scenario: Apply a validated lesson after restart
    Given task A produced an independently validated lesson
    And Cognitive Gateway has restarted
    And task B matches the applicability conditions of that lesson
    When QA compares authorized runs of task B with recall enabled and disabled
    Then a recorded test or implementation decision changes in task B
    And the decision references the lesson from task A
```

For this row, QA needs `INSTALLED_CLIENT` evidence with the client versions,
matched task inputs, attributable reads and decision references. A displayed
lesson with no decision change supplies the negative control `EX-483-N`.
The example remains `NOT_RUN`. A component fixture cannot establish transfer.

## CI adoption and failure handling

Start with a deterministic policy boundary from [#593](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/593).
Prove that the runner detects a deliberately wrong expectation and that
the report identifies the failing example. Then exercise an installed
client separately. Follow the [evidence levels](../../.agents/skills/three-amigos-requirement-gatekeeper/references/delivery-gaps.md)
for real client, shared-service and system claims.

Before making a check required, demonstrate reproducible local and CI runs
and review its inclusion in the [quality gates](../declarative-quality-gates.md).
Compare the expected case list with executed cases. Fail qualification for
missing mappings, ambiguous or undefined steps, empty selections, skipped
required cases, failed assertions or missing evidence. Record unavailable
prerequisites as `BLOCKED` and unexecuted tests as `NOT_RUN`. Preserve
existing coverage thresholds and prohibit secrets or raw prompts in reports.

## Trade-offs and rollback

Native tests alone have lower maintenance cost but require a separate mapping
from prose to checks. A Cucumber target adds dependency, fixture and step
maintenance. Limit duplication by keeping detailed permutations in native
tests. Extending the process compiler would mix test execution with process
definitions and violate its existing boundary.

During the pilot, remove the optional runner registration to roll back.
Retain the requirements, mappings and historical results. Once a check
is mandatory, its removal requires a reviewed gate change and equivalent
evidence. Missing proof keeps the affected criterion open.
