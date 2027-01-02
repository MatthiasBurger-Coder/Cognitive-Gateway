# Runtime events, decisions and evidence

[#390](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/390)
applies [ADR-033](adr/ADR-033-observability.md) to one connector operation.
Three owners can describe the same request. Each has a different question.

| Question | Owner and output | Consumer boundary |
| --- | --- | --- |
| Did the handler return? | The host supplies [request context](../crates/gateway-application/src/observation.rs). The [guard](../crates/gateway-application/src/observation/guard.rs) emits typed start and terminal events. | The optional sink may lose events. A failed operation or ERROR display creates no security decision. A returned handler can carry a denial. |
| Was dispatch allowed? | [CG-09 connector admission](../crates/gateway-application/src/connector_policy.rs) evaluates current trusted facts and calls the required decision sink. | A storage failure blocks admission even when the evaluated policy allowed dispatch. A successful decision records permission at that boundary. It cannot prove delivery. |
| What was observed? | [Connector normalization](../crates/gateway-daemon/src/mcp_client/normalization.rs) binds qualified acquisition metadata and CG-06 provenance to the [connector result](../crates/gateway-application/src/connector_results.rs). | Acknowledgement can carry records but cannot produce a state batch or context fragments. A separately admitted read can supply scoped evidence references. The session owner still checks the exact action and decides completion. |

Use the host-issued instance, request, attempt and span for local event
correlation. Treat an absent assignment binding as local only. Require a
fresh scope and disclosure check at each owner before following a reference.
Keep provider correlation strings, target names, object IDs, consent
receipts, audit reports, evidence contents and raw archival pointers out
of runtime events. Even a reference-only context fragment carries protected
metadata. No automatic join or new export field is introduced here.

After an acknowledged mutation, retain its original request at the owner.
The independent read requires a different execution and correlation, the
same target and task, and a link to the original mutation. A mismatched
scope or reused correlation fails validation. The
[snapshot pair tests](../crates/gateway-application/tests/complete_scoped_snapshots.rs)
exercise exact effect matching, freshness and project ownership beyond
the result boundary. A log or audit entry cannot settle an uncertain
effect or justify replay.

## Reproduction on native Linux

Run from the checkout root with the locked dependencies available.

```sh
git rev-parse HEAD
cargo test --offline -p gateway-application --test connector_policy
cargo test --offline -p gateway-application --test complete_scoped_snapshots a_complete_after_requires_independent_evidence_for_the_exact_effect
```

The [contract cases](../crates/gateway-application/tests/support/observation_ownership.rs)
use a bounded recording port, the [decision fixture](../crates/gateway-application/tests/connector_policy.rs)
and [native observation records](../crates/gateway-application/tests/support/complete_scoped_snapshot_fixture.rs).
Synthetic canaries exercise omission from serialized events. They do
not qualify a general secret detector. Record revision, commands and
results alongside [#322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322)
qualification. These local contracts do not exercise installed persistence,
provider I/O or live recovery.
