# Offline strategy replay · #665

The evaluation owner freezes one approved cohort for one scope, runtime
and situation. Retain the [curated snapshot](../crates/gateway-application/src/evaluation.rs)
and independently retain its digest, the reasoning contract, current
`plan_adaptive` result, minimum pair count and case map. Each case names
two distinct memory IDs in primary and fallback order. Use the same
task, policy revision, evidence, adapter capabilities and session usage
throughout. Keep these records within their authorized scope.

[StrategySession::replay_ranking](../crates/gateway-application/src/reasoning_strategy/history.rs)
checks the frozen static choice, previews the paired rule and recomputes
the static choice on the same session. The last choice must equal the
first. Both strategies must remain eligible. The method revalidates the
snapshot before reading history and before returning. It requires the
exact eligibility references for all verified records, including revisions,
source digests and trace IDs. A mixed cohort, hidden outcome, missing arm,
unverified trace, changed attribution or revoked item prevents comparison.
The existing limit is 64 records, at most 32 pairs.

Compare `static/v1` with `paired-success/v1` using the success counts and
pair denominator. A tie keeps the primary. The independent trace owner
may supply measured cost in the policy unit, latency in milliseconds and
recurrence for each execution. Preserve missing values as unknown. These
measurements supplement the comparison and do not determine the rank.
Keep the returned observations with the case map and source revision.

The [component fixture](../crates/gateway-application/tests/support/cg30.rs)
exercises a changed ranking and restoration, missing evidence, missing
rows, swapped arms, a changed minimum, a stale policy and withdrawal.
Run `cargo test --locked -p gateway-application --test context_application pinned_ranking_replay`.
This verifies an offline choice on synthetic records. Runtime integration,
independent production measurements, promotion approval and deployment
rollback remain with their existing owners. No session attempt, policy
update or persistent ranking change occurs during replay.
