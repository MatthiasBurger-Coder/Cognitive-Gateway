# Operator API v1 — connector host health and limits

[#373](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/373)
implements the first read handler from [ADR-032](adr/ADR-032-operator-interface.md)
in [gateway-daemon](../crates/gateway-daemon/src/operator.rs). It operates
on parsed HTTP fields. No listener, session issuer or production policy
binding is installed. Keep the administrative origin disabled until these
deployment dependencies have been verified. The developer monitor and its
bearer grants stay separate.

## Request

Each GET requires a live operator session and the exact permission for
the requested connector in that scope.

| Route | INSPECT capability | Audit action |
| --- | --- | --- |
| `/operator/v1/scopes/{scope}/connectors/{connector}/health` | `operator.connector.health.read` | `audit_health_read` |
| `/operator/v1/scopes/{scope}/connectors/{connector}/limits` | `operator.connector.limits.read` | `audit_limits_read` |

Both path segments accept 1–128 ASCII letters,
digits, underscores, hyphens and dots, excluding dot and double-dot segments.
Use the raw request target without query parameters or percent encoding.
The scope must also satisfy domain identifier rules.

The dedicated HTTPS listener must supply its configured loopback port,
preserve the Host and Origin fields and require one `X-CG-Operator: 1`
header. Same-origin GET requests can omit Origin. The handler rejects
foreign origins and requires the custom header even when Origin is absent.
Disable CORS. Pass the single `__Host-cg-operator` cookie as the session
handle. Use Secure, HttpOnly, SameSite=Strict and Path=/ with no Domain.
Reject ambiguous headers, duplicate cookies, bodies and transfer encoding
at the HTTP boundary. Bound header sizes, timeouts, rates and concurrency.
Never log credentials or raw targets.

The optional `X-CG-Expected-Revision` header is a canonical unsigned
decimal u64. It identifies the deployed binding revision, independent of
health observations. Check it only after authorization and matching the
host's configured target to the request.

## Health response

A 200 response contains only the following fields.

```json
{
  "source": "mcp_host",
  "revision": "42",
  "observed_at": 1780000000,
  "expires_at": 1780000015,
  "partial": true,
  "state": "unknown"
}
```

Times are Unix seconds for the local host observation. Discard the display
after 15 seconds or on a failed refresh or scope change. This measures the
host's current local resilience state without contacting a provider. It
does not measure provider reachability or the age of a successful call.
Healthy with no recorded success becomes `unknown` with `partial=true`.
Other states are `healthy`, `degraded` and `unavailable`. A disabled host
reports `unavailable` even with no previous calls.

## Effective limits response · #376 and #377

The limits handler checks current target admission through the host's
read-only `admit_target` port before disclosing the revision. A failed
admission returns 403. The host supplies the validated configuration
already used by the session. Each directional frame ceiling is the smaller
of its configured limit and the message ceiling. Durations use integer
nanoseconds so that sub-millisecond settings remain exact.

```json
{
  "source": "mcp_host",
  "revision": "42",
  "observed_at": 1780000000,
  "expires_at": 1780000015,
  "limits": {
    "inbound_frame_bytes": 2048,
    "outbound_frame_bytes": 1024,
    "message_bytes": 2048,
    "inventory_bytes": 8192,
    "items": 17,
    "pages": 3,
    "events_per_request": 19,
    "call_timeout_ns": 5000123,
    "shutdown_ns": 456
  }
}
```

These are example limits. The host applies inventory byte, item and page
bounds and a per-request event limit. A caller deadline can shorten the
call timeout. The shutdown interval bounds individual shutdown waits.
The deployment owner must change the binding revision when replacing
the configuration. Discard samples after 15 seconds, on scope change or
failed refresh. This projection provides no inventory contents, credential
metadata, provider status or lifecycle operations.

## Common response handling

All responses require the returned headers including `Cache-Control: no-store`.
Errors contain only a `code` string.

| HTTP | Code | Condition |
| --- | --- | --- |
| 400 | invalid_request | Unsupported method, invalid path or revision syntax |
| 401 | unauthenticated | Missing, invalid or expired session |
| 403 | denied | Origin, host, required header, scope, permission or binding mismatch |
| 409 | stale_revision | Authorized binding revision changed |
| 503 | unavailable | Required owner, clock or audit unavailable |

## Composition and pending qualification

Implement `Authority` against the deployment session owner and current
application policy. Resolve the principal for each request, enforce
expiry and rotation and return the admitted host with its public revision.
Capture `HealthPolicy` for this principal and target using current trusted
policy authority and the exact resolved step from
[`PolicyApplication::step_input`](../crates/gateway-application/src/policy_application.rs).
Verify the resolution basis against the current scope and revision.
Keep binding and permission valid through the read.

Each handler requires an eligible process and exactly one INSPECT capability
from its route above. It rechecks principal and target
and requires an Allow decision from
[`PolicyEngine`](../crates/gateway-policy/src/lib.rs) before testing the
requested revision or observing the host. Missing approvals, unmet
evidence requirements, blocked processes and unrelated permissions all
produce the same denial. No capability registration or grant ships with
this handler. The catalog and policy owners must admit an appropriate
inspection step before production use.

The existing `HealthPolicy` type carries the resolved policy inputs for
either route. Supply a separate `authorize_limits_read` decision and
`audit_limits_read` implementation to enable limits. The default methods
deny authorization and report unavailable audit, so a health-only authority
returns 503 for limits. Neither permission substitutes for the other.

Audit each decision including denial with a safe
reference and outcome. Treat the requested target as untrusted even on
denial. An audit failure suppresses the response data.

The [contract tests](../crates/gateway-daemon/src/mcp_client/host_tests.rs)
use fixture policy inputs with the real CG-09 engine and MCP host.
Existing task [action bindings](../crates/gateway-application/src/sessions/authority.rs)
identify a run and dispatch. They cannot establish a browser session or
serve as an access audit for reads outside a task. Installed TLS, session
revocation, current policy sourcing, durable audit and browser behavior remain
unqualified. No write operation or preview is supported. Before adding
commands require the CSRF, replay, idempotency, concurrency and audit
controls in ADR-032 and separate #379 qualification.
