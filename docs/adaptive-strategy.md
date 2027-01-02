# Adaptive strategy selection for a compiled step

[#662](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/662)
extends [StrategySession](../crates/gateway-application/src/reasoning_strategy.rs)
for one step already authorized by the existing process and policy checks.
The [host policy](../crates/gateway-application/src/reasoning_strategy/adaptive.rs)
provides the current policy revision, task class, privacy ceiling, cost unit
and conservative requirements per approved CG-20C strategy. This is a trusted
application input. No client command accepts these facts.

1. Call `plan_adaptive` for a deterministic preview against the current
   session usage. The assessment must be sufficient with no conflicting
   findings or missing evidence and provenance. Missing estimates, task
   mismatch, privacy violations and insufficient remaining resources remove
   options. The adapter still has to support the selected mechanism.
2. The [CG-20C contract](../crates/gateway-domain/src/reasoning_strategy.rs)
   selects the preferred strategy or its one declared compatible fallback.
   The plan reports contract version, policy revision, prior usage, primary
   eligibility and the contract's fallback reason. No eligible choice stops
   before dispatch.
3. For an admitted step, `attempt_adaptive` evaluates the current inputs
   again. It passes the same compiled step, output contract and verification
   requirements to the existing adapter. The same session charges the
   iteration and the adapter's measured usage, including on failure.
   Estimates are preflight checks. The host retains responsibility for
   enforcing real limits and aggregate reservations.

This opt-in path does not choose providers, approve procedures or use
historical outcomes to promote a strategy. CG-26 and the existing procedure
and reflex gates remain responsible. A qualified historical policy source,
live host integration and the independent comparison in the
[inventory](proactive-inventory.md) remain open.

Focused tests cover replay, preferred strategy removal, incompatible and
over-budget choices, preservation of the compiled context and exhaustion
across ordinary and adaptive attempts.
