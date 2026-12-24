# Declarative v0.1 quality gates and release evidence (CG-13)

Historical evidence and removed review documents are linked to their archived Git
revision. They are not current acceptance evidence. Generate fresh reports in an
output directory or retain them as CI artifacts.

## Repository formatting (HARD-15, #321)

Git stores and checks out text with LF regardless of core.autocrlf. No tracked
Windows script requires CRLF. Require a reproducible consumer failure before
adding a path-specific checkout exception. Keep binary media byte-exact.
Existing working copies can retain their old endings until a fresh checkout.
Leave bulk normalization for separate, incremental reviews.

Run the following from the repository root with Git, Python 3.11+ and rustfmt
(CI uses the latest stable Rust). On Windows substitute `py -3` for `python3`.

    python3 tests/scripts/check-format.py
    cargo fmt --all --check
    python3 tests/architecture/test_format.py

To try the hook once, run `git -c core.hooksPath=.githooks hook run pre-commit`.
To enable it persistently, run `git config --local core.hooksPath .githooks`
only if no existing hook setup needs to be preserved. This setting applies to
linked worktrees too. Review hook changes before running them.

The hook reads staged blobs, so partial staging is safe. Git normally converts
CRLF on add. If a check fails, correct the reported file and stage it again.
Run `cargo fmt --all` for Rust and review the diff. Other formats use Git
whitespace checks on changed lines and LF checks on changed text. Avoid general
JSON rewriting because canonical fixtures have byte-level contracts.

The read-only formatting workflow compares the checkout index against the PR
base or previous main tip, including documentation-only changes. Manual runs
compare with the first parent. CI covers skipped local hooks. Review changes
to attributes, scripts and workflows as part of the gate itself. No gateway
runtime or deployment permissions change.

### HARD-16 evidence matrix (#322)

| Regression | Reproduction | Expected result |
| --- | --- | --- |
| Checkout portability | test_checkout_and_binary_preservation | true, input and false yield LF and identical binary bytes |
| Mixed staged endings | test_mixed_index_hidden_by_clean_worktree | Hook and CI comparison reject the staged blob |
| Whitespace and removal | test_whitespace_and_deletion | Reject trailing space and accept deletion |
| Partial Rust staging | test_rustfmt_reads_index | Reject unformatted staged Rust until restaged |
| Workspace | cargo fmt --all --check | Clean with CI toolchain |

## Select checks for ordinary development

Use the [project lifecycle](engineering/project-lifecycle.md) and
[verifier contract](codex-gateway-hook.md) in a trusted checkout. Record
previous failures separately from results for the current candidate.

1. For each changed file run `python3 scripts/codex_verify.py plan-file PATH`
   from the root. Validate any `review_files` against actual callers even
   when no suite matches. Combine plans and avoid duplicate runs.
2. With one suitable observed association (`executed`), use
   `python3 scripts/codex_verify.py run-file PATH`. For declared, absent
   or ambiguous matches, choose the relevant suite explicitly with
   `python3 scripts/codex_verify.py run PACKAGE SUITE` for Cargo integration
   or `python3 scripts/codex_verify.py run python:GROUP test_NAME` for unittest.
   Append `--for PATH` to an explicit run only to declare a covered file
   the verifier cannot observe. This declaration cannot establish execution.
3. If planning or memory is unavailable, record the gap and run authorized
   native checks. If execution may already have started, reconcile the process,
   logs and result before retrying. Record #480 session linkage separately
   when available.
4. Keep targeted results scoped to the checks run. For integration evidence,
   identify the actual services and exercised boundaries. If PostgreSQL is
   missing, retain targeted passes and mark dependent checks and full
   qualification BLOCKED until the environment owner restores the test host.

## Run the complete gate

Use Linux with Bash, Git, Python 3.11+, stable Rust, Docker, bubblewrap
and libseccomp2. Provision dependencies and images before offline use.

