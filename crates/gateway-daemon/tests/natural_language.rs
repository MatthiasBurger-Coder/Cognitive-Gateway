//! COMPONENT. Only the local inference response and admitted authority are synthetic.
use gateway_application::{
    completeness::*, interpretation::*, interpretation_adapters::SemanticProposalHost,
    local_inference::*, natural_language::*,
};
use gateway_daemon::natural_language::*;
use gateway_domain::{interpretation::*, *};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::Cell;

fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn suite() -> Value {
    serde_json::from_str(include_str!(
        "../../../models/suites/natural-language-v1.json"
    ))
    .unwrap()
}
fn pin() -> ModelPin {
    ModelPin {
        id: "test-local".into(),
        version: "v1".into(),
        artifact_digest: format!("sha256:{}", digest("artifact")),
        template_digest: format!("sha256:{}", digest("template")),
    }
}

struct Replay<'a> {
    text: &'a str,
    answer: Option<Value>,
    calls: Cell<usize>,
    changed: Cell<bool>,
    expire: bool,
}
impl LocalInferencePort for Replay<'_> {
    fn infer(
        &self,
        req: &LocalInferenceRequest,
    ) -> Result<LocalInferenceProposal, LocalInferenceError> {
        self.calls.set(self.calls.get() + 1);
        assert_eq!(req.prompt, self.text);
        let spec = match req.output_contract.as_str() {
            "ordinary-candidate/1.0" => serde_json::from_str(include_str!(
                "../../../models/suites/ordinary-candidate-v1.json"
            ))
            .unwrap(),
            _ => suite(),
        };
        assert_eq!(req.output_schema, spec["output_schema"]);
        assert_eq!(req.input_contract, spec["input_contract"]);
        assert_eq!(req.output_contract, spec["output_contract"]);
        assert_eq!(req.role, "semantic-interpreter");
        self.changed.set(self.expire);
        Ok(LocalInferenceProposal {
            schema_version: "1.0".into(),
            kind: "proposal".into(),
            model_id: pin().id,
            artifact_digest: pin().artifact_digest,
            metrics: json!({}),
            proposal: self
                .answer
                .clone()
                .ok_or(LocalInferenceError::Unavailable)?,
            provenance: LocalInferenceProvenance {
                model_version: pin().version,
                runtime: "test".into(),
                runtime_version: "1".into(),
                runtime_configuration: json!({}),
                prompt_version: spec["id"].as_str().unwrap().into(),
                template_digest: pin().template_digest,
                system_digest: format!("sha256:{}", digest(spec["system"].to_string())),
                input_contract: req.input_contract.clone(),
                output_contract: req.output_contract.clone(),
            },
        })
    }
}

// One independently approved pair, established before inference. No provider
// output or test authority can populate a field of the resulting task.
struct Authority<'a> {
    binding: InterpretationBinding,
    receipt: Option<String>,
    changed: &'a Cell<bool>,
    allowed: bool,
}
fn receipt(binding: &InterpretationBinding, text: &str, task: &str) -> String {
    digest(serde_json::to_vec(&(binding, text, task)).unwrap())
}
impl UtteranceAuthority for Authority<'_> {
    fn confirms(&self, b: &InterpretationBinding, text: &str, canonical: &str) -> bool {
        self.receipt.as_ref() == Some(&receipt(b, text, canonical))
    }
}
impl SemanticProposalHost for Authority<'_> {
    fn validate_meaning(&self, t: &SemanticTaskIR, b: &CompletenessResult) -> bool {
        b.is_complete()
            && b.decisions[0].resolution.require_resolved()
                == Ok(&InterpretationValue::Target(t.data().target.clone()))
    }
    fn validate_permissions(&self, _: &SemanticTaskIR, _: &CompletenessResult) -> bool {
        self.allowed
    }
}
impl InterpretationHost for Authority<'_> {
    fn authenticate(&self, b: &InterpretationBinding) -> Result<(), InterpretationError> {
        (b == &self.binding)
            .then_some(())
            .ok_or(InterpretationError::Admission)
    }
    fn validate_basis(&self, _: &InterpretationPin, _: UnixTimestamp) -> bool {
        !self.changed.get()
    }
    fn validate_fact(
        &self,
        _: &InterpretationFact,
        _: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        Ok(())
    }
    fn validate_projection(&self, c: &InterpretationContextData) -> bool {
        c.binding == self.binding
    }
    fn validate_query(&self, _: &InterpretationBinding, q: &InterpretationQuery) -> bool {
        matches!(
            q.expression,
            ReferenceExpression::Entity(EntityQuery::Alias { .. })
        )
    }
}
impl CompletenessHost for Authority<'_> {
    fn validate_requirements(
        &self,
        _: &InterpretationBinding,
        _: &ContentDigest,
        f: &[SemanticField],
    ) -> bool {
        f.len() == 1 && f[0].requirement == SemanticFieldRequirement::Mandatory
    }
}
impl SemanticReferenceValidator for Authority<'_> {
    fn validate(
        &self,
        _: &SemanticTaskData,
        r: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        assert_eq!(r.scope, self.binding.scope);
        Ok(())
    }
}

