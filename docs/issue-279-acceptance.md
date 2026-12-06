# EPIC-08.08 session qualification (#279)

**Decision: REQUIRES_REFINEMENT. Release status: NOT_COMPLETE.** The assessed
production revision is `ba88d39d40df8be01b4903d598d541219014575e`. The current
qualification changes are documentation and synthetic test assertions. One
reviewer performed requirements, architecture, automation and evidence passes.

## Delivered path

`cg-local --operation` and the private `cg-mcp` entrypoint admit an exact
workspace, project, binding and principal before invoking the same Codex facade
and Rust session coordinator. The daemon owns the PostgreSQL journal, adapter
configuration and transport. The application owns checkpoints, Process/Policy
checks, interactions, effect claims, budget and verification. Git owns the
definitions and current authority. The model supplies a proposal. Connector
dispatch requires the current authorized claim. Verified completion on the
registered atomic After profile requires a separate complete observation bound
to the acknowledged provider change.

The shipped local host supports registered structured tasks. Semantic
clarification has an application integration, and the stock host also supports
structured source selection. A local `--check` response proves admission and
reports the enabled session boundary. Release readiness requires running the
supported workflow through the delivered installation and its actual services.
See [ADR-021](adr/ADR-021-shared-structured-session-ownership.md) and
[shared session operations](shared-session-implementation.md).

## Requirement-to-evidence matrix

