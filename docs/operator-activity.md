# Operator API v1 — retained session activity

The [activity handler](../crates/gateway-daemon/src/operator/activity.rs)
covers the connector policy decisions retained for one session under
[#378](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/378).
An allowed decision cannot establish dispatch, completion or external effect.
An empty result means no matching decision was retained in the selected window.

## Access

Route the following raw target to `operator::activity::handle` under the
[operator HTTPS and cookie contract](operator-api.md). The same host, origin,
header, no-store and stable error rules apply. This handler installs no
listener, identity provider, policy grant or audit sink. Keep the route
disabled until these deployment bindings exist.

```text
GET /operator/v1/scopes/{scope}/sessions/{session}/activity/{window}/{status}
```

Use the connector API scope syntax. A session is a 1–128 byte ASCII token
beginning with a letter or digit and continuing with letters, digits or
`._:-`. Select `1h`, `24h` or `7d` and `all`, `allowed` or `denied`.
No query string, wildcard, export or cursor is supported.

On each request, the deployment authenticates the full session owner
and resolves current policy and session revision for the selected target.
The handler requires the single INSPECT capability
`operator.session.activity.read`, eligible process, CG-09 allowance and
current session disclosure permission. The store verifies scope, exact
owner including client owner, session and revision against the validated
live or indexed archived journal. The optional `X-CG-Expected-Revision`
checks the current session revision. Audit append alone does not advance it.
The independent `audit_activity_read` sink must record the outcome even
on refusal. Audit failure suppresses all results with 503.

## Response

```json
{
  "source": "session_policy_audit",
  "revision": "42",
  "observed_at": 1780000000,
  "expires_at": 1780000015,
  "partial": false,
  "events": [
    {
      "recorded_at_ms": 1779999999100,
      "revision": "40",
      "operation": "observation",
      "stage": "pre_effect",
      "decision": "denied"
    }
  ]
}
```

The window starts inclusively at `(observed_at - window_seconds) * 1000`
and ends at the exact sample in milliseconds. Unix seconds truncate the
sample, so an event can be up to 999 milliseconds beyond `observed_at * 1000`.
The sample expires after 15 seconds measured from `observed_at`.
Preserve descending journal order even when clocks disagree. The first
50 matching entries are returned. Only additional matching entries set
`partial`. Retention limits apply even to a response with `partial: false`.

Event revision is the claim revision, at most the current session revision.
Both are canonical unsigned decimal strings. Operation is `observation`
or `effect`, stage is `authorize` or `pre_effect`, and the evaluated
outcome is `allowed` or `denied`. No arguments, reports, actor names,
receipts or arbitrary diagnostics are projected. Discard old results on
scope or session change, refusal or failed refresh. Cross-component search
and separately authorized evidence drill-down remain outside this read
under [ADR-032](adr/ADR-032-operator-interface.md).
