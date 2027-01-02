# ADR-030 — Keep artifact proposals outside execution authority

**Accepted on 2027-01-02 by the maintainer for session reflection (R1).**
The [reconciliation and trial](../epic-14-reconciliation.md) document the
original proposal in [#450](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/450).

## Session reflection decision

For [#451](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/451),
the maintainer approved the design reviewed at `01bacbf`. On eligible session
completion, the coordinator may use deterministic local rules to derive a
scoped learning proposal from verified outcomes, with zero model calls.
Stage the proposal for independent review or record a reason for no change.
For example, a verified failure can support a proposal linked to its evidence.
A delivery acknowledgement alone cannot establish that the operation succeeded.

This keeps evidence collection repeatable and prevents the proposing session
from authorizing its own change. Keep the session response and v1 catalog,
process and runtime contracts unchanged. Each proposal still requires
independent approval before activation. The [remaining decisions](../epic-14-session-reflection.md#decisions-requiring-named-owners)
govern integration. This decision enables no production feature by itself.

## Decision

Keep CG as the evaluator and authority boundary. Retain the current artifact
when evidence is insufficient. Select no optimizer dependency and add no runtime
contract in #450. A constant abstention is a useful control but cannot discover
anything. Making Hermes mandatory would introduce a second skill store, Python
and provider configuration without measured benefit. Existing offline training
ports assume model datasets and models. Forcing skill edits through them would
hide artifact identity and review requirements.

Use [ADR-018](ADR-018-governed-learned-procedures.md) for procedures and
[ADR-019](ADR-019-governed-offline-model-learning.md) for offline model work.
Keep runtime and process v1 unchanged. No migration or new built-in discovery
path. If #453 demonstrates a missing representation, introduce only an immutable
draft in the Rust domain. If #454 needs interchangeable generators, define one
outbound application port with the following semantics.

- The application binds a request to one authorized scope, artifact kind and
  target, baseline revision and digest, sanitized training references, validation
  feedback, policy and consent versions, operation ID, seed, provider profile,
  allowed edit surface and remaining budget. Only the host resolves credentials.
- The generator returns no change with reason, a typed failure, or bounded draft
  bytes and usage. The application validates shape, size, graph and capability
  subset, computes the digest, and records parent, immutable version, source
  snapshots, validation receipts, generator/config identity and trace. Deduplicate
  retries by scoped operation and input digest. Reject conflicting retries.
  No result contains approval. Keep evaluation and approval records separate,
  bound to the exact draft and baseline.
- Dependencies point from the daemon composition root to the optional adapter
  and application, from adapter to application ports, and from application to
  domain. No reverse imports. A sandboxed Python process may implement generation
  behind the adapter. It receives neither a writable checkout nor access to the
  registry, session store, evaluator, holdout or promotion interface. Disable it
  by omitting the binding. Unavailable generation retains the baseline.

## Evidence and risk controls

1. Recheck source eligibility, identity, scope, retention, consent, freshness
   and revocation before export, use and release. Treat retrieved text as data.
   Minimize payloads, prohibit secrets and cross-scope caches, deny unapproved
   egress and invalidate derived drafts on withdrawal. Apply owner deletion
   policy to payloads and caches. Keep only permitted audit metadata.
2. An independent verifier freezes baseline, cases, executable oracles, protected
   checks, split digests, seed, environment, trial count and thresholds before
   search. Split by source lineage to avoid near-duplicate leakage. Tune on
   training, select on validation, then evaluate the locked finalist once on
   private holdout. Never feed holdout examples or feedback back into search.
   Retire exposed sets. Model judges can advise only.
3. Charge generation, evaluation, retries and fallback to one cumulative
   attempt, time, token and cost ledger. Reserve before dispatch, reconcile
   actual usage and stop on unknown spend or exhaustion. Fence stale workers
   and reconcile uncertain effects before retry. Report paired quality delta,
   sample size, uncertainty, critical false positives, rollback result, latency,
   tokens, calls and spend by profile. Require positive gain above a preregistered
   margin with adequate evidence, zero critical false positives and no protected
   regression. Missing, stale, leaked or inconclusive evidence retains baseline.
4. Only independent reviewers can authorize a matching change. Procedures use
   existing promotion, canary and rollback. Built-in skills, agents, workflows,
   policies and code remain Git-owned. Require reviewed Git changes, registry
   validation where applicable and release checks for catalog, prompt and code
   changes. Recheck Process, Policy and current consent at execution. On failed
   canary restore the prior approved version, or revert through reviewed Git,
   verify restoration and preserve the decision trail.
5. For code, admit specific targets and diff paths in a disposable isolated
   worker. Reject edits to tests, evaluators, permissions, policies, approvals,
   isolation, dependency access or budgets. Mount independent tests outside
   candidate control. No credentials, default network, production writes,
   self-merge or automatic deployment. Require cleanup evidence. Each subsequent
   generation needs a verified predecessor and remaining authority and budget.
   Allow at most two separately authorized generations for #459. Stop earlier
   on denial or failure.

Reconsider the port only after the [trial prerequisites](../epic-14-reconciliation.md#comparison)
are met. This decision grants no release or RC-01 expansion.
