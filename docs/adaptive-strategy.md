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

## Paired outcomes

The opt-in [ranked path](../crates/gateway-application/src/reasoning_strategy/history.rs)
compares only the contract's preferred strategy and its declared fallback.
`plan_ranked` consults history only when both qualify now. `attempt_ranked`
also checks the compiled scope and repeats the selection before dispatch.
The host supplies the exact current situation fingerprint, runtime, clock
and minimum matched case count. CG-21 [inspection](../crates/gateway-application/src/experience_patterns.rs)
revalidates governed memory and independent execution traces. The bound is
64 records and at most 32 pairs. Each case must have exactly one observed
outcome per strategy. Duplicate traces or digests invalidate the comparison.

The fallback wins only with more successes on those same cases. A tie,
expired record, incomplete cohort or failed attribution leaves the preferred
choice intact and returns a comparison status. This is a per-attempt decision.
It does not change policy or promote future choices.

The **trace owner** must implement `StrategyTraceSource` against independent,
versioned execution records, provide the complete approved cohort and bind
each case to its actual strategy, task, policy, output and verification
contract. CG-21 memory alone lacks these bindings. Only tests provide this
adapter today. The **policy owner** must approve the cohort, runtime,
minimum sample and current matching criteria before enabling this path.

## Approved procedures

The [CG-25 engine](../crates/gateway-application/src/reflex.rs) offers
`preview` for a read-only nomination. It checks the active registry, exact
fingerprint, current observations, blockers, cohort and remaining reflex
limits. The returned procedure version carries no execution authority.
Only `run` performs current Process and Policy checks, reservations and
verification. A new blocker after preview can still stop execution.

The **session owner** still needs to integrate the choice between these
paths with current scope, consent and shared reservations. Preview cannot
charge an attempt or establish permission to fall through after a failed
reflex. CG-26 retains provider selection. Live host integration and the
independent comparison in the [inventory](proactive-inventory.md) remain open.

Focused tests cover replay, preferred strategy removal, incompatible and
over-budget choices, preservation of the compiled context and exhaustion
across ordinary and adaptive attempts.

## Comparing one nominated procedure

For one already compiled step, `StrategySession::compare_reflex` returns the
current adaptive strategy plan together with an explicitly nominated active
procedure version. A trusted host supplies the cohort, procedure digest and
remaining reflex limits. The comparison caps iterations at the remaining
session iterations. Resource units and model costs remain distinct.

The engine reads one situation, checks both scopes and blockers before
registry access, and requires one declared step. The procedure must match
the compiled process, capability, policy, observations and current compilation.
A missing match, different version or failed check returns an error without a
fallback plan. No reservation, dispatch or budget charge occurs. The host must
recheck permissions, consent and shared budget before any subsequent action.
