# EPIC-08.08 session qualification (#279)

**Decision: REQUIRES_REFINEMENT. Release status: NOT_COMPLETE.** The assessed
production revision is `128f1d5183e4381914406cf71d48629892b3532d`.
One reviewer performed requirements, architecture, automation and evidence
passes. The [qualification record](issue-279-qualification.json) retains the
earlier #279 run separately from the evidence for this revision.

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

The shipped local host supports registered structured tasks, structured source
selection and EPIC-05 revalidation using an operator-admitted semantic capture.
Session start requires the registered Intent. The v2 text start is rejected.
The [GitHub reference adapter](github-reference-connector.md) has its own
qualified issue-read path. The session host receives a prebuilt capture and
has no governed issue acquisition step that produces that capture.
An operator can record and curate a verified connector effect through the
same host. The procedure promotion registry and existing reflex engine own
approval and runtime eligibility. The session host has no procedure reuse
binding. A local `--check` response reports admission and the enabled session
boundary. Release readiness requires execution with the selected services.
See [ADR-021](adr/ADR-021-shared-structured-session-ownership.md) and
[shared session operations](shared-session-implementation.md).

## Requirement-to-evidence matrix

Executable fixture tests exercise the Rust binaries and PostgreSQL with
controlled model HTTP and MCP peers. The isolated Git case changes an actual
ref in a disposable bare repository and verifies it through a separate read.
The model, connector protocol peer and target are supplied by the fixture.
The named daemon tests are in
[`complete_before_sessions.rs`](../crates/gateway-daemon/tests/complete_before_sessions.rs).
The CLI/MCP tests are in [`test_sessions.py`](../tests/codex-local/test_sessions.py).
The [#277 report](issue-277-qualification.json) is historical synthetic
evidence for the source and artifact hashes it records. PARTIAL indicates
bounded implementation or evidence. BLOCKED indicates a prerequisite for the
required system proof is absent. OPEN indicates a remaining qualification case
or gate.

| ID | Requirement | Production path and owner | Automated evidence and remaining proof | Status |
| --- | --- | --- | --- | --- |
| 279-01 | Complete a scoped structured task without an LLM | Local CLI/MCP facade → Rust coordinator → verified artifact or registered connector observation | Current synthetic CI passes `test_baseline_cli_mcp_restart_verified_evidence_and_replay` and `installed_native_goal_reads_two_conditions_once_without_model`. #278 separately qualified Linux/container packaging for the structured profile. | VERIFIED |
| 279-02 | Read an external issue and clarify an ambiguous target through semantic revalidation | EPIC-07 scoped GitHub read → EPIC-05 validation → EPIC-08 clarification | The historical live #235 connector read reached compiled context. Current CI passes `test_registered_semantic_capture_revalidates_exact_target_before_consent` using an admitted capture. The launcher has no combined acquisition and natural-language session intake path. | BLOCKED |
| 279-03 | Propose, authorize and dispatch within Process/Policy/Context; validate exact current consent | Proposal binding, coordinator authority and daemon effect transport | Synthetic `installed_authorized_model_effect_crosses_native_policy_and_mcp_once`, `installed_effect_denials_never_send_the_mutating_call` and `test_changed_action_invalidates_consent_and_expired_reply_cannot_resume` | PARTIAL |
| 279-04 | Independently prove the complete effect and goal | Scoped Before, journaled acknowledgement and causal complete After | `installed_session_verifies_a_real_mutation_in_an_isolated_git_repository` retains one Git mutation and a separate readback in `git-effect.json`. The separate After and two-step restart tests cover unrelated changes, unmet goals and retained pairs. Authenticated external provider readback through the release profile remains due. | PARTIAL |
| 279-05 | Deny policy violations and cross-scope data | Current policy, owner-scoped journal, typed connector and proposal bindings | Synthetic `installed_effect_denials_never_send_the_mutating_call`, `installed_atomic_world_denies_partial_foreign_inconsistent_and_oversized_exports` and `test_stale_and_foreign_owner_mutations_leave_the_journal_unchanged` | PARTIAL |
| 279-06 | Treat injected instructions and malformed output as untrusted input | EPIC-06 output verification, EPIC-08 proposal admission and authority | The synthetic `authorized-effect-wrong-arguments` fixture presents instruction-bearing connector data to the model, proposes the alternate target and observes `CG_SCOPE_DENIED`, an unchanged journal and zero further connector calls. The model denial suite covers wrong arguments, unmapped schema and fabricated success. The issue-content and disclosure checks remain due on the live session path. | PARTIAL |
| 279-07 | Bound outage, cancellation, exhausted budgets, no-progress and overload | Session resource ledger, leases and adapter deadlines | `installed_model_outage_retains_usage_without_dispatch_or_retry` exercises one HTTP 503 with retained usage. The cancellation, cumulative budget and lost-reply tests exercise bounded termination. The extended PostgreSQL recovery test fills eight dispatch slots, checks the ninth command and budget are untouched on refusal, then retries that command after recovery. Release-profile probes remain due. | PARTIAL |
| 279-08 | Fence competing owners and preserve budgets, revisions and dispatch identity across crashes | Coordinator claims and PostgreSQL transaction/recovery path | Synthetic `installed_effect_recovery_fences_crashes_and_reconciles_only_a_durable_acknowledgement`; five crash/recovery scenarios in #277 retain claim and usage. Live profile recovery remains due. | PARTIAL |
| 279-09 | Preserve uncertain and partial outcomes and avoid duplicate dispatch | Durable acknowledgement and causal After rules | Synthetic `installed_mutation_with_a_physically_lost_reply_remains_unknown`; inspect terminal state and current claim before any operator response. Recover may claim the one reserved readback after a durable acknowledgement. | PARTIAL |
| 279-10 | Replay stored evidence deterministically with zero external actions | Retained proposal and effect inspection through `cg-local`; current Rust verification | Synthetic positive and negative After fixture checks repeat inspection, recover the same terminal state, compare the journal, compare the full MCP wire log and check the model request count. | PARTIAL |
| 279-11 | Record eligible experience and reuse a separately approved procedure | EPIC-03 governed learning and procedure authority; EPIC-08 verified session handoff | The current Git fixture rejects handoff before verification, records and curates after verification, and checks store failure recovery and retry. The session launcher still needs a binding to the separately eligible, pinned CG-24 procedure and proof of reuse on the next task. | PARTIAL |
| 279-12 | Provide bounded, scoped results and qualified operation across CLI, Codex and service | Session application facade and #278 operator host | #278 qualified Linux/container installation, readiness, scoped trace, restart, backup/restore and version checks for the structured profile. Current CI passes CLI/MCP and restore. Installed Codex 0.162.1 passed the structured shared-session fixture on this production revision. Qualify deployment of the combined live profile with the installed client and services. | PARTIAL |
| 279-13 | Label evidence and pin release versions and digests; pass applicable coverage gates | Release evidence bundles and [quality manifest](../tests/scripts/quality-gates.json) | The exact production revision passed 73 CI gates. All 31 shared-session files meet 95% line coverage. The complete system profile still needs pinned release artifacts and a source-bound live evidence bundle. | PARTIAL |
| 279-14 | Report verified, partial, blocked, cancelled and failed outcomes with scoped diagnostics | [Scoped session result](session-operations.md#operate-a-session) and operator trace | The CLI and MCP result readers distinguish causal readback from provider acknowledgement. `test_scoped_result_is_discoverable_and_read_only` covers parity, blocking, cancellation and scope. The installed effect fixtures cover partial progress across restart, an unmet goal and a lost reply. The complete external profile still needs end-to-end status and disclosure checks. | PARTIAL |

## Prerequisites and ordering

| Owner | Current evidence and release gate |
| --- | --- |
| EPIC-07 #235, EPIC-05 #193 and EPIC-08 #275 | Compose a policy-governed, budgeted read of an exact issue through the existing connector port. Bind the normalized evidence and allowed semantic projection to the owner, task and source revision before clarification. Cover denied scope, changed evidence and instruction-bearing issue content. |
| EPIC-06 #270, EPIC-07 #235 and EPIC-08 #274 | Choose one controlled action and qualify it against the release provider through the existing proposal, current authorization and separate observation path. Require exact consent, causal readback and preserved dispatch uncertainty. |
| EPIC-03 CG-24/25 and EPIC-08 | Bind a subsequent task to a separately approved and currently eligible procedure, with its version, digest and scope. Reuse the promotion registry and current Process/Policy checks. Prove refusal for revoked, stale and foreign bindings and retain the accepted procedure reference in the session evidence. Never bypass session dispatch claims and budgets. |
| #276–#278 and EPIC-04 #245 | With the above bindings in place, qualify the exact deployed CLI, Codex and service profile, including recovery, resource limits, diagnostics and backup/restore. Run the full quality manifest against that candidate and bind the provider and executable identities. |

The read/semantic adapter and procedure binding can be qualified independently
before the combined run. Preliminary effort is 2–4 engineer-days for the read
and capture binding, 2–4 for procedure reuse and denial tests, and 2–4 for the
system run and evidence packaging after both integrations pass. These estimates
assume existing provider operations and promotion contracts suffice. Provider
changes or a new storage contract would require separate refinement.

## Parent epic closure review (#271)

A single reviewer checked requirements, architecture, automation and evidence
against `aceefd6e47e48eab4a0eba2134394a602fcd9b1e` and the local semantic
revalidation changes. All 73 gates passed for the clean main revision. The
evidence below retains its original source binding.
[Rust Quality run](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/50157317179)

Parent closure still requires the installed issue-to-semantics path, the
approved procedure reuse binding and a system run against a dedicated,
operator-authorized provider target.

The coordinator regression
`retained_reply_requires_current_host_and_validation_before_continue` checks
deadline expiry during both the first and final semantic evaluations. The
checkpoint, consent state and budget remain intact when continuation returns
`CG_EXPIRED_INTERACTION`. The local run passed 75 Rust session tests and 13
rebuilt CLI/MCP executable tests against disposable PostgreSQL. The Rust
session tests covered 187 of 189 lines in `semantic_session.rs` (98.94%).

Capacity recovery also applies to the installed `PostgresSessionStore`. The
scope journal keeps up to 64 sessions and 4,096 entries each for command
outcomes, records and grants. Start returns `CG_LIMIT_EXCEEDED` at the session
or command cap.
Terminal sessions still count against capacity across restarts. The recovery
test in 279-07 frees an in-flight dispatch slot. Capacity reclamation remains
open and requires a retention contract for evidence, command replay and
unresolved effects before any journal entries can be removed.
[#364](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/364)

## Operator qualification

The issue-backed and procedure-bound profiles are opt-in. The issue intake
requires a registered atomic export for the exact issue. The standalone GitHub
reference read is component evidence for that connector. The procedure profile
requires a separately active single-step procedure and matching fresh Before
and After evidence. See [profile configuration](shared-session-implementation.md#issue-backed-clarification-and-approved-procedures).

Local verification exercised the retained-read clarification lifecycle, the
procedure registry refusal and PostgreSQL reload cases, the shipped CLI/MCP
regression suite, and the isolated Git effect with separate readback. The latter
uses the controlled provider fixture. The `authorized-effect-after-git-procedure-reuse`
scenario also exercises the combined path through the shipped host. It binds a
controlled Issue read to clarification, verifies a real isolated Git write,
curates the retained experience, then applies a separately approved procedure
in a second session with new observation and evidence identities. It checks
that revocation refuses a subsequent start without another provider call.
This scenario retains `issue-procedure-reuse.json` as `SYNTHETIC` executable
evidence. The combined live profile remains `NOT_RUN`.

Validate an operator-retained live bundle from outside the release source tree.

```bash
python3 tests/scripts/qualify-epic08-closure.py --revision "$CG_RELEASE_REVISION" --report /path/to/epic08-release.json
```

The bundle manifest identifies issue `271`, schema version `1`, the clean
candidate revision, release status `COMPLETE`, and the `LIVE` `SYSTEM` run.
It lists passing criteria `279-01` through `279-14` with their artifact names,
the complete quality summary, and SHA-256 digests for every referenced file.
The content-free live receipt joins the run, operator approval, client and
provider profile to the authenticated intake, exact consent, separate causal
readback, and approved procedure used in the subsequent run. The checker
verifies those bindings and artifact integrity. The operator retains and
reviews provider and client records as the source of the receipt.

Pull requests cannot supply their own release authorization. The closure
workflow rejects automatic closure claims for #271 and #279 when evaluating
the PR event. Reference those issues in implementation PRs. Record acceptance
and close the issue separately after reviewing the operator-retained bundle.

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

For a timeout during an ad hoc parallel run, retain the original diagnostic
and rerun the affected connector test with its own disposable database and
other local qualification commands idle. The shared-session gate runs Rust
tests serially. The connector fixtures still exercise competing coordinators,
cancellation and withdrawal within a test. Record the original and serial
results so a passing retry leaves the earlier timeout visible.

The [historical evidence record](issue-279-qualification.json) binds the
original focused fixtures and authenticated GitHub component read to their
source and executable digests. In that run the broad regression stopped after
65 application tests. The HTTP 503 fixture independently showed
`CG_INVALID_INTERACTION` and a `failed` checkpoint with one charged attempt
and no proposal result.

For `128f1d518`, the [Rust Quality run](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/47690983464)
retains the combined 73-gate summary and the shared-session log, coverage,
transition and effect artifacts. The current local runs add the overload
regression, two isolated Git scenarios and the installed Codex 0.162.1
structured-session check. The qualification record binds the local fixture,
binaries and report digests separately from the clean CI run. Local logs and
receipts are under `target/epic08-271-local/`, `target/epic08-271-git/` and
`target/epic08-271-installed-codex/`.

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