```sh
rustup component add rustfmt clippy llvm-tools-preview
cargo install cargo-llvm-cov --version 0.9.1 --locked
python3 -m pip install -r tests/contracts/requirements.txt coverage==7.15.2
python3 tests/scripts/quality-gate.py
```

The [runner](../tests/scripts/quality-gate.py) starts a
[disposable PostgreSQL host](../tests/scripts/cognitive-test-host.py)
for each local full run and each CI shard. Docker must be able to start
the image (default `postgres:16`, configurable via `CG_COGNITIVE_TEST_POSTGRES_IMAGE`).
The host applies migrations, binds to loopback and supplies temporary credentials.
CI also provisions a separate PostgreSQL 18 service per shard and runs extra
migration and TLS checks in foundation. Active development database readiness
belongs to #476. Running the persistent service startup script would migrate
that database and is unnecessary for this gate.

The default command runs the complete [manifest](../tests/scripts/quality-gates.json)
in order. `--output <new-directory>` chooses a fresh evidence location.
A diagnostic subset cannot qualify the complete manifest.

## Assess CI evidence

- [Repository formatting](../.github/workflows/format.yml) covers all PRs,
  main pushes and manual runs, including documentation changes.
  [Rust Quality](../.github/workflows/rust.yml) filters out Markdown-only
  PRs and main pushes unless root `README.md` changed. Manual dispatch is
  available. A filtered workflow supplies no full qualification evidence.
- Require successful `foundation`, `application`, `models` and `connectors`
  shards for full CI qualification. Each runs its assigned manifest commands
  in order with producers and consumers together. The final `quality` job
  requires all four jobs to succeed and runs `quality-gate.py --collect`
  with the downloaded bundles and a fresh output directory. It checks revision,
  worktree, source hashes, toolchain, command inventory, logs and artifact
  hashes before combining results in manifest order.
- QA records the PR head, base, tested revision and run attempt with artifact
  links. Check formatting, stable Rust and RC1 separately when required.
  If a required shard or aggregate is missing, failed or stale, identify it,
  hold full qualification and request current evidence from the CI owner.
  Retain valid narrower results.

The gate runs architecture and gate-failure regression tests, EPIC-04.02 offline
versioned schema/fixture validation, formatting,
workspace build/tests, both installed CLI smoke checks, the CG-12 external
project export and independent replay, clippy and every established coverage
gate. Workspace tests include unit, component, contract and integration tests.
The domain, registry and daemon each retain their 95% aggregate line floor.
CG-08 resolver files and the existing CG-09 policy, CG-10 context and CG-11 CLI
file sets each retain their **per-file 95%** floor. The CG-14 closed-loop
application module has the same per-file floor, checked from the complete
application coverage report. Missing, duplicate, invalid,
zero-line and below-threshold coverage entries fail. Counts are compared before
rounding. The portable resolver checker discovers every `resolution*.rs` file
and shares the existing strict Python checker; the PowerShell entry point
remains available. No production source exclusions are added.

The CG-20 evaluation gate replays the versioned golden dataset, retains raw
objective metrics in `cg20-evaluation.json`, and enforces 95% line coverage
for both new evaluation production modules from the workspace report. See
[EPIC-02 evaluation](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/epic-02-evaluation.md). The synthetic dataset report and
the external-project fake-port replay are separate evidence types.

The CG-28 gate retains a reference-only synthetic dataset, immutable model
releases and canary/rollback decisions in `cg28-learning.json`. It enforces 95%
line coverage for signal/dataset/offline-job coordination and model release
coordination. See [governed offline learning](offline-learning.md).

For focused diagnosis, use `./tests/scripts/check-architecture.sh`,
`python3 -m unittest discover -s tests/architecture`, or the exact command
recorded for a failed step. Focused checks do not substitute for a complete run.

## Evidence and release decision

Each new evidence directory contains:

