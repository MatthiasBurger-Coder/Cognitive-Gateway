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