fn capture(text: &str) -> InterpretationContextData {
    let mut d: InterpretationContextData = serde_json::from_str(include_str!(
        "../../../tests/fixtures/interpretation-v1/alias.json"
    ))
    .unwrap();
    d.binding.input.digest = ContentDigest::new(digest(text)).unwrap();
    d.basis_refs[0] = d.binding.input.clone();
    d.aliases[1].label = NonEmptyText::new("versand").unwrap();
    d
}
fn catalog(d: &InterpretationContextData) -> Vec<SemanticTaskIR> {
    let base = include_str!("../../../tests/fixtures/semantic-task-v1/minimal.json")
        .replace("project-x", "project-p")
        .replace("task-inspect", "task")
        .replace("ArtifactInspection", "ServiceReport");
    let mut tasks = vec![];
    for alias in &d.aliases {
        let InterpretationValue::Target(t) = &alias.fact.value else {
            unreachable!()
        };
        for (kind, outcome, description) in [
            (
                SemanticTaskType::Analyze,
                "performance",
                "Analyze performance",
            ),
            (SemanticTaskType::Inspect, "properties", "Report properties"),
        ] {
            let mut data = SemanticTaskIR::from_json(&base).unwrap().data().clone();
            data.task_type = kind;
            data.target = t.clone();
            data.goal.description = description.into();
            data.goal.outcome = ReferenceId::new(outcome).unwrap();
            tasks.push(SemanticTaskIR::new(data).unwrap());
        }
    }
    tasks
}
fn proposal(action: &str, target: &str) -> Value {
    json!({"action":action,"target":target,"ambiguous":false})
}

fn ordinary_profile(data: &InterpretationContextData) -> candidate::CandidateProfile {
    candidate::CandidateProfile {
        kind: TargetKind::Service,
        output: SemanticOutputContract {
            schema: ResolvedReference {
                id: ReferenceId::new("report").unwrap(),
                scope: data.binding.scope.clone(),
                contract: ReferenceId::new("cg.output-schema").unwrap(),
                contract_version: SchemaVersion::V1,
                revision: ReferenceId::new("r1").unwrap(),
                digest: ContentDigest::new(digest("report")).unwrap(),
            },
        },
    }
}

fn ordinary_capture(text: &str, ambiguous: bool) -> InterpretationContextData {
    let mut data = capture(text);
    for label in ["Suche in der Kundenliste", "customer search", "IR"] {
        let mut alias = data.aliases[0].clone();
        alias.label = NonEmptyText::new(label).unwrap();
        data.aliases.push(alias);
    }
    if text == "Inspect the payments." {
        data.aliases[1].label = NonEmptyText::new("the payments").unwrap();
    }
    if ambiguous {
        data.aliases[1].label = data.aliases[0].label.clone();
    }
    data
}

#[test]
fn dynamic_validation_rebuilds_source_and_evidence_without_execution_authority() {
    let text = "Inspect payments without pushing.";
    let candidate::CandidateOutcome::Proposed { task, basis } =
        ordinary(text, proposal("inspect", "payments"), false).unwrap()
    else {
        panic!()
    };
    let data = ordinary_capture(text, false);
    let at = UnixTimestamp::new(101);
    let changed = Cell::new(false);
    let host = Authority {
        binding: data.binding.clone(),
        receipt: None,
        changed: &changed,
        allowed: true,
    };
    let profile = ordinary_profile(&data);
    let ctx = InterpretationContext::admit(data, &host, at).unwrap();
    let validate =
        |host: &Authority, source: &str, task: &SemanticTaskIR, basis: &CompletenessResult| {
            profile.validate(
                host,
                &ctx,
                at,
                source,
                None,
                (Box::new(task.clone()), basis),
            )
        };
    let proof = validate(&host, text, &task, &basis).unwrap();
    assert!(
        matches!(&proof, Outcome::Validated {task: checked, revision, capture_digest, input}
        if checked == &task && revision == &basis.clarification.semantic_revision
        && capture_digest.as_str() == ctx.digest() && input == &host.binding.input)
    );
    assert!(task.data().capability_requirements.is_empty());
    assert!(task.data().process.is_none());
    assert!(!host.confirms(&host.binding, text, &task.to_canonical_json().unwrap()));
    assert!(validate(&host, "Inspect payments.", &task, &basis).is_err());
    let mut altered = task.data().clone();
    altered.inputs.clear();
    assert!(validate(&host, text, &SemanticTaskIR::new(altered).unwrap(), &basis).is_err());
    let other = proposed("Inspect versand without pushing.", "inspect", "versand");
    assert!(validate(&host, text, &other, &basis).is_err());
    for fault in 0..5 {
        let mut stale = basis.clone();
        match fault {
            0 => stale.clarification.binding.request = ReferenceId::new("other").unwrap(),
            1 => stale.clarification.binding.scope = ContextScopeId::new("other").unwrap(),
            2 => stale.clarification.semantic_revision = ContentDigest::new(digest("old")).unwrap(),
            3 => stale.clarification.capture_digest = digest("foreign"),
            _ => stale.decisions.clear(),
        }
        assert!(validate(&host, text, &task, &stale).is_err());
    }
    changed.set(true);
    assert!(validate(&host, text, &task, &basis).is_err());
    changed.set(false);
    let denied = Authority {
        allowed: false,
        ..host
    };
    assert!(validate(&denied, text, &task, &basis).is_err());
}

fn ordinary(
    text: &str,
    answer: Value,
    ambiguous: bool,
) -> Result<candidate::CandidateOutcome, Rejection> {
    let data = ordinary_capture(text, ambiguous);
    let replay = Replay {
        text,
        answer: Some(answer),
        calls: Cell::new(0),
        changed: Cell::new(false),
        expire: false,
    };
    let authority = Authority {
        binding: data.binding.clone(),
        receipt: None,
        changed: &replay.changed,
        allowed: false,
    };
    let profile = ordinary_profile(&data);
    let at = UnixTimestamp::new(101);
    let ctx = InterpretationContext::admit(data, &authority, at).unwrap();
    let result = profile.propose(&authority, &ctx, at, text, &replay, &pin());
    assert_eq!(replay.calls.get(), 1);
    result
}