- `summary.json`: scope, Git revision, worktree status, source SHA-256 hashes,
  tool versions, start/end timestamps, exact commands, statuses and exit codes;
- numbered logs for executed gates, plus `worktree.patch` for tracked changes;
- raw JSON coverage reports and the threshold-check output in gate logs;
- `external-project-proof/`: exported synthetic caller inputs, canonical
  outputs and independently replayed CLI outputs;
- SHA-256 hashes for retained artifacts in the summary.

A source or revision change during execution invalidates the run. A failed
command stops the run with a nonzero exit code; later gates remain
`NOT_RUN`. A crash may leave `RUNNING`; this is never completion evidence.
CI retains the bundle even on failure for 30 days. Download and retain the
reviewed bundle with release records before CI retention expires. Hashes detect
accidental changes; the bundle is not a cryptographic attestation.

Release reviewer checklist:

- [ ] The tested source matches the proposed release commit; the complete
  summary says `PASS` and every gate says `PASS` with exit code zero.
- [ ] The worktree was clean for release qualification. Local dirty runs are
  development evidence; the patch and hashes identify their inputs but do not
  replace a clean committed source tree.
- [ ] Raw coverage reports and all required 95% threshold results are present.
- [ ] External proof and replay match, and frozen fixture changes, if any,
  received explicit contract review.
- [ ] The EPIC acceptance mapping below has been reviewed, including deferred
  adapter scope; documentation and dependency allowlist agree with the code.
- [ ] The bundle is retained with the release decision and identifies its Git
  revision and toolchain. Passing checks support review; they do not publish a
  release or automatically close the EPIC.

## EPIC #1 acceptance mapping

