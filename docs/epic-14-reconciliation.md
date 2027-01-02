# EPIC-14 reconciliation and adapter decision

[Parent #449](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/449) ·
[Decision issue #450](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/450) ·
[ADR-030](adr/ADR-030-artifact-evolution.md)

**Keep the existing CG pipeline. Defer optimizer selection.** The offline
evaluator distinguishes denials from failures. No trial here establishes
that a generator improves a skill. No production change, dependency, EPIC
reopening or RC-01 expansion follows from this review.

## Source and ownership

Reviewed [c88ce06](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/tree/c88ce06aee42be8a51b845ced4b35a7309da0108)
on 2026-12-25. GitHub lists ten native children #450–459. #1, #113, #114,
#178, #223 and #271 were closed. #382 and #446 were open. Issue state,
the [architecture map](current-architecture-state.md) and
[archived EPIC-03 acceptance](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/59f6db7e29478e2903cf69d6e5c7e65632876710/docs/epic-03-complete-acceptance.md)
supply context only. Source inspection below identifies reusable boundaries.
Only E has fresh EXECUTABLE evidence. Other rows are source observations
of contracts or components, with execution NOT_RUN.

Paths use A for `crates/gateway-application/src/`, D for `crates/gateway-daemon/src/`
and M for `crates/gateway-domain/src/`. Bare Rust filenames after a prefix
share that directory. The IDs also identify the precise reuse sites in the matrix.

| ID and existing owner | Source and composition | Reuse limit |
| --- | --- | --- |
| G · #1 CG-03/09/10/14 #63 | `crates/gateway-catalog-fs/src/lib.rs::FileCatalog`, `crates/gateway-registry/src/lib.rs::SkillDependencyGraph`. D/declarative_cli/pipeline.rs uses Registry, ProcessRegistry, A/policy_application.rs PolicyApplication and A/context_application.rs ContextApplication. A/closed_loop.rs ClosedLoop ingests outcomes. | Only [typed Git catalog](catalog-boundaries.md) definitions. Reuse resolution, bounded execution, policy and compilation. A draft grants no capability. |
| M1 · #113 CG-18 #196, CG-20 #201, CG-20C #200 | A/memory.rs MemoryApplication, A/retrieval_pipeline.rs fuse_candidates, A/evaluation.rs profile/export_snapshot/revalidate_snapshot, A/reasoning_strategy.rs select_strategy | Existing scoped store, quality and strategy decisions. Episodic matching and ranking feedback need separate proof. |
| S · #271, #357, #382 | [cg-local and cg-mcp admission](adr/ADR-028-semantic-to-session.md) → LocalApplication → A/sessions/coordinator.rs SessionCoordinator, semantic_session.rs start_semantics. D/local_sessions/trace.rs project reads checkpoint metadata. | A trace projection alone cannot verify a finding. Require the original scoped receipts and #382 redaction evidence. |
| L · #114 CG-21/22 #212/213 | M/learning.rs FingerprintSignal. D/local_sessions/experience.rs record handles operator record-experience and curate-experience for completed verified success, pending admission then validation and record_verified. Separately, cg patterns --scope via D/declarative_cli/patterns_cli.rs inspect_database uses PostgresMemoryStore and PostgresExperienceStore with A/experience_patterns.rs inspect_patterns. | --report reads supplied data. A pattern nominates a candidate. It cannot register a skill. Failure and correction reflection remain open. |
| E · CG-23 #214 | D/declarative_cli/pipeline.rs execute → procedure_cli.rs execute → M/procedure_evaluation.rs counterfactuals and EvaluationBundle evaluate/validate. A/procedure_evaluation.rs simulate_step captures Process and Policy decisions. | File replay trusts supplied snapshots for simulation only. See [trial](#comparison). |
| P · CG-24/25 #215/216 | D/declarative_cli/promotion_cli.rs execute reads via `crates/gateway-registry/src/learned_procedures.rs::LearnedProcedureRegistry::from_journal`. A/procedure_promotion.rs PromotionApplication requires PromotionAuthority and PromotionStore, with D/procedure_promotion_store.rs FilePromotionStore. A/reflex.rs ReflexEngine checks applicability. | Journal inspection cannot issue approval. Reuse lifecycle, canary, rollback and fallback only for eligible procedures. |
| R · CG-26/27 #217/218, #249 | A/model_routing.rs route_invocations_and_execute, A/local_inference.rs LocalInferencePort, D/model_adapters.rs RuntimeModelBinding and `compose.model.yaml` | Routing and model service packaging do not qualify a profile for optimization. |
| T · CG-28 #219 | A/offline_learning.rs assemble_dataset/revalidate_dataset, OfflineTrainingPort and OfflineEvaluationPort with D/cpu_learning.rs CpuOfflineAdapter | [Offline model training](offline-learning.md) supplies a precedent for lineage, not a skill generator. |
| W · CG-28A #176, CG-29/30 #220/221 | A/parallel_execution.rs TaskCapsule, A/worker_fabric.rs dispatch_one, D/durable_workers.rs DurableScheduler, D/worker_fabric.rs ProcessCognitiveWorker. Reference tests in `crates/gateway-daemon/tests/support/epic03_{workers,learning}.rs`. | Reuse bounded scheduling and durable recovery. Reference tests cannot qualify a TSW host. |
| I · #178 #263–265 #268/269 | cg-invoke D/invocation_host/assembly.rs assemble, A/prompt_ir.rs render_invocation_ir, A/output_parsing.rs parse_invocation_output, A/output_verification.rs verify_output, A/invocation_resilience.rs InvocationRun and D/model_adapters.rs AdapterRenderer | [Read-only invocation host](invocation-qualification.md) has bounded proposal scope. Preserve cumulative charging and independent grounding. |
| X · #223 #369, #446 | A/connector_admission.rs ScopedConnectorAdmission and A/reasoning_strategy.rs select_strategy with S and G | Leave connector admission, proactive events, composition, strategy ranking and feedback with their owners. No qualified automatic trigger assumed. |

## Acceptance matrix

Each numbered suffix is the ordered checkbox in the named child. The reuse
IDs above bind it to the inspected source. The level is the minimum proposed
for the missing example. OPEN means work remains with that child. BLOCKED
names a prerequisite. No downstream scenario has current execution evidence.

| Owner.AC | Reuse | Example and remaining proof | Level and status |
| --- | --- | --- | --- |
| #450.1 | G–X | Reconcile every child with source and residual responsibility | CONTRACT · reviewed here |
| #450.2 | E T | Compare frozen cases, disclose unavailable arm and exposure | EXECUTABLE · PARTIAL below |
| #450.3 | G P I | Decide minimal extension and record readiness vetoes | CONTRACT · proposed ADR, review below |
| #451.1 | S L | Verified success, failure or approved correction yields a scoped journal-bound proposal | SHARED_SERVICE · OPEN |
| #451.2 | M1 S I | Replay once, exclude stale, forgotten, revoked and foreign inputs within privacy and spend limits | SHARED_SERVICE · OPEN |
| #451.3 | L M1 | Deny or lose reflection and preserve session and curation authority | SHARED_SERVICE · OPEN |
| #452.1 | M1 L | Exact and related cases return provenance, failure, no match, ambiguity, conflict or stale status | COMPONENT · OPEN |
| #452.2 | M1 G | Recheck at use and exclude injected, forgotten and unauthorized cases across scopes | SHARED_SERVICE · OPEN |
| #452.3 | M1 I | Compare relevance, tokens and latency against existing retrieval | EXECUTABLE · OPEN |
| #453.1 | G L | Reuse equivalent IDs or content, reject cycles and capability growth | COMPONENT · OPEN |
| #453.2 | L M1 | Recurrence yields versioned validated graph and lineage, sparse or contradictory evidence cannot promote | COMPONENT · OPEN |
| #453.3 | G P E | Validate reviewed catalog and current policy, replay and restore approved predecessor | SYSTEM · BLOCKED on review path |
| #454.1 | E T I | Pin variants, splits, seed, provider and trial limits, hide holdout | EXECUTABLE · BLOCKED on #453 and verifier |
| #454.2 | E | Score positive and refusal cases with independent oracles, keep baseline on insufficient gain | SYSTEM · BLOCKED on private split |
| #454.3 | G P I | Deny rule edits, disclosure, leakage and overspend, gate successor | SYSTEM · BLOCKED on adapter admission |
| #455.1 | R I | Compare identical tasks on two admitted profiles with holdout quality, cost, latency and tokens | SYSTEM · BLOCKED on profiles |
| #455.2 | I G | Reject drift, injection, weakened schema, invented authority or wrong profile and recover baseline | EXECUTABLE · OPEN |
| #455.3 | G R | Require reviewed versioned release, stop unsupported providers and hidden tuning | SYSTEM · BLOCKED on qualification |
| #456.1 | S X | Bind an admitted finding to location, cause, expected behavior, patch and independent test, reject contradictions | SYSTEM · BLOCKED on forensic evidence |
| #456.2 | G W | Reject protected or out-of-scope diffs, dependency and secret expansion, prevent self-merge | EXECUTABLE · OPEN |
| #456.3 | S E | Preserve diff digest, base, reviewer and test plan, emit no change for satisfied behavior | EXECUTABLE · OPEN |
| #457.1 | W S | Compare identical limits on real TSW with revision, image, test and cleanup receipts | SYSTEM · BLOCKED on #456 and host |
| #457.2 | W G | Exercise denial, filesystem and network isolation, timeout, exhaustion, cancellation, fencing, restart and uncertain effects | SYSTEM · BLOCKED on host |
| #457.3 | W S | Demonstrate existing worker and session ownership without a second scheduler or installer | SYSTEM · BLOCKED on host |
| #458.1 | E I | Freeze independent report with uncertainty and costs, reject incomplete or negative results | SYSTEM · BLOCKED on trial evidence |
| #458.2 | P G | Deny stale approval, fail canary and verify restoration via procedure or Git owner | SYSTEM · BLOCKED on release owner |
| #458.3 | E W | Deny evaluator and test access, retain rejection audit and unchanged gates | SYSTEM · OPEN |
| #459.1 | E P | Two controlled generations need measured gain on at least one frozen target and zero protected regressions | SYSTEM · BLOCKED on #458 |
| #459.2 | X W I P | Exercise hostile and duplicate input, denial, test drift, model or host outage, budget stop, interruption and rollback | SYSTEM · BLOCKED on integrated path |
| #459.3 | G–X | Reconcile parent, independent review and real environment gates at candidate SHA | SYSTEM · BLOCKED on #451–458 |

Parent acceptance 1 maps to #450, 2 to #451–453, 3 to #454–455 and
#458, 4 to #453–459 and 5 to #459.3. Criterion 4 requires all three outcomes
in an admitted isolated environment — a new skill, measured skill or prompt
improvement and a bounded self-code proposal, including refusal and rollback
evidence. No change is a valid recommendation but cannot satisfy #459.1 alone.

## Comparison

Freeze [these inputs](../tests/fixtures/procedure-evaluation-v1) at Git tree
`6665eb8520e661d6b8d51698879299614ab7a216`. Use CG-23 evaluator v1,
runtime-1, procedure-1 v1, candidate-1. Generate once from two historical
fixtures and use the same 16 snapshots with 14 case kinds for every arm.
Score exact expected outcome by case ID, separately counting activation on
the 12 cases where the oracle prohibits it. SUCCESS, EXECUTION_FAILED and
VERIFICATION_FAILED are excluded from that denominator. Any critical false
positive, wrong outcome or missing kind fails the replay criterion.

| Arm | Exact | Critical false positives | Cost and outcome |
| --- | --- | --- | --- |
| Synthetic no-op, always NOT_APPLICABLE | 3/16 | 0/12 | No proposal, calls, tokens or provider charge. Retains baseline but misses specific refusal reasons. |
| CG procedure replay | 16/16 | 0/12 | No provider calls, tokens or charge. Local deterministic evaluation only. |
| Hermes skill management + Self-Evolution using DSPy GEPA | NOT_RUN | NOT_RUN | No admitted mapping from CG snapshots to a skill task, isolated generator or approved provider budget. Cost and gain unknown. |

The historical pair alone returned 11 for insufficient coverage. Altering the
procedure version caused replay exit 3. Restoring the original bytes recovered
identical output. This tests bundle recovery only. Deployment rollback, latency,
compute cost and independent improvement are unmeasured. Derived cases share a
source and evaluator, so these counts cannot estimate generalization or a
confidence interval for improvement. Never reuse this public set as holdout.

SHA-256 bindings from the manifest and raw stdout follow.

- Procedure `be224c036a0a0addfc7e04d8ea13a142447e95a104494aad786a165169798423`
- Expanded dataset `0c1af4460b6e412b1adb85fe49d4821e014a1c3ebf4443ed7d9d828116dae407`
- Simulation stdout `32196ccf1ea79bc04c89924fae1c9a14365df67b3b7fdd7cb4f1ba633b9601d3`

From the pinned checkout run
`cargo test --locked -p gateway-daemon --test procedure_evaluation_cli`
(two tests passed on Windows). Then run the following Python 3 from the
repository root using the default Cargo target directory.

```python
import hashlib, json, pathlib, subprocess, tempfile
p = pathlib.Path("tests/fixtures/procedure-evaluation-v1")
def cg(*args):
    return subprocess.run(["target/debug/cg", *args], stdout=subprocess.PIPE)
args = ["--json", "--procedure", p/"procedure.json",
        "--dataset", p/"historical.json", "--runtime-version", "runtime-1"]
assert cg("evaluate", *args).returncode == 11
run = cg("simulate", *args)
run.check_returncode()
b = json.loads(run.stdout)
print(hashlib.sha256(run.stdout).hexdigest(), b["report"]["manifest"])
cases = {c["id"]: c["expected"] for c in b["dataset"]["cases"]}
results = {r["id"]: r for r in b["report"]["results"]}
assert cases.keys() == results.keys() and b["report"]["passed"]
negative = set(k for k,v in cases.items() if v not in
               {"SUCCESS","EXECUTION_FAILED","VERIFICATION_FAILED"})
for name, arm in [("retain", dict.fromkeys(cases, "NOT_APPLICABLE")),
                  ("CG", {k:r["outcome"] for k,r in results.items()})]:
    print(name, sum(arm[k] == v for k,v in cases.items()), len(cases),
          sum(name == "CG" and results[k]["activated"] for k in negative),
          len(negative))
with tempfile.TemporaryDirectory() as d:
    f = pathlib.Path(d)/"bundle.json"
    for content, code in [(run.stdout,0),(run.stdout.replace(
            b'"procedure_version":1', b'"procedure_version":2'),3),(run.stdout,0)]:
        f.write_bytes(content)
        replay = cg("replay","--json","--bundle",f)
        assert replay.returncode == code
        if not code:
            assert replay.stdout == run.stdout
```

## External source review

These are source pins for comparison, not a resolved environment.

- [Hermes skill_manage](https://github.com/NousResearch/hermes-agent/blob/3a618461dd2da16efa334b286429d71b8d0cdf17/tools/skill_manager_tool.py)
  stages and applies local skill edits. Its write gate cannot authorize a CG
  registry change. [MIT with credential notice](https://github.com/NousResearch/hermes-agent/blob/3a618461dd2da16efa334b286429d71b8d0cdf17/LICENSE)
  excludes reuse of the project's OAuth client. Local file management itself
  needs no paid inference.
- [Self-Evolution 0.1.0](https://github.com/NousResearch/hermes-agent-self-evolution/blob/f2f35d5e4248820b092d25c17641792577e57f65/pyproject.toml)
  declares MIT and Python 3.10+ with DSPy 3.5 to below 4.
  [Skill search](https://github.com/NousResearch/hermes-agent-self-evolution/blob/f2f35d5e4248820b092d25c17641792577e57f65/evolution/skills/evolve_skill.py)
  uses dspy.GEPA with a budget callback. It can propose variants from feedback.
  [Prompt and code experiments](https://github.com/NousResearch/hermes-agent-self-evolution/blob/f2f35d5e4248820b092d25c17641792577e57f65/README.md)
  have separate checkers and provide no CG runtime integration.
- [DSPy 3.5.0 distribution](https://pypi.org/project/dspy/3.5.0/) requires
  GEPA 0.1.4 to below 0.2 on Python below 3.15. Review pins
  [DSPy MIT](https://github.com/stanfordnlp/dspy/blob/4e9db7a83e71e4c36315a2402ae7ffd0c6493404/LICENSE)
  and [GEPA 0.1.4 MIT](https://github.com/gepa-ai/gepa/blob/8b0ce6cd99a234f6b74daf37558a2ac0ce18f975/LICENSE).
  Preserve notices and verify artifact hashes, transitive licenses and model
  terms before adoption. The [DSPy tag metadata](https://github.com/stanfordnlp/dspy/blob/4e9db7a83e71e4c36315a2402ae7ffd0c6493404/pyproject.toml)
  says 3.4.1. Resolve source to wheel provenance before relying on that tag.

For #454, freeze one shared skill task and evaluator, with a deterministic
mapping for all three arms. Use [ADR-030](adr/ADR-030-artifact-evolution.md)
for independent splits and thresholds. Pin provider, model, rates, retention,
cache and region before dispatch. Sum input and output tokens times respective
rates across proposer, task, reflection and judge calls plus compute charges.
Remote calls risk exposing skill text, examples, traces and failures. Require
approved minimized inputs and restricted logging or use admitted local compute.
No provider or price was selected.

## Readiness review

Three independent agent investigations and mutual challenge at the pinned
source revision. Classifications cover source and requirements only.

| Claim | Owner and finding | Challenge and disposition |
| --- | --- | --- |
| P1–P4, P6 · #450.1–3 | Product VERIFIED #449 scope and #451–459 criteria | Architecture and QA confirmed the gain requirement in #459.1. A safe no-change does not qualify the parent. |
| D1–D4 · #450.1,3 | Architecture VERIFIED L, E, P and T source boundaries | Product and QA limited success-only recording to the operator path. Offline negative evidence remains valid. Journal reads prove no installed promotion. |
| Q1–Q2 · #450.2 | QA VERIFIED replay oracle and expected CLI behavior in [test source](../crates/gateway-daemon/tests/procedure_evaluation_cli.rs). Lead executed comparison above. | Product and architecture separated synthetic abstention from correct classification and withheld holdout credit. |
| P5, D5, Q3 · #450.2–3 | All UNKNOWN incremental adapter value | BLOCKED for #454 until the verifier and provider owners supply the missing evidence. |

The same three agents reviewed the documentation after the trial. QA independently
checked the CLI counts and digests against the pinned source. The lead ran the
file recovery sequence. Product clarified the three required demonstrations and
architecture clarified that each generation needs separate authority.

Consensus favors existing CG plus a deferred proposal port. The lead concurs.
No dissent on the bounded decision. Agent reviews supply no independent human
sign-off. The maintainer accepted [ADR-030 for session reflection](adr/ADR-030-artifact-evolution.md#session-reflection-decision)
on 2027-01-02. **Downstream readiness BLOCKED** pending key-user
acceptance of proposal and no-change behavior and owner confirmation
of #451 source eligibility, #452 scope and #453 draft identity. Start those
reviews first. Gate #454–455 on that foundation, #457 on #456 and explicit
TSW admission, #458 on comparable receipts and #459 on independent review.

For #459 run `python3 tests/scripts/quality-gate.py` and the relevant integrated
environment, architecture, security and coverage checks on the final revision.
Full qualification, installed clients, live services and TSW are NOT_RUN here.