Synthetic executable tests exercise the real Rust binaries and PostgreSQL with
controlled model HTTP and MCP peers. The named daemon tests are in
[`complete_before_sessions.rs`](../crates/gateway-daemon/tests/complete_before_sessions.rs).
The CLI/MCP tests are in [`test_sessions.py`](../tests/codex-local/test_sessions.py).
The [#277 report](issue-277-qualification.json) is historical synthetic
evidence for the source and artifact hashes it records. PARTIAL indicates
bounded implementation or evidence. BLOCKED indicates a prerequisite for the
required system proof is absent. OPEN indicates a remaining qualification case
or gate.

| ID | Requirement | Production path and owner | Automated evidence and remaining proof | Status |
| --- | --- | --- | --- | --- |
| 279-01 | Complete a scoped structured task without an LLM | Local CLI/MCP facade → Rust coordinator → verified artifact or registered connector observation | Synthetic `test_baseline_cli_mcp_restart_verified_evidence_and_replay` and `installed_native_goal_reads_two_conditions_once_without_model`; fresh operational installation depends on #278 | PARTIAL |
| 279-02 | Read an external issue and clarify an ambiguous target through semantic revalidation | EPIC-07 scoped GitHub read → EPIC-05 compilation → EPIC-08 clarification | The live #235 connector read and compile path passed on this candidate. `semantic_reply_resumes_normal_compilation_and_requires_separate_action_consent` exercises revalidation with an application fixture. Current installed session wiring for the combined task is missing. | BLOCKED |
| 279-03 | Propose, authorize and dispatch within Process/Policy/Context; validate exact current consent | Proposal binding, coordinator authority and daemon effect transport | Synthetic `installed_authorized_model_effect_crosses_native_policy_and_mcp_once`, `installed_effect_denials_never_send_the_mutating_call` and `test_changed_action_invalidates_consent_and_expired_reply_cannot_resume` | PARTIAL |
| 279-04 | Independently prove the complete effect and goal | Scoped Before, journaled acknowledgement and causal complete After | Synthetic `installed_effect_requires_a_separate_causal_complete_after_for_goal_verification` covers a positive readback, unrelated change and unmet goal; `installed_two_step_effect_workflow_reloads_both_complete_pairs_after_restart` covers retained pairs. Real session effect and independent observation remain due. | PARTIAL |
| 279-05 | Deny policy violations and cross-scope data | Current policy, owner-scoped journal, typed connector and proposal bindings | Synthetic `installed_effect_denials_never_send_the_mutating_call`, `installed_atomic_world_denies_partial_foreign_inconsistent_and_oversized_exports` and `test_stale_and_foreign_owner_mutations_leave_the_journal_unchanged` | PARTIAL |
| 279-06 | Treat injected instructions and malformed output as untrusted input | EPIC-06 output verification, EPIC-08 proposal admission and authority | The synthetic `authorized-effect-wrong-arguments` fixture presents instruction-bearing connector data to the model, proposes the alternate target and observes `CG_SCOPE_DENIED`, an unchanged journal and zero further connector calls. The model denial suite covers wrong arguments, unmapped schema and fabricated success. The issue-content and disclosure checks remain due on the live session path. | PARTIAL |
| 279-07 | Bound outage, cancellation, exhausted budgets, no-progress and overload | Session resource ledger, leases and adapter deadlines | Synthetic `installed_model_outage_retains_usage_without_dispatch_or_retry` exercises one HTTP 503 with retained usage. The cancellation, cumulative budget and connector lost-reply tests exercise bounded termination through the same instance. Overload and outage coverage against the release profile remains pending. | PARTIAL |
| 279-08 | Fence competing owners and preserve budgets, revisions and dispatch identity across crashes | Coordinator claims and PostgreSQL transaction/recovery path | Synthetic `installed_effect_recovery_fences_crashes_and_reconciles_only_a_durable_acknowledgement`; five crash/recovery scenarios in #277 retain claim and usage. Live profile recovery remains due. | PARTIAL |
| 279-09 | Preserve uncertain and partial outcomes and avoid duplicate dispatch | Durable acknowledgement and causal After rules | Synthetic `installed_mutation_with_a_physically_lost_reply_remains_unknown`; inspect terminal state and current claim before any operator response. Recover may claim the one reserved readback after a durable acknowledgement. | PARTIAL |
| 279-10 | Replay stored evidence deterministically with zero external actions | Retained proposal and effect inspection through `cg-local`; current Rust verification | Synthetic positive and negative After fixture checks repeat inspection, recover the same terminal state, compare the journal, compare the full MCP wire log and check the model request count. | PARTIAL |
| 279-11 | Record eligible experience and reuse a separately approved procedure | EPIC-03 governed learning and procedure authority; EPIC-08 verified session handoff | No installed handoff and approved-reuse chain identified. Require proof that a verified eligible result can create an experience, that incomplete or unverified results are rejected, and that reuse requires an approved pinned procedure. | BLOCKED |
| 279-12 | Provide bounded, scoped results and qualified operation across CLI, Codex and service | Session application facade and #278 operator host | Local CLI/MCP and historical installed Codex evidence exist. Fresh installation, capability readiness, correlatable redacted diagnostics, backup/restore and upgrades remain #278 prerequisites. | BLOCKED |
| 279-13 | Label evidence and pin release versions and digests; pass applicable coverage gates | Release evidence bundles and [quality manifest](../tests/scripts/quality-gates.json) | Existing component reports record their own source and artifact bindings. A release must bind the full candidate and pass all applicable gates, including the ≥95% coverage rules. | OPEN |

## Prerequisites and ordering

| Owner | Current evidence and release gate |
| --- | --- |
| #274 and EPIC-06 #270 / EPIC-07 #235 | The installed synthetic path authorizes proposals and checks independently observed complete After snapshots. The reference GitHub issue adapter provides reads, and #235 exercises real changes through a separate provider profile. Before a live session run, qualify one controlled write and independent readback under the same registered session capabilities and consent contract. |
| #275 and EPIC-05 #193 | Durable interaction and semantic tests exist. Qualify the scoped semantic inputs and re-entry through the installed launcher for the selected target. |
| #276 / #277 | PostgreSQL recovery and aggregate budget components have retained synthetic evidence. Re-run them on the release candidate with the exact selected adapter profiles and the required coverage. |
| #278 and EPIC-04 #245 | Local facade and historical installed-client proof are available. Qualify the fresh Linux/container installation and CLI, Codex and service paths through the shared application before the system run. |
| EPIC-03 and EPIC-08 | Verify the session-to-experience handoff and the approved-procedure lookup and use. Exercise each denial case before enabling the live scenario. |

The synthetic suite and evidence trace are ready to run now. The operational,
semantic, effect and learning prerequisites can be verified independently.
The system run follows their gates. Preliminary effort is 2–4 engineer-days
for integration qualification and evidence packaging once those paths are
available. Host packaging, provider capability work and the experience handoff
depend on the eventual profile and are outside that estimate.

## Operator qualification

Run the existing synthetic gate against a disposable PostgreSQL instance.

```bash
python3 tests/scripts/cognitive-test-host.py bash tests/scripts/qualify-shared-sessions.sh target/issue-279/shared
python3 -m unittest discover -s tests/architecture -p 'test_*.py'
bash tests/scripts/check-architecture.sh
```

Record the Git candidate and any local changes, Rust and coverage tool
versions, PostgreSQL image ID/digest, executable hashes and fixture hashes.
Retain the per-file coverage report, transition and recovery results, and
evidence-resource digest. The installed tests require the disposable database
to exercise the scenarios. A test invocation that skipped that setup is
`NOT_RUN` for executable qualification.

The [local evidence record](issue-279-qualification.json) binds the focused
synthetic runs and the authenticated GitHub component read to their source and
executable digests. The local logs are under `target/issue-279/`. The HTTP 503
fixture asserts the existing `CG_INVALID_INTERACTION` diagnostic and a `failed`
checkpoint with one charged attempt and no proposal result. The broad synthetic
regression was stopped after the 65 application tests passed. The focused
executable results are recorded independently of that run.

For the opt-in live scenario, use a dedicated operator-authorized target and
a registered bounded operation. Pin the installation, semantic and model
profiles, provider identities, capability inventory, policy and approved
procedure. Start from the external issue, capture the authenticated read,
record the clarification and exact consent, and independently read back the
change. Retain the operation identity, provider change ID, verifier result,
eligible experience reference and the pinned approval for the later procedure
use. Record terminal outcomes and counters for the denial, cancellation and
recovery probes. Capture version/digest bindings and content-free diagnostics.
Mark the scenario `NOT_RUN` until the prerequisites are present and the
operator has opted in. The release report must label these observations
`LIVE` and local fixture observations `SYNTHETIC`.

On an uncertain result, inspect by the original command and dispatch IDs.
Use trusted recovery under the original scope. Follow the [shared session
diagnostics and recovery instructions](shared-session-implementation.md#qualification-and-rollback)
and the [effect recovery runbook](issue-276-acceptance.md). A corrective
mutation requires a separate authorization.
