# ADR-026 - Retire the workflow stub

Proposed for [HARD-14](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/320) on 2026-12-21.

## Context

CG-05 registry work moved into CG-04. At `f10df53`, `gateway-workflow`
exported only a unit struct, `WorkflowEngine`, with Debug and Default.
It never used its domain dependency. Only the daemon declared the crate
and no Rust source consumed the type.

## Decision

Remove the crate and the daemon dependency. Keep the existing process APIs.

- `gateway_process::ProcessRegistry` registers process definitions.
  `ProcessApplication` exposes inspection, simulation and event application.
  Transition evaluation and lifecycle control stay in the same crate.
- `gateway-cgsl` parses and compiles task meaning offline. Its output grants
  no execution authority. [ADR-015](ADR-015-semantic-task-ir-boundary.md)
  keeps semantic interpretation separate from process control.
- `gateway-application` orchestrates use cases through ports. The daemon
  wires adapters. Neither needs a second process registry.

## Consequences

Downstream users of the removed 0.1.0 package must drop the dependency
and marker import. There is no equivalent marker or automatic conversion.
Use the process APIs above for actual process operations. No runtime
capability, authorization path, persisted format or CLI command changes.

A placeholder would advertise an unavailable engine. A forwarding crate
would add a public surface without a caller. Revisit a separate crate only
if a distinct responsibility and consumer emerge outside these boundaries.