#[test]
fn model_cannot_choose_between_two_valid_operand_spans() {
    let text = "Inspect the payments.";
    let candidate::CandidateOutcome::Proposed { task, basis } =
        ordinary(text, proposal("inspect", "payments"), false).unwrap()
    else {
        panic!()
    };
    let data = ordinary_capture(text, false);
    let at = UnixTimestamp::new(101);
    let host = Authority {
        binding: data.binding.clone(),
        receipt: None,
        changed: &Cell::new(false),
        allowed: true,
    };
    let profile = ordinary_profile(&data);
    let ctx = InterpretationContext::admit(data, &host, at).unwrap();
    assert!(matches!(
        profile.validate(&host, &ctx, at, text, None, (task, &basis)),
        Err(Rejection::AmbiguousInput)
    ));
}

fn proposed(text: &str, action: &str, target: &str) -> SemanticTaskIR {
    let candidate::CandidateOutcome::Proposed { task, basis } =
        ordinary(text, proposal(action, target), false).unwrap()
    else {
        panic!("expected a grounded candidate")
    };
    assert!(basis.is_complete());
    assert_eq!(
        basis.decisions[0].resolution.require_resolved(),
        Ok(&InterpretationValue::Target(task.data().target.clone()))
    );
    let data = ordinary_capture(text, false);
    let at = UnixTimestamp::new(101);
    let host = Authority {
        binding: data.binding.clone(),
        receipt: None,
        changed: &Cell::new(false),
        allowed: true,
    };
    let profile = ordinary_profile(&data);
    let ctx = InterpretationContext::admit(data, &host, at).unwrap();
    let Outcome::Validated { task, .. } = profile
        .validate(&host, &ctx, at, text, None, (task, &basis))
        .unwrap()
    else {
        panic!()
    };
    *task
}

#[test]
fn unseen_bilingual_requests_build_the_same_candidate_without_a_registered_task() {
    let de = proposed(
        "Kannst du die Suche in der Kundenliste beschleunigen, ohne die API zu ändern?",
        "optimize",
        "Suche in der Kundenliste",
    );
    for (text, label) in [
        (
            "Optimiere bitte die Suche in der Kundenliste ohne die API zu ändern.",
            "Suche in der Kundenliste",
        ),
        (
            "Could you speed up customer search without changing the API?",
            "customer search",
        ),
        (
            "Please make customer search faster without changing the API.",
            "customer search",
        ),
        (
            "Could you kindly improve the performance of customer search without changing the API?",
            "customer search",
        ),
        (
            "Würden Sie bitte die Geschwindigkeit von customer search verbessern, ohne die API zu ändern?",
            "customer search",
        ),
    ] {
        assert_eq!(
            de.to_canonical_json().unwrap(),
            proposed(text, "optimize", label)
                .to_canonical_json()
                .unwrap()
        );
    }
    assert_eq!(de.data().task_type, SemanticTaskType::Modify);
    assert_eq!(de.data().target.reference.id.as_str(), "A");
    assert_eq!(de.data().inputs.len(), 1);
    assert_eq!(de.data().inputs[0].role.as_str(), "preserve-api");
    let both = proposed(
        "Beschleunige payments ohne Push und ohne die API zu ändern.",
        "optimize",
        "payments",
    );
    assert_eq!(both.data().inputs.len(), 2);
    assert_eq!(
        both,
        proposed(
            "Speed up payments without changing the API and without pushing.",
            "optimize",
            "payments"
        )
    );
    let no_push = proposed("Prüfe payments ohne Push.", "inspect", "payments");
    assert_eq!(
        no_push,
        proposed("Check payments without pushing.", "inspect", "payments")
    );
    assert_eq!(no_push.data().inputs[0].role.as_str(), "no-push");
    assert_eq!(
        no_push.data().inputs[0].value,
        SemanticInputValue::Literal(TypedValue::Boolean(true))
    );
    let inspect = proposed("Inspect payments.", "inspect", "payments");
    assert_ne!(inspect, no_push);
    assert_ne!(
        inspect.data().target,
        proposed("Inspect versand.", "inspect", "versand")
            .data()
            .target
    );
    assert_ne!(
        inspect.data().task_type,
        proposed("Analyze payments.", "analyze", "payments")
            .data()
            .task_type
    );
}

#[test]
fn json_question_has_no_invented_restriction_or_change() {
    let task = proposed("Liefert die IR JSON?", "asks_json", "IR");
    assert_eq!(
        task,
        proposed("Does the IR return JSON?", "asks_json", "IR")
    );
    assert_eq!(task.data().task_type, SemanticTaskType::Inspect);
    assert_eq!(task.data().goal.outcome.as_str(), "json-output");
    assert!(task.data().inputs.is_empty() && task.data().constraints.is_empty());
}

