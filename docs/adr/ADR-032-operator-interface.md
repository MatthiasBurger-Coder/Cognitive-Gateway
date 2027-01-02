# ADR-032 — Operator interface and authority

Proposed for [#372](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/372).
Baseline `afe7f828d8cf2ff5f17541be96709c2f7fe8b248`. Covers design and
qualification criteria. No administrative route is enabled by this decision.

## Deployment and boundaries

Keep the [developer monitor](../epic-20.md) on native Linux for a single
local operator. Reuse its static HTML, CSS and JavaScript conventions, with
no remote assets. Serve a separate administrative origin from a daemon
adapter with a versioned same-origin API. Bind to loopback by default.
Disable remote access until an approved TLS and operator identity deployment
is available. A browser on another device needs that deployment.

```text
Browser ── GET ──> local monitor ──> authorized projections
Browser ── same origin ──> daemon HTTP adapter
                             │ authenticate and resolve current scope
                             ▼
                       application query / command
                         ├─> process readiness + CG-09 policy + consent
                         ├─> registry / service / session read ports
                         └─> authorized session command → admitted adapter
                                  │                        │
                                  ▼                        ▼
                              journal + audit          external effect
                                  │
                            persistence adapters
```

The existing [handler](../../scripts/dashboard.py) checks Host, Origin,
bearer and per-scope grants for GET /v1/scopes and /v1/snapshot/{scope}.
Static assets contain no scoped data. This bearer proves possession for
local reads only. Never exchange it for an operator session. A second web
policy engine would diverge on revocation. Direct database queries would
bypass owner checks and expose private fields.

## Navigation, users and authority

On-call staff start with Overview and follow a failing component to Activity.
Auditors follow an audit reference to the authorized evidence summary.
Maintainers inspect the effective revision before requesting a change.
Personas guide navigation. Only an authenticated principal with the named
operation in the selected scope can use it. These are proposed API checks,
not new grants. Every row requires a fresh scope and policy decision.

| Priority and view | Operation and owner | Required check and current gap |
|---|---|---|
| 1 Overview #375 | Read component, dependency and readiness snapshots from daemon hosts | Health read per component. Local launcher checks do not establish service health. Need timestamps and bounded fan-out. |
| 1 Activity #378 | Filter task, job, event and trace summaries from session journal, worker fabric and #382 | Activity read per task. Developer timeline exists. Need bounded cursor search and safe correlation across components. |
| 1 Audit #378 | Follow an opaque evidence reference to the decision or receipt owner | Separate audit and evidence reads. Never infer effects from delivery logs. Need authorized drill-down. |
| 2 Configuration #376 | Inspect effective settings, version and provenance from configuration owner | Configuration read. Need a typed projection excluding values of secrets and local paths. |
| 2 Registry and policy #376 | Read catalog capabilities, process and current rule explanations from resolver and policy application | Registry read and separate policy read. CLI inspection grants cannot transfer to HTTP. |
| 2 Connectors #377 | Inspect admitted connector state and limits through connector admission | Connector read per binding. Need lifecycle capability advertisement. No provider calls from the browser. |
| 2 Runtime #377 | Read model profiles, capacity and job state through model routing and worker owners | Runtime read per resource. Exclude private invocation inputs. Need scoped status adapter. |
| 3 Changes #379 | Preview a supported setting, connector lifecycle request or job cancellation through the owning application command | Check specific change permission on preview, commit and status. Only offer cancellation where supported. No general write port exists. |

Use persistent scope and revision indicators, keyboard navigation, visible
focus, named landmarks, accessible tables, translated text keys, text plus
icons for state and live announcements for failures. Meet WCAG 2.2 AA.
Check 360 px, tablet, desktop and 200% zoom. Keep focus on refresh and
return it after dialogs. Render loading, authorized empty, partial, denied,
error and retry separately. Show source and observation time. An expired
sample is stale, a missing sample unknown, a failed dependency degraded,
an unreachable source unavailable. Never turn silence into green health.

## API contract and threat model

Under /operator/v1, use GET for authorized collections and opaque details.
Bind cursors to principal, scope, query and revision. Return typed items,
source revision, observed time, expiry and partial status. Derive identity
from a server session. Resolve object ownership even for direct links.
Reject missing identity (401), denied scope (403), malformed input (400),
stale revision (409) and unavailable owners (503) with stable codes only.
Strip names, counts and previous results on scope change, revocation or
failed refresh. Drop late replies from an earlier scope.

For #379 use POST preview, explicit review of redacted changes, then POST
commit. Bind a short-lived single-use preview to identity, scope, target,
digest, revision and operation. Require a current permission check through
[CG-09](../../crates/gateway-application/src/policy_application.rs),
process readiness and any fresh consent or step-up authentication. Persist
the idempotency key and effect claim before dispatch. Same key and input
returns the recorded status. Mismatched input or concurrent change fails
without dispatch. After timeout show unknown and reconcile with the session
owner before retry. Audit denials, conflicts, attempts and final outcomes
separately. Fail closed if required audit storage is unavailable.

| Asset and threat | Control and negative acceptance case |
|---|---|
| Session theft, forged requests or DNS rebinding | Exact host and origin, no permissive CORS, HttpOnly Secure SameSite cookies on TLS, CSRF token for commands, session rotation and expiry. Reject a foreign origin even with a valid cookie. |
| Project leakage through caches, cursors or identifiers | No-store, no browser persistence, current grant on every page. Replay a cursor in another project and revoke access during refresh. Return no rows or counts. |
| Scripts in untrusted diagnostics | Render typed text only, strict CSP, no framing, no raw HTML or remote code. A markup canary remains inert. |
| Secrets in logs, errors or exports | Allowlist metadata before serialization. Exclude credentials, bodies and raw errors. Inject a sentinel and inspect HTTP responses, browser storage and logs. |
| Replay, stale changes or confused deputy | Fixed operation allowlist, no caller-selected executables or paths. Revoke after preview and race two commits. Expect zero revoked effects and at most one accepted effect. |
| Resource exhaustion and unavailable services | Bound page sizes, deadlines, request rates and concurrent refreshes. Simulate a stalled adapter and recover other panels independently. |

## Delivery and rollback

1. #373 owns authentication and contract tests including direct API denial.
2. #374 consumes that contract. Test keyboard, responsive layout and focus
   recovery. #378 requires scoped operational projections from #382. Use
   its read subset to reconcile #628–#633. #375–#377 can follow in parallel
   once their owner ports are available.
3. #379 requires verified command support and audit receipts. Keep unsupported
   operations absent. Exercise revocation, conflict, replay and uncertain
   results through HTTP and the installed browser.
4. #380 packages the local service, documents identity setup and recovery,
   and qualifies least-privilege users, outage and restart on native Linux.
   Roll back by disabling the admin listener, revoking its sessions and
   reconciling outstanding claims. Preserve audit history and CLI access.
