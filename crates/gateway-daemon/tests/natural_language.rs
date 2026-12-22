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
        let spec = suite();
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
