# ADR-033 — Keep operational observations outside the decision path

Proposed for [#383](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/383).
The [source inventory](../observability-inventory.md) records the baseline
and filters. This decision adds no event, sink, default or dependency.

## Placement

Retain `gateway_application::observation::ObservabilityPort`. The current
port accepts typed events with a local sequence, context, operation and
optional terminal outcome. The daemon owns the concrete queue, formatting,
clock, transport and sink. Extend at the existing boundary, first with a
recording test double. Keep policy, process, registry and domain free of
tracing infrastructure. Observe their application call sites.

No new crate is warranted. A shared logging crate would either depend on
the application event or duplicate it. A global subscriber in the core
would expose arbitrary fields and complicate parallel tests. A daemon
adapter can later bridge approved events to tracing without introducing
either dependency. Keep the existing stdio contract on every client.

## Ownership and failure rules

1. The application owns the vocabulary. Add bounded stable operation and
   outcome codes under #384–#385. Validate untrusted values before queueing.
   Never forward a raw error, request, provider body, argument, credential,
   path, opaque ID or arbitrary Debug representation. Use reviewed opaque
   references only under their scope and disclosure rules. Apply #307 as
   additional protection. Pattern scanning cannot classify every secret.
2. The admitted host owns correlation. An assignment binding can group
   attempts. An unbound request still has local context. Never join two
   projects on an external request ID or infer a principal from a trace.
   Carry parent and attempt across async handoffs explicitly. Test retries
   and two interleaved clients with identical caller-supplied IDs.
3. Keep transport delivery, the handler's return and independently verified
   effects separate. A returned result can contain a denial. Accepted
   delivery can precede a failed effect. A timeout followed by a late
   success must not overwrite an unknown delivery. Only the session owner
   reconciles the claim. Observations cannot satisfy consent, promote
   learning, substitute for required audit or alter result classification.
4. On controlled completion finish each span once. On unwinding record
   panic without inspecting its payload. A dropped unfinished span is
   unknown. Cancellation, timeout, validation and rejection retain their
   separate meanings. Process abort may leave a start without a terminal
   event. Report a gap after restart rather than reconstructing success.
5. Admission and filtering precede diagnostics. Saturation, serialization
   errors, mirror loss and shutdown must be bounded and counted. Never
   retry an effect to recover telemetry. Preserve mandatory owner failures
   even when optional diagnostics are disabled.

## Guard contract (#384)

The application exposes `OperationTrace<P>` and `OperationGuard<P>` at the
existing port. A default trace has no sink. The host checks admission and
supplies the monotonic clock. Zero identifiers or attempts and malformed
binding digests disable observation. An absent binding means an unbound
local observation. A valid digest shape grants no access. Each child
inherits its parent's request and uses a distinct sequence number.
Finishing consumes the guard. Dropping it unfinished records unknown or
panic without inspecting the panic payload. The daemon still classifies
responses and owns queue loss. The port and clock must never block or panic.
The existing event layout and mandatory evidence paths are unchanged.

Run `cargo test -p gateway-application --lib observation::guard` and
`cargo test -p gateway-daemon --lib local_mcp::method_log` for the
recording port, nested spans, loss and daemon classification.

## Asynchronous completion (#388)

Use `observe_result` only when the owner distinguishes a normal return
from an error with no finer classification. It returns the original
result. It never formats either variant. A future dropped before polling
has not entered the operation. After a pending poll, dropping the future
records unknown because an effect may already be in flight. Only an owner
with explicit cancellation evidence may finish with cancelled. The MCP
adapter retains its existing policy, timeout and transport distinctions.

An instrumentation macro with `skip_all` could omit arguments but would
still need explicit mapping for errors, cancellation, lost acknowledgements
and sensitive return values. Keep the explicit guard and avoid a new macro
dependency. Use the guard suite above to verify pending drop, both result
variants, controlled cancellation and panic. No runtime catches unwinding
to recover telemetry.

## Local MCP correlation (#386)

The [runtime](../../crates/gateway-daemon/src/local_mcp/runtime.rs) issues
one counter value for a delivery and its response correlation string.
Overload replies retain the existing busy suffix with a new counter.
Neither JSON-RPC IDs, request metadata nor caller correlation fields
select the method trace. Tool calls need the exact launcher scope for
method observation even when rejected as busy. This check affects
observation only. The application still owns request admission.

The [sink](../../crates/gateway-daemon/src/local_mcp/method_log.rs) checks
the entire host context including the issued request. The worker carries
the delivery parent explicitly. A retry gets a fresh request while the
same admitted assignment and client keep the same binding and attempt.
An independently enrolled new CI attempt changes the binding. Unbound
requests have no durable grouping. Session, task and execution IDs remain
with their existing owners. No raw owner IDs or new wire fields are added.

The [synthetic test](../../crates/gateway-daemon/src/local_mcp/correlation_tests.rs)
interleaves two projects with identical client inputs and reopens a
truncated set of observations through the forensic projection. A complete
retry cannot complete an earlier delivery. The synthetic input tests
grouping only. Real process recovery and reconciliation of session effects
require separate owner evidence under #392 and #395.

Run `cargo test --offline -p gateway-daemon --lib local_mcp::` for this
slice. Preserve the existing coverage and installed protocol gates.

## MCP operating targets for qualification (#393)

The trusted launcher selects legacy, JSON or console diagnostics independently
of optional method tracing. With `--method-log stderr`, the additional option
`--method-sample-every N` selects whole eligible requests whose host sequence
is divisible by N (1 through 65535). Omission selects all eligible requests.
Reject sampling with an assignment or private mirror. Sampled exclusions do
not count as lost events. Count failed enqueue, drain and write attempts per
server without request, binding or tenant labels. Never sample owner records.

Proposed acceptance targets for the native Linux 100-ping control in
`tests/scripts/qualify_mcp_trace.py` follow. Operations approval is pending.

- Preserve all 103 normalized replies for each valid launch, including a
  blocked stderr. No raw canary may reach a sink.
- Keep the method queue at 512 records per server with nonblocking submission.
  An undrained burst of 1024 method records must count 512 drops. Allow at
  most 50 ms for the final acknowledgment before abandoning the wait.
- Require complete method pairs on healthy stderr and mirror runs. Compare
  p95 ping latency with the same binary and tracing disabled. Investigate
  values above twice the baseline plus 100 microseconds. Record child CPU
  and peak resident memory before closing the input stream in every run.

## Migration and rollback

| Sequence | Owner and exit evidence |
|---|---|
| #384 → #385 → #389 | Application and security reviewers freeze the typed envelope, safe diagnostic map and disclosure rules. A fake port accepts the positive fixture and excludes canaries in every denied path. |
| #387 → #388 | Daemon adapter preserves stdout protocol, explicit opt-in, queue bounds and panic semantics. Compare original and candidate exit code and reply with disabled, saturated and failed sinks. |
| #386 and #390 | Runtime carries correlation across workers. Audit owner verifies unchanged signed records and provenance under telemetry loss. Never infer joined facts from a matching timestamp. |
| #391 → #392 | Migrate MCP, connector, model, session and worker boundaries in small steps. Exercise cancellation, retry, late completion and restart after ambiguous delivery. |
| #393 and #394 | Operations measures CPU, memory, queue loss and latency against a pinned disabled control. Security tests leakage across scopes, stderr and private storage. Both gate release. |
| #395 → #396 → #397 | QA replays installed end-to-end outcomes against owner records, adds static dependency and output guards, then hands off migration, rollback and #322 evidence. |

Roll back each daemon adapter independently by restoring the previous
binary and configuration. Stop the optional sink and retain protected
records under their original retention policy. Do not truncate journals,
change the policy engine or reinterpret old evidence. Require a separate
compatibility review for any change visible on the wire.