#[test]
fn ordinary_speech_acts_keep_unresolved_references_and_explicit_restrictions() {
    for (text, intent, reference, limits) in [
        ("Wie meinst du das?", "question", "conversation", vec![]),
        (
            "Wenn ich das hier eingebe, was kommt dann raus?",
            "question",
            "conversation",
            vec![],
        ),
        (
            "What do you mean by that?",
            "question",
            "conversation",
            vec![],
        ),
        ("Why does this not work?", "analyze", "conversation", vec![]),
        (
            "Warum funktioniert das nicht?",
            "analyze",
            "conversation",
            vec![],
        ),
        ("What is a compiler?", "question", "unspecified", vec![]),
        (
            "Mach das schneller, ohne Push!",
            "optimize",
            "conversation",
            vec!["no-push"],
        ),
        ("Make it faster.", "optimize", "conversation", vec![]),
        ("Inspect it.", "inspect", "conversation", vec![]),
        ("Prüfe das.", "inspect", "conversation", vec![]),
        ("Implementiere #517.", "implement", "issue", vec![]),
        ("Please implement #932.", "implement", "issue", vec![]),
        ("Ohne Push!", "restriction", "current_task", vec!["no-push"]),
        (
            "Without pushing.",
            "restriction",
            "current_task",
            vec!["no-push"],
        ),
        ("Ohne Push?", "question", "unspecified", vec![]),
    ] {
        let answer = json!({"action":"unknown","target":null,"ambiguous":true});
        let Ok(candidate::CandidateOutcome::Advisory(hint)) = ordinary(text, answer, false) else {
            panic!("{text}");
        };
        assert_eq!((hint.intent, hint.reference), (intent, reference), "{text}");
        assert_eq!(hint.restrictions, limits, "{text}");
    }
    let Ok(candidate::CandidateOutcome::Advisory(hint)) =
        ordinary("Inspect invented.", proposal("inspect", "invented"), false)
    else {
        panic!("source name should remain unresolved");
    };
    assert_eq!(hint.reference, "unknown_target");
    for text in [
        "Implementiere #517 nicht.",
        "Do not implement #517.",
        "Implement #0.",
        "`Implement #517.`",
    ] {
        assert!(matches!(
            ordinary(text, proposal("unknown", "payments"), false),
            Err(Rejection::UnsupportedIntent)
        ));
    }
}

#[test]
fn unclear_targets_need_clarification_and_invented_proposals_fail_closed() {
    let answer = json!({"action":"unknown","target":null,"ambiguous":true});
    assert!(matches!(
        ordinary("Prüfe.", answer, false),
        Ok(candidate::CandidateOutcome::ClarifyTarget)
    ));
    let Ok(candidate::CandidateOutcome::Advisory(hint)) = ordinary(
        "Inspect payments without pushing.",
        proposal("inspect", "payments"),
        true,
    ) else {
        panic!("ambiguous evidence must retain source intent");
    };
    assert_eq!(hint.intent, "inspect");
    assert_eq!(hint.reference, "ambiguous_target");
    assert_eq!(hint.restrictions, ["no-push"]);
    for (text, answer) in [
        ("Inspect payments.", proposal("inspect", "B")),
        (
            "Inspect payments without pushing.",
            proposal("inspect", "payments without pushing"),
        ),
        (
            "Inspect payments.",
            json!({"action":"inspect","target":"payments","ambiguous":false,"approval_digest":digest("approved")}),
        ),
        ("Inspect thepayments.", proposal("inspect", "payments")),
        (
            "Inspect payments.",
            json!({"action":"inspect","target":"payments","ambiguous":false,"status":"validated"}),
        ),
        (
            "Inspect payments.",
            json!({"action":"inspect","target":"payments","ambiguous":false,"id":"B"}),
        ),
        ("Inspect payments.", proposal("optimize", "payments")),
        ("Deploy payments.", proposal("unknown", "payments")),
        ("Delete payments.", proposal("inspect", "payments")),
        ("Do not inspect payments.", proposal("inspect", "payments")),
        (
            "Please improve the security of payments without pushing.",
            proposal("optimize", "payments"),
        ),
        (
            "Würdest du payments bitte nicht optimieren?",
            proposal("optimize", "payments"),
        ),
        (
            "Prüfe payments ohne Tests.",
            proposal("inspect", "payments"),
        ),
        (
            "Inspect payments and push.",
            proposal("inspect", "payments"),
        ),
    ] {
        assert!(
            matches!(
                ordinary(text, answer, false),
                Err(Rejection::InvalidMeaning | Rejection::UnsupportedIntent)
            ),
            "{text}"
        );
    }
}

#[derive(Default)]
struct Fault {
    ambiguous_alias: bool,
    expire: bool,
    bad_pin: bool,
    deny: bool,
    bad_capture: bool,
}

