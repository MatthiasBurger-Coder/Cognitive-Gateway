use super::*;
use gateway_application::{
    PlanningCapabilitySnapshot, completeness::*, interpretation::*,
    interpretation_adapters::SemanticProposalHost, natural_language::*, semantic_planning::*,
};
use gateway_domain::interpretation::*;
use interaction::SemanticHost;
use sha2::{Digest, Sha256};

const TEXT: &str = "Inspect it";

fn pin<I>(id: I, contract: &str) -> ResolvedReference<I> {
    ResolvedReference {
        id,
        contract: ReferenceId::new(contract).unwrap(),
        contract_version: SchemaVersion::V1,
        scope: ContextScopeId::new("project-a").unwrap(),
        revision: ReferenceId::new("1").unwrap(),
        digest: ContentDigest::new("a".repeat(64)).unwrap(),
    }
}

fn task() -> SemanticTaskIR {
    let mut data = SemanticTaskIR::from_json(
        &include_str!("../../../../tests/fixtures/semantic-task-v1/minimal.json")
            .replace("project-x", "project-a"),
    )
    .unwrap()
    .data()
    .clone();
    data.id = TaskId::new("task").unwrap();
    data.target.reference = pin(
        ReferenceId::new("projection").unwrap(),
        "cg.context-projection",
    );
    data.target.reference.digest =
        ContentDigest::new(format!("{:x}", Sha256::digest("projection"))).unwrap();
    data.output_contract.schema.id = ReferenceId::new("ExecutionContextIR").unwrap();
    data.context_refs.push(pin(
        DeclarativeContextId::new("context").unwrap(),
        "cg.context",
    ));
    data.current_state = Some(pin(ObservedStateId::new("current").unwrap(), "cg.state"));
    data.desired_state = Some(goal(false).intent().desired_state().clone());
    SemanticTaskIR::new(data).unwrap()
}

impl SemanticPlanningHost for SemanticHost {
    fn validate_source(
        &self,
        t: &SemanticTaskIR,
        _: &DeclarativeContextSituationDocument,
        _: &PlanningCapabilitySnapshot,
    ) -> Result<(), ValidationError> {
        if t == &task() {
            Ok(())
        } else {
            Err(ValidationError::InvalidStateCombination {
                reason: "unknown task",
            })
        }
    }
}
impl SemanticProposalHost for SemanticHost {
    fn validate_meaning(&self, t: &SemanticTaskIR, b: &CompletenessResult) -> bool {
        b.is_complete() && t == &task()
    }
    fn validate_permissions(&self, t: &SemanticTaskIR, _: &CompletenessResult) -> bool {
        t == &task()
    }
}
impl NaturalLanguageHost for SemanticHost {
    fn requirements(
        &self,
        b: &InterpretationBinding,
        _: &str,
    ) -> Result<(ContentDigest, Vec<SemanticField>), Rejection> {
        Ok((
            b.input.digest.clone(),
            vec![SemanticField {
                query: InterpretationQuery {
                    field: "target".parse().unwrap(),
                    expected: ExpectedMeaning::Target(TargetKind::Artifact),
                    expression: ReferenceExpression::Focus,
                    span: (8, 10),
                    subject: None,
                    provenance: Provenance::new(
                        ProvenanceId::new("caller").unwrap(),
                        SourceKind::Caller,
                        SourceId::new("input").unwrap(),
                        "input",
                    )
                    .unwrap(),
                },
                requirement: SemanticFieldRequirement::Mandatory,
                depends_on: vec![],
            }],
        ))
    }
    fn verify_utterance(&self, _: &InterpretationBinding, text: &str, canonical: &str) -> bool {
        text == TEXT && canonical == task().to_canonical_json().unwrap()
    }
    fn build_task(
        &self,
        _: &InterpretationBinding,
        _: &ContentDigest,
        _: &[InterpretationDecision],
    ) -> Result<SemanticTaskIR, CompletenessError> {
        Ok(task())
    }
}

