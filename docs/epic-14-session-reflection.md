# Bounded session reflection · Three Amigos review for #451

**Decision for planning.** Select B below. F1–F3 can start independently.
The integrated feature requires refinement. [The #450 review](epic-14-reconciliation.md#readiness-review)
keeps production acceptance open. The diff from its source revision `c88ce06` to
`b7de52f` contains only the reconciliation and [ADR-030](adr/ADR-030-artifact-evolution.md).
This document records the proposed design at that revision. It grants no
runtime authority or human sign-off.

[Parent #449](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/449)
criterion 2 spans reflection, retrieval and discovery. [#451](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/451)
ends at governed staging. Retrieval (#452), draft generation (#453),
optimization, training, promotion and scheduling remain with their owners.

| Option | User outcome | Ownership, cost and proof |
| --- | --- | --- |
| A · Retain operator actions alone | A user can record a verified connector success manually. | Lowest cost, no migration. Misses automatic completion, failures and corrections. Keep as a regression control. |
| B · Coordinator and existing services | Eligible completion produces a reviewable proposal or a reason for no change. | Adds bounded storage and recovery to the existing host. Exercise actual admission and restart through the shared service. |
| C · Proactive worker | Can revisit cases later. | Requires scheduling, leases and deployment under #446. Does not establish the completion trigger. |

### Decisions requiring named owners

R1 is accepted. R2 through R4 remain open. Record the responsible role,
decision, scope, revision and example evidence for each. Reassess only
affected consumers when a decision changes.

| Reviewer | Decision and status |
| --- | --- |
| R1 · Maintainer | Accepted 2027-01-02 at baseline `01bacbf` under [ADR-030](adr/ADR-030-artifact-evolution.md#session-reflection-decision). Derive proposals locally from verified outcomes with zero model calls. Preserve v1 contracts and require independent approval before activation. |
| R2 · Key user | Review a pending lesson and a no-change example in an authorized, read-only curation view. Neither changes the session response. A lost acknowledgement displays an unresolved write until reconciliation. |
| R3 · Session and learning owners | Confirm the source table, including artifact eligibility. Identify the authorized verdict and approval issuers, immutable lookup, delivery and withdrawal operations. Supply one accepted and one refused fixture per source. |
| R4 · Memory and budget owners | Validate the identity, retention and reservation rules below against concurrent operator actions and restart. Supply the actual limits and accounting authority before enabling the binding. |

## EPIC-12 capability dependencies

Use the [#382](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/382)
owner's contracts and evidence. The following issue numbers identify specific
capabilities. Closing the entire epic is not an entry criterion. All proof
below is pending for #451.

| Owner issues | Needed when | Deliverable and rejection test |
| --- | --- | --- |
| #384, #385, [#389](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/389) | Before any diagnostic output | Reuse the typed port and classified allowlist before serialization. Suppress unsafe events on failure. Reject raw prompts, connector bodies, secrets and arbitrary error text. |
| [#390](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/390) | Evidence selection and admission | Resolve original scoped records. A trace, ACK, ERROR or audit entry alone never proves an outcome. Preserve mandatory audit failures as admission denials. |
| #386, #391, #392 | If instrumenting completion, recovery or a sink | Propagate trusted correlation only. Exercise timeout, cancellation, sink outage and queue saturation. No invented completion or changed session response. |
| [#394](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/394) | Before qualifying exposed outputs | Run synthetic nested, encoded, multiline, Unicode and oversized secrets across enabled and disabled sinks and concurrent tenants. Require zero disclosure, including on errors. |
| [#395](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/395) | For an end-to-end trace claim | Bind actual request, session, policy, cancellation and recovery observations to the candidate. Keep missing upstream traces unqualified. |

The observability owner supplies reusable controls and tests. The #451 owner
proves their use on each exposed boundary. Absence of optional telemetry must
never bypass business checks or mandate a second scanner.

## What counts as evidence

The [coordinator](../crates/gateway-application/src/sessions/coordinator.rs)
can complete a goal before any effect. It can also fail on a deadline or
missing input. Neither observation establishes how an attempted change worked.
The [checkpoint contract](../crates/gateway-application/src/sessions/admission.rs)
reserves final evidence for completion. Preserve that invariant.

| Source | Proposed disposition |
| --- | --- |
| Verified post-effect goal | Reuse the [operator handoff](../crates/gateway-daemon/src/local_sessions/experience.rs) checks on record kind, content digest, receipt contract, owner, scope, session, run, after record and validity. Require the exact committed journal revision. Stage once as pending. |
| Verified failure | Require an authoritative negative goal evaluation bound to the attempted action and observed result. [finish_verified_after](../crates/gateway-application/src/sessions/effect_execution.rs) can store a complete after snapshot and stop without a verdict receipt. An absent positive receipt cannot establish failure. |
| Approved correction | Require an authenticated approval bound to the exact source revision and corrected finding. Preserve the approval reference. Do not infer success or overwrite the original outcome. |
| Verified artifact | Validate the separate [cg.evidence v2 receipt](../crates/gateway-application/src/sessions/verification.rs) against the committed artifact, goal, scope and run. Propose only an artifact lesson. It proves no connector effect. |
| Already satisfied, cancelled, expired, unverified or withdrawn | Return no change. Never turn these cases into successful attempts or count them toward recurrence. |

## Selected handoff for implementation planning

The shipped cg-local and cg-mcp paths enter
[LocalApplication::execute_v2](../crates/gateway-daemon/src/local_sessions.rs#L326)
after workspace admission. It selects a repository and constructs the
coordinator with the local host. Bind the optional application service there.
Keep database access in daemon adapters. No extra client flag, external
model, mutable lesson file or background service is needed.

1. After a successful terminal journal append, use the committed owner,
   scope, session, run and revision to load the evidence. Never trigger on
   inspection, a failed append or an intermediate step. Defer an unknown
   outcome until reconciliation. For later corrections, the approval owner
   must identify an authorized approval event that can submit the committed
   session key and approval ID to the same handoff without reopening the
   session. Scheduling belongs to #446. Use this same application entry point
   for separately authorized recovery by exact terminal key after a crash.
   Verify the retained checkpoint and all digests. Never redispatch the action.
2. Before reading and again before staging, check authority, retention,
   consent, freshness, revocation and remaining cumulative budget. Reject
   missing accounting. Cap reads, attempts and output size. Charge actual
   work across restarts. Use one durable reservation per operation against
   remaining aggregate actions, retries, time, tokens and cost. A late
   approval cannot renew an expired budget. Reserve before work, settle
   actuals once and hold uncertain spend for reconciliation. Emit no prompts,
   raw snapshots or provider output.
3. Return a pending proposal with the scoped journal key, typed lesson
   (successful approach, failed approach or approved correction), exact
   evidence references and digests, validation state, failed attempt references,
   observed cost and recurrence over distinct eligible sessions. A correction
   needs a separately identified approval. Group by the existing scoped
   fingerprint and count each eligible session once within a pinned, bounded
   input window. Preserve the window and contributing references. Report
   truncation explicitly. Never infer zero cost from missing measurements.
   Form the lesson from a verified condition, attempted operation and
   observed result. A correction adds only the approved delta. For example,
   a rejected operation and a later successful retry under a changed
   condition are two observations. They do not prove causation.
4. Bind the admission identity to the scoped journal key and source event.
   Compare the input digest on retry. For an identical replay, revalidate
   before returning the existing result. Reject conflicting content. Never
   recreate forgotten entries. Reconcile a lost write acknowledgement by
   reading the existing admission before retrying. An uncertain write is
   neither a confirmed proposal nor a definitive no-change. Resolve it
   before exposing an outcome. Never retry under a new key.
5. Keep [memory admission and curation](../crates/gateway-application/src/memory.rs)
   separate. A pending candidate cannot enter
   [pattern inspection](../crates/gateway-application/src/experience_patterns.rs)
   as verified experience. [admit_signal](../crates/gateway-application/src/offline_learning.rs)
   requires validated memory, trusted evidence and exactly one success or
   failure even with a human correction. Do not synthesize a label to qualify.

For example, a confirmed failed action followed by a verified recovery
can support a lesson linking both attempts. Losing the first receipt removes
the basis for claiming the recovery fixed that failure. If no eligible
lesson remains, return no change with a bounded reason such as insufficient
evidence, denied, budget exhausted or unavailable. Never disclose a foreign
record's existence. Reflection errors cannot change the committed response.

### Persistence, reuse and withdrawal

- The [session store](../crates/gateway-daemon/src/session_store.rs#L949)
  replaces the checkpoint and permits two records per transition. Positive
  completion can consume both. The [journal](../crates/gateway-application/src/sessions/journal.rs#L364)
  rejects another terminal mutation. Keep the proposal outside that transaction.
  Use the retained terminal revision and exact evidence references. Do not
  assume arbitrary historical revisions remain readable.
- For matching connector success, preserve `experience-{run}`, the evidence
  version and the complete operator record. Store the **journal** revision
  separately. Extend the [memory transaction](../crates/gateway-daemon/src/postgres_memory.rs#L194)
  with a typed proposal linked to the governed record and decision. Reuse an
  identical pending entry. Never reset a curated entry or create a second
  success under a different ID. Reject a mismatched digest.
- For a verified failure, bind FAILURE to the independent verdict. For a
  correction, use the approval as its own source and preserve the original
  finding as lineage. A correction without a verified outcome may remain
  pending with [outcome absent](../crates/gateway-domain/src/memory.rs#L28).
  It cannot become a CG-28 signal on its own.
- The [current unique index](../crates/gateway-daemon/migrations/002_governed_memory.sql#L14)
  excludes forgotten rows. Check a permitted source tombstone even under
  alternate IDs. Invalidate dependent proposals on withdrawal, erase their
  payloads and recompute recurrence before reuse. Deny when lineage cannot
  be checked. Serialize these checks with admission or reject stale versions.
- Replace the whole-scope duplicate scan in `MemoryApplication::admit` for
  this path with bounded indexed lookups under the same memory rules.
  Bound journal bytes, recurrence queries and database wait times as well.
  Cap exhaustion returns no change before a write. No partial result may
  be presented as complete.

## Ordered work packages

F1–F3 are **READY_FOR_WORKFLOW** for contract, fixture and characterization
work only. Each can start from the reviewed Git revision independently.
I1–I4 are **REQUIRES_REFINEMENT** until their listed inputs are accepted.
Q is planned. Estimates are engineer-days for implementation plus verification,
with low confidence until the issuer and accounting contracts are known.

| ID and owner | Inputs and change boundary | Exit check and rollback | Days |
| --- | --- | --- | --- |
| F1 · Session and learning | Map positive, negative, correction and artifact examples against `sessions/effect_execution.rs`, `verification.rs` and `offline_learning.rs`. Produce typed contract fixtures for R3. | CONTRACT tests distinguish a negative verdict from missing proof, even with an after snapshot. Remove fixtures independently. | 1–2 + 1 |
| F2 · Memory and accounting | Characterize operator IDs, duplicate scans, transaction and forget behavior in `governed_memory.rs` and `postgres_experience.rs`. Specify limits, reservation and migration fixtures for R4. | COMPONENT plus isolated PostgreSQL baseline demonstrates both race orders, tombstone behavior and query bounds or records the exact gap. Discard disposable data. | 2–3 + 1–2 |
| F3 · Privacy and QA | Map each output to its EPIC-12 owner. Define synthetic corpus, authorized review examples and failure controls for R2. | CONTRACT fixtures cover every exposed field and sink, including silence on denial. Remove fixtures without runtime change. | 1–2 + 1 |
| I1 · Session verification | F1, R1, R3 and #390. Add scoped verifier and approval adapters to the application and daemon. Keep failed outcomes outside final success evidence. | COMPONENT tests A1–A3 below. Omit the adapter on rollback. | 2–4 + 1–2 |
| I2 · Memory and accounting | F1, F2, R1, R3, R4. Extend `memory.rs`, `postgres_memory.rs` and additive daemon migrations for reservations, bounded reads, proposal linkage and withdrawal. | Real-store B1–B3. Test old records and disabled readers. Disable new writes and preserve decisions, spend and tombstones. | 3–5 + 2–3 |
| I3 · Application | I1, I2, F3, R2 and applicable safe-output controls. Implement deterministic extraction and the authorized review result. | COMPONENT examples A–C. Suppress unsupported output and disable the binding. | 2–3 + 1–2 |
| I4 · Coordinator and local host | I3. Integrate post-commit delivery, explicit recovery and approval events in `coordinator.rs` and `local_sessions.rs`. | SHARED_SERVICE examples A–C. Unbind reflection and compare operator results with baseline. | 2–3 + 1–2 |
| Q · QA | I4 and applicable #394 evidence. Extend the installed scenarios, run the matrix and repository gates. | Candidate-bound results for every row, including restart. Hold rollout on any divergence. | 0 + 2–4 |

F1–F3 precede changes to their respective production files. Use fixtures
for package checks until I4 supplies the shared path. Exercise the full
matrix again in Q. The memory
owner integrates shared storage changes once. The coordinator owner wires
the accepted services last. Allow **7–11 days for foundations**, including
their checks, **9–15 for integration development** and **7–13 for integration
verification and qualification**. These are effort estimates, not calendar
dates. Exclude external review time and delivery of missing EPIC-12 services.

## Foundation evidence at b7de52f plus local tests

The three foundations are native children of #451. The examples below
characterize existing services and define expectations for later integration.
No reflection service ran.

| Foundation | Local evidence | Remaining handoff |
| --- | --- | --- |
| [F1 · #596](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/596) | [Typed fixtures](../tests/contracts/test_session_reflection.py) compare expected and observed proposals by terminal binding and reference. Mutations cover forged validation, source substitution, duplicates and fabricated success. | R3 must replace synthetic issuers with admitted operations. Verify the retained terminal key for a late correction. |
| [F2 · #597](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/597) | [PostgreSQL characterization](../crates/gateway-daemon/tests/postgres_experience.rs) with two connections, both sequential orders, changed digest, read-back and forgetting. The Python budget example checks restart with two units spent and one still reserved out of three. | R4 must bind real cumulative counters and failure recovery. The test simulates callers and discarded replies. It does not interrupt the network. |
| [F3 · #598](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/598) | The privacy fixture rejects unexpected fields and values on synthetic log, trace, console and error outputs. It accepts silence when disabled. | Exercise actual sinks with #389 and #394. Review the examples below with the key user. Keep the curation UI with [#482](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/482). |

**Database finding.** On disposable PostgreSQL 18, applying the project
migrations twice succeeded. Concurrent admission produced one pending
entry and one decision. Reusing the same key with changed content returned
Duplicate, so the caller still needs digest comparison. Forgetting cleared
the payload and blocked that ID. A new ID for the same source was accepted
after forgetting. This is a baseline gap for I2. The current partial index
alone cannot enforce source withdrawal.

On 1,000 synthetic rows in one scope, the current list query returned
1,000 rows. A lookup by scope and source snapshot excluding forgotten rows
returned one via `cg_memory_current_snapshot`. This comparison measures
row counts only. Pair an indexed lookup with an independent withdrawal
check before enabling reflection. For migration qualification, replay old
rows through both reader versions and verify rollback preserves the decision
history, outstanding reservations and deleted payload state.

**R2 examples.** The authorized curator sees a pending item with its
source when staging succeeds. If the store is known unavailable before
writing, show no change. If an acknowledgement is lost, show unresolved
until read-back. An unauthorized caller gets no review details. A broken
diagnostic sink emits nothing. The original task response stays identical
in every case. These are acceptance examples for the service and UI owners.

Run the local contract checks and database baseline from the repository root.
The second command uses the project's disposable host on Linux with Docker.
It restarts only the temporary database during the offline-learning test.

```sh
python3 -B -m unittest discover -s tests/contracts -p test_session_reflection.py
CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --test offline_learning --test postgres_experience -- --include-ignored
```

## Acceptance evidence still required

All three [issue criteria](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/451)
require SHARED_SERVICE evidence. Each is **BLOCKED / NOT_RUN**.

| Example and criterion | Given and when, through coordinator and real scoped stores | Expected result after read-back or restart |
| --- | --- | --- |
| A1 · 451.1 | Complete one verified action and separately verify an eligible artifact. | Each pending proposal resolves to its exact scoped terminal revision, evidence, validation and cost. No invented effect. |
| A2 · 451.1 | Present a verified negative verdict, then repeat with only an ACK, timeout, missing verdict, wrong run or changed digest. | Only the first case produces a failure lesson with failed attempt references. No success is recorded. |
| A3 · 451.1 | Deliver an authorized correction after completion twice, then try an unapproved correction. | One proposal bound to approval and corrected source. No relabelling or reopening. |
| B1 · 451.2 | Crash after terminal commit before staging, recover, lose the admission acknowledgement and race the operator in both orders. | Reconcile by key. One linked record at most, preserved curation, unchanged recurrence. Reject changed input under the same key. |
| B2 · 451.2 | Expire, contaminate, revoke between read and commit, forget then replay under another ID, or substitute a foreign scope. | No newly eligible result or resurrection. No foreign details. Withdraw derived payloads. |
| B3 · 451.2 | Retry after restart at the last budget unit, then exceed limits or remove usage data. Run the hostile corpus. | Settle once, stop on exhaustion or unknown spend, no leaked data. Two distinct matching eligible sessions count twice, duplicate delivery counts once. |
| C1 · 451.3 | Compare disabled, denied, store unavailable before write and optional sink down. Restore service. | Original revision, response, evidence digest, dispatch count and authority match. Sink failure cannot create a verdict. |
| C2 · 451.3 | Inspect a pending item, curate separately, then attempt downstream admission without independent validation. | No automatic pattern admission, training or promotion. Require the existing owner checks at each boundary. |

Start with the existing baseline commands below. Extend the
[installed scenarios](../crates/gateway-daemon/tests/support/model_proposal_session.py)
for the table before claiming coverage. The [runner](../crates/gateway-daemon/tests/complete_before_sessions.rs)
returns early without `CG_COGNITIVE_TEST_DATABASE`. Require an isolated
test database, a working `python3` and actual scenario receipts. Bind results
to the source commit, binary digests, scoped test data and service versions.
Apply the [quality and coverage gates](declarative-quality-gates.md) to the
implementation candidate.

```sh
cargo test --locked -p gateway-application --test session_contracts --test session_runtime
cargo test --locked -p gateway-daemon --test governed_memory --test experience_patterns --test offline_learning
cargo test --locked -p gateway-daemon --test complete_before_sessions
bash tests/scripts/test-postgres.sh
python3 tests/scripts/quality-gate.py
```

## Review record

Three independent agent reviews and mutual challenge on `b7de52f` plus
the local draft. VERIFIED here covers inspected sources and requirements.
The key-user examples are a simulation. No human acceptance is inferred.

| Claim and owner | Challenge and resolution | State |
| --- | --- | --- |
| P1–P4, P6 · Product, 451.1–3 | Architecture and QA checked #449, #451 and the operator path. Late approval requires a separate event. Automatic scheduling stays with #446. | VERIFIED |
| D1–D6 · Architecture, 451.1–3 | Product and QA checked the terminal journal, two-record limit, shared success ID and forgotten-source exception. Select linked storage and explicit replay. | VERIFIED |
| Q1–Q2, Q4, Q7–Q9 · QA, 451.1–3 | Product and architecture checked receipt constraints, skipped database scenarios and recovery. An uncertain commit must be reconciled before reporting no change. | VERIFIED |
| P5, P7, D7–D9, Q3, Q5–Q6, Q10 · All | R2–R4, scoped EPIC-12 proofs and actual shared-service results remain outstanding. Recheck each work package against its exit criteria. | UNKNOWN |

All three roles selected B. The production hold remains. A changed
source revision, authority contract or storage migration reopens the
affected rows. Neither the review nor the baseline commands qualify #451.