fn run(
    text: &str,
    answer: Option<Value>,
    approval: Option<(&str, usize)>,
    fault: Fault,
) -> Outcome {
    let mut data = capture(text);
    let tasks = catalog(&data);
    let sources: Vec<_> = tasks
        .iter()
        .map(|t| gateway_cgsl::serialize(t).unwrap())
        .collect();
    if fault.ambiguous_alias {
        data.aliases[1].label = data.aliases[0].label.clone();
    }
    let replay = Replay {
        text,
        answer,
        calls: Cell::new(0),
        changed: Cell::new(false),
        expire: fault.expire,
    };
    let authority = Authority {
        binding: data.binding.clone(),
        changed: &replay.changed,
        allowed: !fault.deny,
        receipt: approval.map(|(approved, index)| {
            receipt(
                &data.binding,
                approved,
                &tasks[index].to_canonical_json().unwrap(),
            )
        }),
    };
    let mut model = pin();
    if fault.bad_pin {
        model.version = "untrusted".into();
    }
    let host = GroundedHost::from_cgsl(
        &authority,
        &replay,
        model,
        &sources.iter().map(String::as_bytes).collect::<Vec<_>>(),
    )
    .unwrap();
    let at = UnixTimestamp::new(101);
    let ctx = InterpretationContext::admit(data, &host, at).unwrap();
    let lookup = CapturedInterpretationLookup::default();
    let validator = CompletenessValidator {
        resolver: DeterministicInterpretationResolver {
            host: &host,
            registry: &lookup,
            project: &lookup,
        },
    };
    let req = Submission {
        version: SchemaVersion::V1,
        command_id: ctx.binding().request.clone(),
        correlation_id: ReferenceId::new("trace").unwrap(),
        scope: ctx.binding().scope.clone(),
        capture_digest: if fault.bad_capture {
            ctx.binding().input.digest.clone()
        } else {
            ContentDigest::new(ctx.digest()).unwrap()
        },
        text: text.into(),
    };
    let response = validator.submit_text(&ctx, req, at, None);
    assert_eq!(replay.calls.get(), usize::from(!fault.bad_capture));
    assert!(!serde_json::to_string(&response).unwrap().contains(text));
    response.outcome
}