#[test]
fn text_to_registered_intent_reuses_policy_consent_and_command_journal() {
    let host = SemanticHost::default();
    let mut capture: InterpretationContextData = serde_json::from_str(
        &include_str!("../../../../tests/fixtures/interpretation-v1/pronoun.json")
            .replace("project-p", "project-a"),
    )
    .unwrap();
    capture.relevant_facts[0].value = InterpretationValue::Target(task().data().target.clone());
    capture.binding.input.digest =
        ContentDigest::new(format!("{:x}", Sha256::digest(TEXT))).unwrap();
    capture.basis_refs[0] = capture.binding.input.clone();
    let now = UnixTimestamp::new(100);
    let ctx = InterpretationContext::admit(capture, &host, now).unwrap();
    let lookup = CapturedInterpretationLookup::default();
    let result = CompletenessValidator {
        resolver: DeterministicInterpretationResolver {
            host: &host,
            registry: &lookup,
            project: &lookup,
        },
    }
    .submit_text(
        &ctx,
        Submission {
            version: SchemaVersion::V1,
            command_id: ctx.binding().request.clone(),
            correlation_id: ReferenceId::new("trace").unwrap(),
            scope: ctx.binding().scope.clone(),
            capture_digest: ContentDigest::new(ctx.digest()).unwrap(),
            text: TEXT.into(),
        },
        now,
        None,
    );
    let Outcome::Validated {
        task,
        revision,
        capture_digest,
        ..
    } = result.outcome
    else {
        panic!("{result:?}")
    };
    let mut input = fixture::input();
    input.desired = task.data().desired_state.clone().unwrap();
    input.situation = DeclarativeContextSituationDocument::new(
        input.situation.context().clone(),
        Some(Intent::new(
            IntentId::new("source").unwrap(),
            input.desired.clone(),
        )),
        None,
        input.situation.observed_state().clone(),
        input.situation.situation().clone(),
    )
    .unwrap();
    let planning = SemanticPlanningRules {
        capabilities: CapabilityRequirementRules::default()
            .with_observation(CapabilityId::new("architecture.dependency-analysis").unwrap()),
        ..Default::default()
    };
    let plan = plan_semantic_task(
        &task,
        &input.situation,
        &host,
        input.delta.id().clone(),
        &PlanningCapabilitySnapshot::new(input.index.clone(), "fixture", PlanningIrVersion::V1)
            .unwrap(),
        &planning,
    )
    .unwrap();
    input.delta = plan.delta().clone();
    input.plan = plan.plan().clone();
    let mut basis = goal(false).basis().clone();
    basis.step = input.plan.steps()[0].id().clone();
    let mapping = SemanticArtifactV1 {
        task: &task,
        text: TEXT,
        revision: &revision,
        capture: &capture_digest,
        basis: &basis,
        execution: selection(),
        consent_required: true,
    };
    let rules = fixture::rules();
    let (intent, resolved) = mapping.project(&host, &input, &planning, &rules).unwrap();
    assert_eq!(
        resolved,
        fixture::Fixture::from_input(input.clone()).resolved
    );
    assert_eq!(
        intent.original_input(),
        Some(&OriginalInput::inline(TEXT).unwrap())
    );
    assert_eq!(intent.desired_state(), &input.desired);
    let mut changed = input.clone();
    changed.index = support::fixture().index;
    assert!(mapping.project(&host, &changed, &planning, &rules).is_err());
    let changed_capture = ContentDigest::new("b".repeat(64)).unwrap();
    let drift = SemanticArtifactV1 {
        capture: &changed_capture,
        ..mapping
    };
    assert_ne!(
        drift.project(&host, &input, &planning, &rules).unwrap().0,
        intent
    );
    for fault in 0..3 {
        let mut data = task.data().clone();
        match fault {
            0 => data.task_type = SemanticTaskType::Modify,
            1 => data
                .history
                .push(pin(ReferenceId::new("history").unwrap(), "cg.history")),
            _ => data.target.reference.digest = changed_capture.clone(),
        }
        let invalid = SemanticTaskIR::new(data).unwrap();
        let bad = SemanticArtifactV1 {
            task: &invalid,
            ..mapping
        };
        assert_eq!(
            bad.project(&host, &input, &planning, &rules),
            Err(SessionError::UnsupportedCapability)
        );
    }
    let mut c = coordinator(false);
    c.host.mapped = Some((
        SupportedArtifactGoal::validate(intent.clone(), basis).unwrap(),
        input,
    ));
    c.host.consent.store(1, Ordering::SeqCst);
    let command = SessionCommand::Start {
        command: CommandId::new(result.command_id.as_str()).unwrap(),
        intent,
        execution: selection(),
    };
    assert!(SemanticArtifactV1::recognizes(
        c.host.mapped.as_ref().unwrap().0.intent()
    ));
    let mut denied = coordinator(false);
    denied.host.mapped = c.host.mapped.clone();
    let first = denied.execute(&owner(), command.clone()).unwrap();
    denied.host.change.store(6, Ordering::SeqCst);
    denied.host.change_at.store(1, Ordering::SeqCst);
    assert_eq!(
        continue_task(&denied, &first),
        Err(SessionError::AuthorityDenied)
    );
    let cancelled = denied
        .execute(
            &owner(),
            SessionCommand::Cancel {
                at: mutation(&first, "cancel"),
            },
        )
        .unwrap();
    assert_eq!(cancelled.state, SessionState::Cancelled);
    assert!(denied.repository.rows.lock().unwrap().records.is_empty());
    let start = c.execute(&owner(), command.clone()).unwrap();
    let c = SessionCoordinator::new(c.repository, c.host);
    assert_eq!(c.execute(&owner(), command), Err(SessionError::Duplicate));
    let pending = continue_task(&c, &start).unwrap();
    assert_eq!(pending.state, SessionState::PendingConsent);
    let checkpoint = c.details(&owner(), &pending.session).unwrap();
    assert!(checkpoint.artifact.is_none());
    assert_eq!(checkpoint.budget.actions, 0);
    let approved = approve(&c, &pending);
    let done = c
        .execute(
            &owner(),
            SessionCommand::Continue {
                at: mutation(&approved, "finish"),
            },
        )
        .unwrap();
    assert_eq!(done.state, SessionState::Completed);
    // The text trace follows the original command across later mutations.
    let key = CommandId::new(result.command_id.as_str()).unwrap();
    let latest = c
        .inspect(&owner(), InspectTarget::Command(key.clone()))
        .unwrap();
    assert_eq!(latest.command_outcome.as_ref().unwrap().command, key);
    assert_eq!(latest.session, start.session);
    assert_eq!(latest.run, start.run);
    assert_eq!(latest.revision, done.revision);
    let checkpoint = c.details(&owner(), &latest.session).unwrap();
    let projection =
        serde_json::to_value(gateway_application::sessions::result::project(&checkpoint)).unwrap();
    assert_eq!(projection["outcome"], "verified");
    assert_eq!(
        projection["final_evidence"],
        serde_json::to_value(latest.final_evidence.unwrap()).unwrap()
    );
}
