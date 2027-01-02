# Operator shell · connector health

The [static shell](../scripts/operator/index.html) consumes the health and
limits [operator v1 reads](operator-api.md) for #374–377. Keep the administrative
origin disabled until the listener, identity, policy and audit owners have
qualified the deployment described in [ADR-032](adr/ADR-032-operator-interface.md).
The shell cannot issue a session or exchange a developer monitor grant.

## Packaging contract

Serve the three files in `scripts/operator` without a build step on the
dedicated HTTPS loopback origin. Map only `/operator/`, `/operator/app.js`
and `/operator/style.css` to the HTML, JavaScript and CSS assets. Disable
directory listing, caching, CORS, target logging and framing. Send correct
MIME types, `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`,
`Referrer-Policy: no-referrer` and this document policy.

```text
default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
```

The deployment owner retains the API's stricter response headers.
Apply the server-side limits and identity checks on every request.
No listener or deployment change ships with these assets.

## Read a component

Enter the scope and connector IDs supplied by the deployment owner.
Submit with Enter. An authorized result exposes keyboard links to the
state and observation table. Refresh checks the exact decimal binding
revision. The shell permits one pending request, spaces manual starts by
at least one second and aborts after four seconds. Cancel with the clear
button. There is no polling or automatic retry.

An expired sample loses its details after at most 15 seconds. Editing
the target, hiding the page, denial or a failed refresh removes prior
results. A partial response means the local host cannot establish a
healthy observation. A missing session or failed read gives no component
status. Only host state is available. Provider reachability, dependencies,
other services, authorized lists, command previews and writes require
separate owner contracts.

## Effective limits

Select **Grenzwerte** for the current host limits. This requests a separate
authorization decision. A health read grants no access to configuration.
The host caps each frame by both its direction and the message limit.
Values are effective byte counts, item counts or nanoseconds. Switching
views clears the previous observation. A missing, extra or out-of-range
field invalidates the response. Registry, policy explanations, model
profiles and lifecycle operations remain outside this view.

## Browser fixture

On native Linux with Node 22+ and Google Chrome run
`node tests/scripts/operator_browser.mjs`. The [test](../tests/scripts/operator_browser.mjs)
uses a disposable profile and a private DevTools pipe. It intercepts
requests before navigation and supplies synthetic responses. It checks
keyboard navigation, focus, layout at mobile, tablet and desktop widths,
CSS zoom, status and expiry, revision refresh, cancellation and safe
errors. It cannot qualify TLS, real sessions, backend enforcement or
full accessibility compliance.