#[test]
fn bilingual_paraphrases_preserve_meaning_and_distinguish_action_and_target() {
    let mut ids = vec![];
    for (i, target) in ["payments", "versand"].iter().enumerate() {
        for (j, (action, en, de)) in [
            (
                "analyze",
                format!("How is {target} performing?"),
                format!("Wie steht es um die Leistung von {target}?"),
            ),
            (
                "inspect",
                format!("Tell me the properties of {target}."),
                format!("Welche Eigenschaften hat {target}?"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut results = vec![];
            for text in [&en, &de, &en] {
                let out = run(
                    text,
                    Some(proposal(action, target)),
                    Some((text, i * 2 + j)),
                    Fault::default(),
                );
                let Outcome::Validated { task, .. } = out else {
                    panic!("{out:?}")
                };
                results.push(task.to_canonical_json().unwrap());
            }
            assert!(results.windows(2).all(|p| p[0] == p[1]));
            ids.push(results.remove(0));
        }
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
}

#[test]
fn same_plausible_proposal_cannot_replace_independent_whole_input_evidence() {
    let original = "Analyze the performance of payments.";
    for (text, approval) in [
        (
            "Do not analyze the performance of payments.",
            Some((original, 0)),
        ),
        (
            "Analyze the performance of payments. Delete it.",
            Some((original, 0)),
        ),
        ("Inspect payments.", Some(("Inspect payments.", 1))),
        (original, Some((original, 2))),
        (original, None),
    ] {
        assert!(matches!(
            run(
                text,
                Some(proposal("analyze", "payments")),
                approval,
                Fault::default()
            ),
            Outcome::Rejected {
                reason: Rejection::InvalidMeaning
            }
        ));
    }
}

#[test]
fn model_failures_and_basis_changes_fail_closed() {
    let text = "Analyze payments.";
    let good = proposal("analyze", "payments");
    for (answer, fault, reason) in [
        (None, Fault::default(), Rejection::Unavailable),
        (
            Some(json!({"action":"analyze","target":"payments","ambiguous":false,"consent":true})),
            Fault::default(),
            Rejection::InvalidMeaning,
        ),
        (
            Some(proposal("analyze", "versand")),
            Fault::default(),
            Rejection::InvalidMeaning,
        ),
        (
            Some(json!({"action":"unknown","target":null,"ambiguous":true})),
            Fault::default(),
            Rejection::AmbiguousInput,
        ),
        (
            Some(good.clone()),
            Fault {
                bad_pin: true,
                ..Default::default()
            },
            Rejection::InvalidMeaning,
        ),
        (
            Some(good.clone()),
            Fault {
                bad_capture: true,
                ..Default::default()
            },
            Rejection::BindingMismatch,
        ),
        (
            Some(good.clone()),
            Fault {
                expire: true,
                ..Default::default()
            },
            Rejection::InvalidContext,
        ),
        (
            Some(good),
            Fault {
                deny: true,
                ..Default::default()
            },
            Rejection::InvalidMeaning,
        ),
    ] {
        let Outcome::Rejected { reason: actual } = run(text, answer, Some((text, 0)), fault) else {
            panic!("expected rejection")
        };
        assert_eq!(actual, reason);
    }
}

#[test]
fn ambiguous_alias_requires_clarification_even_with_approved_task() {
    let text = "Analyze payments.";
    let out = run(
        text,
        Some(proposal("analyze", "payments")),
        Some((text, 0)),
        Fault {
            ambiguous_alias: true,
            ..Default::default()
        },
    );
    let Outcome::Clarification { questions, .. } = out else {
        panic!("{out:?}")
    };
    assert_eq!(questions[0].reason, SemanticGapReason::AmbiguousReference);
}

#[test]
fn invalid_or_duplicate_profiles_are_refused_before_inference() {
    let d = capture("input");
    let replay = Replay {
        text: "",
        answer: None,
        calls: Cell::new(0),
        changed: Cell::new(false),
        expire: false,
    };
    let authority = Authority {
        binding: d.binding.clone(),
        receipt: None,
        changed: &replay.changed,
        allowed: false,
    };
    let src = gateway_cgsl::serialize(&catalog(&d)[0]).unwrap();
    for sources in [
        vec![b"bad".as_slice()],
        vec![src.as_bytes(), src.as_bytes()],
    ] {
        assert!(matches!(
            GroundedHost::from_cgsl(&authority, &replay, pin(), &sources),
            Err(Rejection::InvalidMeaning)
        ));
    }
    assert_eq!(replay.calls.get(), 0);
}

#[cfg(unix)]
#[test]
fn admitted_stdio_and_cli_share_interpretation_without_starting_sessions() {
    use std::{
        fs,
        io::{BufRead, BufReader, Read, Write},
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };
    let text = "How is payments performing?";
    let mut data = capture(text);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let until = UnixTimestamp::new(at + 600);
    data.expires_at = until;
    for f in &mut data.relevant_facts {
        f.valid_until = until
    }
    for a in &mut data.aliases {
        a.fact.valid_until = until
    }
    let task = catalog(&data).remove(0);
    let shape = serde_json::to_value(&task).unwrap();
    for r in [
        &shape["target"]["reference"],
        &shape["output_contract"]["schema"],
    ] {
        data.basis_refs
            .push(serde_json::from_value(r.clone()).unwrap());
    }
    let authority = Authority {
        binding: data.binding.clone(),
        receipt: None,
        changed: &Cell::new(false),
        allowed: false,
    };
    let ctx =
        InterpretationContext::admit(data.clone(), &authority, UnixTimestamp::new(at)).unwrap();
    let dir = std::env::temp_dir().join(format!("cg-text-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("admission.json");
    let request = dir.join("request.json");
    let scope = json!({"workspace_id":"workspace","project_id":"project","binding_id":"binding"});
    let mut config = json!({"schema_version":1,"mappings":[{"repository":dir,"scope":scope,"canonical_scope":"project-p",
        "session_id":"client","principal":"operator","revision":"r1","resources":[],
        "natural_language":{"capture":data,"cgsl":gateway_cgsl::serialize(&task).unwrap(),
        "approval_digest":receipt(&data.binding,text,&task.to_canonical_json().unwrap())}}]});
    let input = json!({"schema_version":"1.0","operation":"text.submit","scope":scope,
        "input":{"version":"1.0","scope":"project-p","command_id":"request","correlation_id":"trace","capture_digest":ctx.digest(),"text":text}});
    fs::write(&request, input.to_string()).unwrap();
    fs::write(&file, config.to_string()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let args = [
        "--client-name",
        "codex",
        "--client-version",
        "1.0",
        "--principal",
        "operator",
        "--workspace",
        "workspace",
        "--project",
        "project",
        "--binding",
        "binding",
        "--admission",
        file.to_str().unwrap(),
        "--cwd",
        dir.to_str().unwrap(),
        "--repository",
        dir.to_str().unwrap(),
        "--session",
        "client",
    ];
    let mut check = Command::new(env!("CARGO_BIN_EXE_cg-local"));
    check.env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        check.env("LLVM_PROFILE_FILE", profile);
    }
    let report = check.arg("--check").args(args).output().unwrap();
    assert!(report.status.success(), "{report:?}");
    let health: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(health["text_schema_version"], "1.0");
    assert!(health.get("session_schema_version").is_none());

    let mut cli = Command::new(env!("CARGO_BIN_EXE_cg-local"));
    cli.args(["--operation", "text.submit"]);
    let mut invoke = Command::new(env!("CARGO_BIN_EXE_cg-invoke"));
    invoke.arg("--submit-text");
    let mut expected = Value::Null;
    for command in [&mut cli, &mut invoke] {
        command.env_clear();
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        let out = command
            .args(args)
            .arg("--request")
            .arg(&request)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            result["result"]["outcome"]["reason"], "UNAVAILABLE",
            "{result}"
        );
        assert_eq!(result["trace"]["model"], "unconfigured");
        assert_eq!(result["trace"]["reason"], "UNAVAILABLE");
        assert_eq!(result["trace"]["metrics"]["model_calls"], 0);
        if !expected.is_null() {
            assert_eq!(result, expected)
        }
        expected = result;
    }

    let run = |enabled: bool, model: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cg-mcp"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut id = 0;
        let mut rpc = |method: &str, params: Value| {
            id += 1;
            writeln!(
                stdin,
                "{}",
                json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
            )
            .unwrap();
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            let result: Value = serde_json::from_str(&line).unwrap();
            assert!(!line.contains(text));
            if id == 1 {
                writeln!(
                    stdin,
                    "{}",
                    json!({"jsonrpc":"2.0","method":"notifications/initialized"})
                )
                .unwrap();
            }
            result
        };
        rpc(
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"codex","version":"1.0"}}),
        );
        let name = "cg_text_submit_v1";
        assert_eq!(
            enabled,
            rpc("tools/list", json!({}))["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == name)
        );
        assert_eq!(
            rpc("tools/call", json!({"name":"invoke","arguments":input}))["error"]["code"],
            -32602
        );
        if !enabled {
            assert_eq!(
                rpc("tools/call", json!({"name":name,"arguments":input}))["error"]["code"],
                -32602
            );
            drop(stdin);
            assert!(child.wait().unwrap().success());
            return;
        }
        let mut call = |args: &Value| {
            rpc("tools/call", json!({"name":name,"arguments":args}))["result"]["structuredContent"]
                .clone()
        };
        for (field, v) in [
            ("operation", json!("session.start")),
            ("schema_version", json!("2.0")),
            ("scope", json!({})),
            ("principal", json!("owner")),
        ] {
            let mut bad = input.clone();
            bad[field] = v;
            assert!(call(&bad)["result"].is_null());
        }
        let mut bad = input.clone();
        bad["input"]["text"] = json!("x".repeat(4097));
        assert!(call(&bad)["result"].is_null());
        bad["input"]["text"] = json!("Bearer FAKE_CREDENTIAL");
        assert!(call(&bad)["result"].is_null());
        bad["input"]["text"] = json!("different");
        assert_eq!(
            call(&bad)["result"]["outcome"]["reason"],
            "BINDING_MISMATCH"
        );
        let mut start = input.clone();
        start["start_session"] = json!(true);
        let result = call(&input);
        if model {
            assert_eq!(
                result["result"]["outcome"]["status"], "validated",
                "{result}"
            );
            assert_eq!(result["trace"]["model"], "pin_verified");
            assert_eq!(
                result["trace"]["semantic_revision"],
                result["result"]["outcome"]["revision"]
            );
            let denied = call(&start);
            let trace = &denied["trace"];
            assert_eq!(trace["command_id"], "request");
            assert_eq!(trace["correlation_id"], "trace");
            assert_eq!(trace["stage"], "session");
            assert_eq!(trace["reason"], "CG_UNSUPPORTED_CAPABILITY");
            assert_eq!(trace["metrics"]["start_requests"], 1);
            assert!(trace["inspect"].is_null());
            assert!(!denied.to_string().contains("payments"));
            assert!(denied.to_string().len() < 2048);
            let clarification = call(&start);
            assert_eq!(
                clarification["trace"]["reason"], "SEM_UNKNOWN_ENTITY",
                "{clarification}"
            );
            assert_eq!(clarification["trace"]["metrics"]["questions"], 1);
            assert_eq!(clarification["trace"]["metrics"]["start_requests"], 0);
            assert!(!clarification.to_string().contains("performing"));
            let failed = call(&start);
            assert_eq!(failed["trace"]["model"], "unavailable", "{failed}");
            assert_eq!(failed["trace"]["metrics"]["model_calls"], 1);
            assert_eq!(failed["trace"]["reason"], "UNAVAILABLE");
            assert!(!failed.to_string().contains("private-backend"));

            assert_eq!(
                denied["diagnostics"][0]["code"], "CG_UNSUPPORTED_CAPABILITY",
                "{denied}"
            );
        } else {
            assert_eq!(call(&start), expected);
            assert_eq!(result, expected)
        }
        let mut changed: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        changed["mappings"][0]["revision"] = json!("r2");
        fs::write(&file, changed.to_string()).unwrap();
        assert!(call(&input)["result"].is_null());
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains(text));
    };
    let mut disabled = config.clone();
    disabled["mappings"][0]
        .as_object_mut()
        .unwrap()
        .remove("natural_language");
    fs::write(&file, disabled.to_string()).unwrap();
    run(false, false);
    fs::write(&file, config.to_string()).unwrap();
    run(true, false);
    // Only the HTTP model is synthetic. The real adapter checks its provenance.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    config["mappings"][0]["natural_language"]["model"] = json!({"port":listener.local_addr().unwrap().port(),
        "pin":{"id":pin().id,"version":pin().version,"artifact_digest":pin().artifact_digest,"template_digest":pin().template_digest}});
    fs::write(&file, config.to_string()).unwrap();
    let port = listener.local_addr().unwrap().port();
    let dynamic = "Inspect payments without pushing.";
    let model_id = "qwen3-1.7b-ordinary-candidate-v1";
    let server = std::thread::spawn(move || {
        for index in 0..8 {
            let (mut socket, _) = listener.accept().unwrap();
            let mut stream = BufReader::new(&mut socket);
            let mut length = 0;
            for line in stream.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.strip_prefix("Content-Length: ") {
                    length = n.parse().unwrap()
                }
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            if matches!(index, 3 | 7) {
                write!(socket,"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 15\r\nConnection: close\r\n\r\nprivate-backend").unwrap();
                continue;
            }
            let mut answer = match index {
                2 => proposal("analyze", "performing"),
                4..=6 => proposal("inspect", "payments"),
                _ => proposal("analyze", "payments"),
            };
            if index == 5 {
                answer["start_session"] = json!(true);
            }
            let replay = Replay {
                text: if index >= 4 { dynamic } else { text },
                answer: Some(answer),
                calls: Cell::new(0),
                changed: Cell::new(false),
                expire: false,
            };
            let mut response = replay
                .infer(&serde_json::from_slice(&body).unwrap())
                .unwrap();
            if index >= 4 {
                response.model_id = model_id.into();
            }
            let answer = serde_json::to_string(&response).unwrap();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",answer.len(),answer).unwrap();
        }
    });
    run(true, true);

    // Exercise the same admitted launcher with a private ordinary request.
    // Only correctly bound calls may contact inference. Verification must
    // reconstruct the result after the model socket has gone away.
    let token = dir.join("token");
    fs::write(&token, digest("synthetic-token")).unwrap();
    fs::set_permissions(&token, fs::Permissions::from_mode(0o600)).unwrap();
    let profile = &mut config["mappings"][0]["natural_language"];
    profile["ordinary_model"] = profile.as_object_mut().unwrap().remove("model").unwrap();
    profile["ordinary_model"]["pin"]["id"] = json!(model_id);
    profile["ordinary_turn"] = json!({"request":digest("turn"), "input":digest(dynamic)});
    fs::write(&file, config.to_string()).unwrap();
    let snapshot = || {
        fs::read_dir(&dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                (path.clone(), fs::read(path).unwrap())
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    for (source, turn, expected) in [
        (dynamic, "foreign", "binding_mismatch"),
        ("Inspect payments.", "turn", "binding_mismatch"),
        (dynamic, "turn", "validated"),
        (dynamic, "next", "invalid_meaning"),
        (dynamic, "private", "sensitive"),
        (dynamic, "outage", "service_unavailable"),
    ] {
        let profile = &mut config["mappings"][0]["natural_language"];
        let admitted_turn = if turn == "foreign" { "turn" } else { turn };
        profile["ordinary_turn"] = json!({"request":digest(admitted_turn), "input":digest(dynamic),
                                         "turn_id":admitted_turn});
        profile["capture"]["aliases"][0]["fact"]["protected"] = json!(turn == "private");
        fs::write(&file, config.to_string()).unwrap();
        let before = snapshot();
        let call = |operation, input: &Value| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_cg-prompt"))
                .env_clear()
                .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
                .env("CG_PROMPT_ORDINARY", "1")
                .env("CG_PROMPT_REQUEST", digest(turn))
                .env("CG_MODEL_TOKEN_FILE", &token)
                .env(
                    "CG_MODEL_TRUSTED_ORIGIN",
                    format!("http://127.0.0.1:{port}"),
                )
                .args(["--operation", operation, "--request", "/dev/stdin"])
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{out:?}");
            assert!(out.stdout.len() <= 4096);
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };
        let reply = call("prompt.describe", &json!(source));
        let envelope = &reply["result"]["canonical_ir"];
        if expected == "validated" {
            let canonical = &envelope["outcome"]["task"];
            let released = SemanticTaskIR::from_json(&canonical.to_string()).unwrap();
            assert_eq!(released.data().task_type, SemanticTaskType::Inspect);
            assert_eq!(released.data().inputs[0].role.as_str(), "no-push");
            assert_eq!(*canonical, serde_json::to_value(&released).unwrap());
            assert_eq!(
                envelope["binding"]["task_digest"],
                released.content_digest().unwrap().as_str()
            );
            assert_eq!(envelope["binding"]["turn_id"], turn);
            assert_eq!(envelope["binding"]["source_digest"], digest(source));
            assert_eq!(envelope["outcome"]["status"], "validated");
            let verify = |candidate: &Value| {
                call(
                    "prompt.verify-delivery",
                    &json!({"prompt":source,"envelope":candidate}),
                )["result"]["verified"]
                    == true
            };
            assert!(verify(envelope));
            // #514/#546: even a verified advisory turn cannot authorize exact
            // submission. Reuse its source and capture in a start request.
            let mut start = input.clone();
            start["input"]["text"] = json!(source);
            start["input"]["capture_digest"] = envelope["binding"]["capture_digest"].clone();
            start["start_session"] = json!(true);
            fs::write(&request, start.to_string()).unwrap();
            let denied = Command::new(env!("CARGO_BIN_EXE_cg-local"))
                .env_clear()
                .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
                .args(["--operation", "text.submit"])
                .args(args)
                .arg("--request")
                .arg(&request)
                .output()
                .unwrap();
            fs::write(&request, input.to_string()).unwrap();
            assert!(!denied.status.success());
            let response: Value = serde_json::from_slice(&denied.stdout).unwrap();
            assert_eq!(response["diagnostics"][0]["code"], "CG_SCOPE_DENIED");
            assert!(response["result"].is_null(), "{response}");
            for key in [
                "request_id",
                "turn_id",
                "scope",
                "capture_digest",
                "revision",
                "task_digest",
            ] {
                let mut changed = envelope.clone();
                changed["binding"][key] = json!(digest("different"));
                assert!(!verify(&changed), "accepted changed {key}");
            }
            for (key, value) in [
                ("inputs", json!([])),
                ("history", json!(null)),
                ("schema_version", json!("2.0")),
            ] {
                let mut changed = envelope.clone();
                changed["outcome"]["task"][key] = value;
                assert!(!verify(&changed), "accepted changed {key}");
            }
            let mut renderer = Command::new("python3")
                .args([
                    "-IB",
                    "-c",
                    r#"
import json, runpy, sys
hook = runpy.run_path(sys.argv[1])
envelope = json.load(sys.stdin)
context = hook['render_ir']({'version': envelope['version'], 'outcome': envelope['outcome']})
print(context.split('<cg-canonical-task>\n', 1)[1].split('\n</cg-canonical-task>', 1)[0])
"#,
                ])
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/codex_gateway_hook.py"
                ))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            serde_json::to_writer(renderer.stdin.take().unwrap(), envelope).unwrap();
            let rendered = renderer.wait_with_output().unwrap();
            assert!(rendered.status.success());
            let projected: Value = serde_json::from_slice(&rendered.stdout).unwrap();
            assert_eq!(
                projected,
                json!({"version":"1.0", "outcome":envelope["outcome"]})
            );
            let received =
                SemanticTaskIR::from_json(&projected["outcome"]["task"].to_string()).unwrap();
            assert_eq!(received.data(), released.data());
            assert_eq!(
                received.to_canonical_json().unwrap(),
                released.to_canonical_json().unwrap()
            );
        } else {
            assert_eq!(envelope["outcome"]["reason"], expected, "{reply}");
            assert!(envelope["outcome"].get("task").is_none());
            assert!(envelope.get("binding").is_none());
        }
        for key in ["session", "tools", "grants", "effects", "start_session"] {
            assert!(reply.get(key).is_none() && reply["result"].get(key).is_none());
        }
        assert_eq!(snapshot(), before);
    }
    server.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}