These rows map all acceptance groups in [EPIC #1](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/1)
to executable evidence. Paths below are relative to `crates/`; all named Rust
suites run under the mandatory workspace test step.

| EPIC acceptance criteria | Required evidence |
| --- | --- |
| Framework-independent core; mechanical dependency boundaries | `tests/scripts/check-dependencies.py`, `tests/scripts/check-architecture.sh`, `tests/architecture/test_dependencies.py`; exact graph in arc42 §5 |
| Project-agnostic canonical data; no profiles; explicit external input | `gateway-registry/tests/catalog_contract.rs`, `project_agnostic.rs`; `gateway-process/tests/process_platform_integration.rs`; `gateway-daemon/tests/declarative_cli/cg12.rs`; catalog/profile guard |
| Knowledge and capability ports are separate; future retrieval/model adapters cannot bypass authority | `gateway-application` port contracts and unit tests; `gateway-context/tests/compiled_context.rs` authority-injection cases; `gateway-application/tests/policy_application.rs`; CG-12 blocked/denied cases |
| Operating Mode and Execution Profile independent | `gateway-domain/tests/reference_scenarios.rs`, `gateway-context/tests/context_compiler.rs` (all nine combinations) |
| Versioned ExecutionContextIR; no silent declarative redefinition | domain execution-context unit contracts, `gateway-domain/tests/execution_context_v2.rs`, `gateway-context/tests/v2_handoff.rs`; CG-12 typed projection and frozen compiled outputs |
| Structured planning/resolution without LLM; deterministic Skill dependencies | `gateway-application/tests/cg07_end_to_end.rs`, `cg08_end_to_end.rs`; registry unit tests; CG-12 frozen Plan and resolution |
| Deterministic process compilation/runtime and policy | `gateway-process/tests/coverage_contracts.rs`, `process_platform_integration.rs`; `gateway-policy/tests/policy_engine.rs`; frozen explanation with process and policy decisions |
| Workflow/Process registry and lifecycle contracts (CG-05 merged into CG-04) | `gateway-process` registry unit tests; `gateway-process/tests/process_platform_integration.rs` registry identity/pinning and migrated catalog proof; `execution_graph_boundary.rs`; application resolution/process tests |
| Malformed/conflicting canonical definitions rejected | `gateway-domain/tests/definition_contracts.rs`, registry unit tests, process unit/contract tests, CLI malformed-input cases |
| Desired State and retrieval grant neither permissions nor process transitions | CG-12 `desired_state_and_evidence_cannot_authorize_or_unblock_execution`; `gateway-application/tests/resolution_process.rs`, `policy_application.rs`; context authority-injection tests |
| Original input distinct; no wholesale conversation injection; dynamic evidence retains provenance | `gateway-application/tests/cg06_end_to_end.rs`, `context_application.rs`; `gateway-context/tests/compiled_context.rs`; CG-12 minimal context, exact input and selected evidence checks |
| External/retrieved data cannot become authority; stable catalog distinct from runtime context | `gateway-registry/tests/project_agnostic.rs`; `gateway-context/tests/compiled_context.rs`, `v2_handoff.rs`; CG-12 external working directory and negative authorization cases |
| Unit/component/contract coverage; valid registry/process definitions; established coverage thresholds | Complete workspace tests and every crate/file coverage command in the gate manifest |
| Deterministic regression fixtures for planning/resolution/process/policy/context | `tests/fixtures/declarative-v0.1/*.json`, asserted by CG-12; `gateway-application/tests/fixtures/resolution-trace-golden.json`, asserted by `resolution_explain.rs` |
| Automated external-project vertical slice | CG-12 tests plus installed `cg` replay; six JSON outputs compared to tested exports |
| Inspectable assessment and DesiredState → Delta → Plan lineage | `gateway-application/tests/cg06_end_to_end.rs`, `cg07_end_to_end.rs`; frozen assessment/plan with exact evidence references |
| Explainable Capability/Agent/Skill/Process selection and rejection | `gateway-application/tests/resolution_explain.rs`, `resolution_candidates.rs`, `resolution_composition.rs`; CG-12 missing/unknown requirements |
| Stable process blocker and policy reason codes | process runtime/contract tests, `gateway-policy/tests/policy_engine.rs`, `gateway-application/tests/policy_application.rs`; frozen explanation |
| Inspectable context selection and provenance | `gateway-context/tests/compiled_context.rs`, `gateway-application/tests/context_application.rs`; both frozen per-step compiled contexts |

The former CG-05 Workflow Registry scope was [merged into CG-04](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/6).
`gateway-process` owns process registration and lifecycle control.
The dependency gate rejects a separate workflow crate or daemon dependency
([ADR-026](adr/ADR-026-workflow-ownership.md)).

Future retrieval, learned-model and execution adapters are attachment contracts
in this scope. The gate proves current boundary and denial behavior; it does
not claim those future implementations exist. The declarative slice compiles
an authorized context and does not execute or verify a real project mutation.

## Deterministic fixture review

The six [frozen outputs](../tests/fixtures/declarative-v0.1/) use the synthetic
CG-12 architecture/coverage scenario. They cover Situation assessment, Delta,
Plan, capability resolution, process/policy explanation and two minimal
ExecutionContextIR projections. JSON object key order is ignored; all values
and array order are compared exactly. Reordered captured evidence must still
produce the same Plan and resolution. Existing resolution trace fixtures
also cover rejection/ambiguity paths.

To investigate an intentional change, export CG-12 outputs as documented in
[the external-project proof](declarative-end-to-end.md), compare every changed
field against its contract, and update fixtures in a reviewed change. A failed
fixture assertion deliberately prevents export; inspect the assertion and
review the contract before updating expected data. Tests never regenerate
fixtures automatically. Synthetic expected outputs under `tests/fixtures/`
are test evidence, not project configuration or canonical catalog membership.

The CG-23 gate retains `cg23-evaluation.json`, a self-contained procedure, historical
and counterfactual dataset, manifest and deterministic result bundle. It also
checks real Process/Policy simulation capture and CLI replay/tamper behavior. See
[learned procedure evaluation](procedure-evaluation.md).
