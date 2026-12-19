use super::*;
use gateway_application::{completeness::*, interpretation::*};
use gateway_domain::interpretation::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct SemanticHost {
    pub(super) capture_version: std::sync::Arc<AtomicUsize>,
    ignore_replies: std::sync::atomic::AtomicBool,
    task_drift: AtomicUsize,
    known_target: std::sync::atomic::AtomicBool,
    dependent_field: std::sync::atomic::AtomicBool,
    expire_during_validation: Mutex<Option<(usize, std::sync::Arc<AtomicU64>)>>,
}

impl InterpretationHost for SemanticHost {
    fn authenticate(&self, _: &InterpretationBinding) -> Result<(), InterpretationError> {
        Ok(())
    }
    fn validate_basis(&self, _: &InterpretationPin, _: UnixTimestamp) -> bool {
        true
    }
    fn validate_fact(
        &self,
        fact: &InterpretationFact,
        _: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        if matches!(&fact.value, InterpretationValue::Target(target) if target.reference.id.as_str() == "rejected")
        {
            return Err(SemanticGapReason::InvalidReference);
        }
        Ok(())
    }
    fn validate_projection(&self, _: &InterpretationContextData) -> bool {
        true
    }
    fn validate_query(&self, _: &InterpretationBinding, _: &InterpretationQuery) -> bool {
        true
    }
}

impl CompletenessHost for SemanticHost {
    fn validate_requirements(
        &self,
        _: &InterpretationBinding,
        _: &ContentDigest,
        fields: &[SemanticField],
    ) -> bool {
        let expected = if self.dependent_field.load(Ordering::SeqCst) {
            2
        } else {
            1
        };
        fields.len() == expected
            && fields
                .iter()
                .any(|field| field.query.field.to_string() == "target")
            && fields
                .iter()
                .all(|field| field.requirement == SemanticFieldRequirement::Mandatory)
    }
}

impl SemanticReferenceValidator for SemanticHost {
    fn validate(
        &self,
        _: &SemanticTaskData,
        _: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        Ok(())
    }
}

const CAPTURE: &str = include_str!("../../../../tests/fixtures/interpretation-v1/pronoun.json");
fn capture(scope: &ContextScopeId) -> InterpretationContextData {
    serde_json::from_str(&CAPTURE.replace("project-p", scope.as_str())).unwrap()
}

impl SemanticClarificationPort for SemanticHost {
    fn evaluate(
        &self,
        checkpoint: &SessionCheckpoint,
        replies: &[SemanticReply],
    ) -> Result<CompletenessResult, SessionError> {
        let scope = checkpoint.goal.scope();
        let mut data = capture(scope);
        let mut fact = data.relevant_facts.pop().unwrap();
        let drift = self.task_drift.load(Ordering::SeqCst);
        if drift == 1 || (drift == 2 && !replies.is_empty()) {
            data.binding.task.as_mut().unwrap().id = TaskId::new("other-task").unwrap();
            data.basis_refs
                .iter_mut()
                .find(|pin| pin.id.as_str() == "task")
                .unwrap()
                .id = ReferenceId::new("other-task").unwrap();
        }
        let task = data.binding.task.as_ref().unwrap().id.clone();
        data.revision = ReferenceId::new(format!(
            "capture-{}-{}",
            self.capture_version.load(Ordering::SeqCst),
            replies.len()
        ))
        .unwrap();
        let field = SemanticField {
            query: InterpretationQuery {
                field: fact.field.clone(),
                expected: ExpectedMeaning::Target(TargetKind::Service),
                expression: ReferenceExpression::Focus,
                provenance: fact.provenance.clone(),
                span: (0, 10),
                subject: None,
            },
            requirement: SemanticFieldRequirement::Mandatory,
            depends_on: vec![],
        };
        let mut fields = vec![field];
        if self.dependent_field.load(Ordering::SeqCst) {
            let mut dependent = fields[0].clone();
            dependent.depends_on = vec![dependent.query.field.clone()];
            dependent.query.field = "dependency".parse().unwrap();
            dependent.query.provenance = Provenance::new(
                ProvenanceId::new("dependency").unwrap(),
                SourceKind::Caller,
                SourceId::new("source").unwrap(),
                "dependency",
            )
            .unwrap();
            fields.push(dependent);
        }
        if !self.ignore_replies.load(Ordering::SeqCst) {
            for reply in replies {
                let mut answer = fact.clone();
                answer.id = ReferenceId::new(reply.question.as_str()).unwrap();
                answer.field = reply.field.clone();
                answer.value = *reply.value.clone();
                answer.source = data.binding.input.clone();
                answer.tier = InterpretationTier::CurrentInput;
                answer.provenance = Provenance::new(
                    ProvenanceId::new(reply.question.as_str()).unwrap(),
                    SourceKind::Caller,
                    SourceId::new(checkpoint.owner.principal.as_str()).unwrap(),
                    reply.pending.id.as_str(),
                )
                .unwrap();
                data.relevant_facts.push(answer);
            }
        }
        if replies.is_empty() && self.known_target.load(Ordering::SeqCst) {
            fact.source = data.binding.input.clone();
            fact.tier = InterpretationTier::CurrentInput;
            data.relevant_facts.push(fact);
        }
        let at = UnixTimestamp::new(101);
        let context = InterpretationContext::admit(data, self, at)
            .map_err(|_| SessionError::InvalidInteraction)?;
        let lookup = CapturedInterpretationLookup::default();
        let result = CompletenessValidator {
            resolver: DeterministicInterpretationResolver {
                host: self,
                registry: &lookup,
                project: &lookup,
            },
        }
        .compile(
            &context,
            &ContentDigest::new("b".repeat(64)).unwrap(),
            &fields,
            at,
            |decisions| {
                let source = include_str!("../../../../examples/cgsl-v1/minimal.cgsl")
                    .replace("project-x", scope.as_str());
                let mut source: Value = serde_json::from_str(&source).unwrap();
                source["id"] = json!(task);
                let Ok(InterpretationValue::Target(target)) =
                    decisions[0].resolution.require_resolved()
                else {
                    return Err(CompletenessError::Compilation);
                };
                source["target"] = serde_json::to_value(target).unwrap();
                gateway_cgsl::compile("session-reply", source.to_string().as_bytes())
                    .map_err(|_| CompletenessError::Compilation)?
                    .task_shape()
                    .cloned()
                    .ok_or(CompletenessError::Compilation)
            },
        )
        .map(|(result, _)| result)
        .map_err(|_| SessionError::InvalidInput);
        let mut expiration = self.expire_during_validation.lock().unwrap();
        if let Some((reply_count, clock)) = expiration.as_ref()
            && *reply_count == replies.len()
        {
            clock.store(checkpoint.budget.deadline_ms, Ordering::SeqCst);
            *expiration = None;
        }
        result
    }
}

fn semantic_coordinator() -> SessionCoordinator<Repository, Host> {
    let c = coordinator(false);
    let mut host = c.host;
    host.semantic = Some(SemanticHost::default());
    host.consent.store(1, Ordering::SeqCst);
    SessionCoordinator::new(c.repository, host)
}

fn restart(
    c: &SessionCoordinator<Repository, Host>,
    now: u64,
) -> SessionCoordinator<Repository, Host> {
    let mut reopened = semantic_coordinator();
    reopened.repository.rows = c.repository.rows.clone();
    reopened.host.now.store(now, Ordering::SeqCst);
    reopened
}

fn questions(c: &SessionCoordinator<Repository, Host>, s: &SessionSnapshot) -> SemanticQuestionSet {
    let Some(PendingInteraction::Semantic(questions)) =
        c.details(&owner(), &s.session).unwrap().pending
    else {
        panic!("EPIC-05 question required");
    };
    *questions
}

fn reply_command(
    s: &SessionSnapshot,
    q: &SemanticQuestionSet,
    key: &str,
    value: InterpretationValue,
) -> SessionCommand {
    SessionCommand::Clarify {
        at: mutation(s, key),
        pending: q.pending.id.clone(),
        answer: ClarificationAnswer::Semantic {
            question: RecordId::new(&q.plan.questions[0].id).unwrap(),
            value: Box::new(value),
        },
    }
}

#[test]
fn semantic_reply_resumes_normal_compilation_and_requires_separate_action_consent() {
    let first = semantic_coordinator();
    let pending = start(&first);
    let pre_restart = first.details(&owner(), &pending.session).unwrap();
    let c = restart(&first, 500);
    assert_eq!(c.recover(&owner(), &pending.session).unwrap(), pending);
    assert_eq!(c.details(&owner(), &pending.session).unwrap(), pre_restart);
    let questions = questions(&c, &pending);
    let value = capture(pre_restart.goal.scope())
        .relevant_facts
        .remove(0)
        .value;
    let request = json!({
        "schema_version": "2.0", "scope": {"workspace_id":"w","project_id":"p","binding_id":"b"},
        "operation": "session.clarify", "correlation":{"request_id":"r"},
        "execution":{"operating_mode":"HARDENING","execution_profile":"FULL_PATH"},
        "input":{"session_id":pending.session,"command_id":"reply","expected_revision":pending.revision,
            "pending_id":questions.pending.id,"answer":{"contract":"cg.clarification-answer","contract_version":"2.0",
            "question_id":questions.plan.questions[0].id,"value":value}}
    });
    let interaction = boundary::response(&request, pending.clone(), &pre_restart);
    assert_eq!(interaction["status"], "ok", "{interaction}");
    let payload = &interaction["result"]["interaction"]["payload"];
    assert_eq!(
        payload["questions"][0]["id"],
        questions.plan.questions[0].id
    );
    assert!(payload.get("binding").is_none());
    assert!(payload.get("capture_digest").is_none());
    let boundary::Decoded::Command(reply) = boundary::decode("session.clarify", &request).unwrap()
    else {
        panic!("clarify command required")
    };
    let runnable = c.execute(&owner(), reply.clone()).unwrap();
    assert_eq!(runnable.state, SessionState::Runnable);
    let c = restart(&c, 501);
    assert_eq!(c.execute(&owner(), reply), Err(SessionError::Duplicate));
    let clarified = c.details(&owner(), &pending.session).unwrap();
    assert_eq!(clarified.semantic_replies[0].value.as_ref(), &value);
    assert_eq!(clarified.budget, pre_restart.budget);
    assert!(clarified.accepted_consent.is_none());
    let consent = continue_task(&c, &runnable).unwrap();
    assert_eq!(consent.state, SessionState::PendingConsent);
    let cp = c.details(&owner(), &pending.session).unwrap();
    assert_eq!(cp.budget, pre_restart.budget);
    assert!(cp.accepted_consent.is_none());
    assert!(cp.artifact.is_none());
}

#[test]
fn semantic_drift_after_dispatch_reservation_stops_before_artifact_creation() {
    let c = semantic_coordinator();
    c.host.consent.store(0, Ordering::SeqCst);
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let questions = questions(&c, &pending);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let runnable = c
        .execute(
            &owner(),
            reply_command(&pending, &questions, "resolve-before-dispatch", value),
        )
        .unwrap();
    let version = c.host.semantic.as_ref().unwrap().capture_version.clone();
    *c.repository.dispatch_append_hook.lock().unwrap() = Some(Box::new(move || {
        version.fetch_add(1, Ordering::SeqCst);
    }));

    let failed = continue_task(&c, &runnable).unwrap();
    assert_eq!(failed.state, SessionState::Failed);
    assert!(failed.final_evidence.is_none());
    assert!(
        c.details(&owner(), &runnable.session)
            .unwrap()
            .artifact
            .is_none()
    );
    assert!(c.repository.rows.lock().unwrap().records.is_empty());
}

#[test]
fn malformed_expired_and_changed_semantic_replies_leave_the_command_unconsumed() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let question_set = questions(&c, &pending);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let foreign = capture(&ContextScopeId::new("foreign").unwrap())
        .relevant_facts
        .remove(0)
        .value;
    let mut rejected = value.clone();
    if let InterpretationValue::Target(target) = &mut rejected {
        target.reference.id = ReferenceId::new("rejected").unwrap();
    }
    for (answer, error) in [
        (foreign, SessionError::ScopeDenied),
        (
            InterpretationValue::Literal(TypedValue::Boolean(true)),
            SessionError::InvalidInput,
        ),
        (rejected, SessionError::InvalidInput),
    ] {
        assert_eq!(
            c.execute(
                &owner(),
                reply_command(&pending, &question_set, "reusable", answer)
            ),
            Err(error)
        );
    }
    let mut other_owner = owner();
    other_owner.project = ProjectId::new("foreign").unwrap();
    let reply = reply_command(&pending, &question_set, "reusable", value.clone());
    assert_eq!(
        c.execute(&other_owner, reply.clone()),
        Err(SessionError::ScopeDenied)
    );
    c.host
        .semantic
        .as_ref()
        .unwrap()
        .capture_version
        .store(1, Ordering::SeqCst);
    assert_eq!(
        c.execute(&owner(), reply.clone()),
        Err(SessionError::StaleRevision)
    );
    let refreshed = c.recover(&owner(), &pending.session).unwrap();
    let new_questions = questions(&c, &refreshed);
    assert_ne!(
        question_set.plan.questions[0].id,
        new_questions.plan.questions[0].id
    );
    assert_eq!(c.execute(&owner(), reply), Err(SessionError::StaleRevision));
    c.host
        .now
        .store(new_questions.pending.expires_at_ms, Ordering::SeqCst);
    assert_eq!(
        c.execute(
            &owner(),
            reply_command(&refreshed, &new_questions, "reusable", value.clone())
        ),
        Err(SessionError::ExpiredInteraction)
    );
    let renewed = c.recover(&owner(), &pending.session).unwrap();
    let questions = questions(&c, &renewed);
    assert_ne!(questions.pending.id, new_questions.pending.id);
    assert_eq!(
        c.execute(
            &owner(),
            reply_command(&renewed, &questions, "reusable", value)
        )
        .unwrap()
        .state,
        SessionState::Runnable
    );
}

#[test]
fn semantic_checkpoint_rejects_malformed_and_foreign_plan_bindings() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let original = questions(&c, &pending);
    let foreign = ContextScopeId::new("foreign").unwrap();
    for change in 0..11 {
        let mut cp = cp.clone();
        let mut questions = original.clone();
        let plan = &mut questions.plan;
        match change {
            0 => plan.binding.scope = foreign.clone(),
            1 => plan.binding.input.scope = foreign.clone(),
            2 => plan.binding.host_basis.scope = foreign.clone(),
            3 => plan.binding.task = None,
            4 => plan.binding.conversation.as_mut().unwrap().scope = foreign.clone(),
            5 => plan.capture_digest.clear(),
            6 => plan.questions.clear(),
            7 => plan.questions.push(plan.questions[0].clone()),
            8 => plan.questions[0].diagnostic.clear(),
            9 => plan.questions[0].id = "foreign".into(),
            _ => {
                questions.pending.expires_at_ms = cp.budget.deadline_ms + 1;
                cp.snapshot.pending = Some(questions.pending.clone());
            }
        }
        cp.pending = Some(PendingInteraction::Semantic(Box::new(questions)));
        assert_eq!(
            cp.validate(),
            Err(if change < 5 {
                SessionError::ScopeDenied
            } else {
                SessionError::InvalidInteraction
            })
        );
    }
    let at = mutation(&pending, "wrong-kind");
    for answer in [
        ClarificationAnswer::SelectSource(reference("source")),
        ClarificationAnswer::Semantic {
            question: RecordId::new("foreign-question").unwrap(),
            value: Box::new(InterpretationValue::Literal(TypedValue::Boolean(true))),
        },
    ] {
        assert_eq!(
            c.execute(
                &owner(),
                SessionCommand::Clarify {
                    at: at.clone(),
                    pending: original.pending.id.clone(),
                    answer
                }
            ),
            Err(SessionError::InvalidInteraction)
        );
    }
    c.host.now.store(cp.budget.deadline_ms, Ordering::SeqCst);
    assert_eq!(
        c.recover(&owner(), &pending.session).unwrap().state,
        SessionState::Failed
    );
}

#[test]
fn persisted_semantic_values_are_scoped_bounded_and_credential_free() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let base = c.details(&owner(), &pending.session).unwrap();
    let q = questions(&c, &pending);
    let foreign = capture(&ContextScopeId::new("foreign").unwrap());
    for (value, error) in [
        (
            InterpretationValue::Reference(foreign.binding.input),
            SessionError::ScopeDenied,
        ),
        (
            InterpretationValue::Interval {
                start: UnixTimestamp::new(2),
                end: UnixTimestamp::new(1),
            },
            SessionError::InvalidInput,
        ),
        (
            InterpretationValue::Literal(TypedValue::string("x".repeat(4096)).unwrap()),
            SessionError::LimitExceeded,
        ),
        (
            InterpretationValue::Literal(TypedValue::string("password=fixture").unwrap()),
            SessionError::AuthorityDenied,
        ),
    ] {
        let mut cp = base.clone();
        cp.snapshot.revision = cp.snapshot.revision.next().unwrap();
        cp.pending = None;
        cp.snapshot.pending = None;
        cp.snapshot.state = SessionState::Runnable;
        cp.semantic_replies.push(SemanticReply {
            pending: q.pending.clone(),
            question: RecordId::new(&q.plan.questions[0].id).unwrap(),
            field: q.plan.questions[0].field.clone(),
            value: Box::new(value),
        });
        assert_eq!(cp.validate(), Err(error));
    }
}

#[test]
fn oscillating_consent_authority_stops_at_the_retry_limit() {
    let c = coordinator(false);
    c.host.consent.store(1, Ordering::SeqCst);
    let mut pending = continue_task(&c, &start(&c)).unwrap();
    c.host.change_at.store(1, Ordering::SeqCst);

    for attempt in 0..=2 {
        let checkpoint = c.details(&owner(), &pending.session).unwrap();
        let Some(PendingInteraction::Consent(binding)) = checkpoint.pending else {
            panic!("consent pause required")
        };
        let consent = ConsentRecordRef(reference("current-grant"));
        *c.host.grant.lock().unwrap() = Some(VerifiedConsent::from_trusted_record(
            consent.clone(),
            *binding,
            owner().principal,
        ));
        c.host
            .change
            .store(if attempt == 1 { 0 } else { 5 }, Ordering::SeqCst);
        assert_eq!(
            c.execute(
                &owner(),
                SessionCommand::Approve {
                    at: mutation(&pending, "stale-approval"),
                    pending: pending.pending.as_ref().unwrap().id.clone(),
                    consent,
                }
            ),
            Err(SessionError::InvalidInteraction)
        );
        pending = c
            .inspect(&owner(), InspectTarget::Session(pending.session))
            .unwrap();
    }

    assert_eq!(pending.state, SessionState::Failed);
    let budget = c.details(&owner(), &pending.session).unwrap().budget;
    assert_eq!((budget.actions, budget.retries), (0, 2));
}

#[test]
fn changed_artifact_authority_replaces_the_pending_consent_before_approval() {
    let c = coordinator(false);
    c.host.consent.store(1, Ordering::SeqCst);
    let pending = continue_task(&c, &start(&c)).unwrap();
    let cp = c.details(&owner(), &pending.session).unwrap();
    let Some(PendingInteraction::Consent(binding)) = cp.pending else {
        panic!("consent pause required")
    };
    let consent = ConsentRecordRef(reference("old-grant"));
    *c.host.grant.lock().unwrap() = Some(VerifiedConsent::from_trusted_record(
        consent.clone(),
        *binding,
        owner().principal,
    ));
    c.host.change_at.store(1, Ordering::SeqCst);
    c.host.change.store(5, Ordering::SeqCst);
    let at = mutation(&pending, "old-approval");
    assert_eq!(
        c.execute(
            &owner(),
            SessionCommand::Approve {
                at,
                pending: pending.pending.as_ref().unwrap().id.clone(),
                consent: consent.clone(),
            }
        ),
        Err(SessionError::InvalidInteraction)
    );
    let refreshed = c.details(&owner(), &pending.session).unwrap();
    assert_eq!(refreshed.snapshot.state, SessionState::PendingConsent);
    assert_ne!(refreshed.snapshot.pending, pending.pending);
    assert_eq!(
        refreshed.budget,
        SessionBudget {
            retries: cp.budget.retries + 1,
            ..cp.budget
        }
    );
    c.host.change.store(0, Ordering::SeqCst);
    assert_eq!(
        c.execute(
            &owner(),
            SessionCommand::Approve {
                at: mutation(&refreshed.snapshot, "old-approval"),
                pending: refreshed.snapshot.pending.unwrap().id,
                consent,
            }
        ),
        Err(SessionError::InvalidInteraction)
    );
}

#[test]
fn retained_reply_requires_current_host_and_validation_before_continue() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let question_set = questions(&c, &pending);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let reply = reply_command(&pending, &question_set, "revalidate", value);
    let mut no_semantic_host = restart(&c, 500);
    no_semantic_host.host.semantic = None;
    assert_eq!(
        no_semantic_host.execute(&owner(), reply.clone()),
        Err(SessionError::UnsupportedCapability)
    );
    assert_eq!(
        no_semantic_host.recover(&owner(), &pending.session),
        Err(SessionError::UnsupportedCapability)
    );
    let runnable = c.execute(&owner(), reply).unwrap();
    assert_eq!(
        continue_task(&no_semantic_host, &runnable),
        Err(SessionError::UnsupportedCapability)
    );
    let host = c.host.semantic.as_ref().unwrap();
    host.ignore_replies.store(true, Ordering::SeqCst);
    assert_eq!(
        continue_task(&c, &runnable),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(
        c.details(&owner(), &pending.session).unwrap().budget,
        cp.budget
    );
    host.ignore_replies.store(false, Ordering::SeqCst);
    host.capture_version.store(1, Ordering::SeqCst);
    assert_eq!(
        continue_task(&c, &runnable),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(
        c.details(&owner(), &pending.session).unwrap().snapshot,
        runnable
    );
    host.capture_version.store(0, Ordering::SeqCst);
    let restored = c.details(&owner(), &pending.session).unwrap();
    for reply_count in [0, 1] {
        *host.expire_during_validation.lock().unwrap() = Some((reply_count, c.host.now.clone()));
        assert_eq!(
            continue_task(&c, &runnable),
            Err(SessionError::ExpiredInteraction)
        );
        assert_eq!(c.details(&owner(), &pending.session).unwrap(), restored);
        c.host.now.store(100, Ordering::SeqCst);
    }
    assert_eq!(
        continue_task(&c, &runnable).unwrap().state,
        SessionState::PendingConsent
    );
}

#[test]
fn semantic_reply_can_resume_into_a_separate_source_question() {
    let mut c = semantic_coordinator();
    c.host.sources = true;
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let question_set = questions(&c, &pending);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let s = c
        .execute(
            &owner(),
            reply_command(&pending, &question_set, "semantic-first", value.clone()),
        )
        .unwrap();
    let current = c.details(&owner(), &s.session).unwrap();
    assert!(matches!(
        current.pending,
        Some(PendingInteraction::Source(_))
    ));
    assert_eq!(
        c.execute(
            &owner(),
            reply_command(&s, &question_set, "source-next", value)
        ),
        Err(SessionError::InvalidInteraction)
    );
    assert_eq!(
        c.execute(
            &owner(),
            SessionCommand::Clarify {
                at: mutation(&s, "source-next"),
                pending: s.pending.unwrap().id,
                answer: ClarificationAnswer::SelectSource(reference("source")),
            }
        )
        .unwrap()
        .state,
        SessionState::Runnable
    );
}

#[test]
fn semantic_recovery_and_reply_cannot_replace_the_registered_task_pin() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let cp = c.details(&owner(), &pending.session).unwrap();
    let question_set = questions(&c, &pending);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let host = c.host.semantic.as_ref().unwrap();
    host.task_drift.store(1, Ordering::SeqCst);
    assert_eq!(
        c.recover(&owner(), &pending.session),
        Err(SessionError::ScopeDenied)
    );
    host.task_drift.store(2, Ordering::SeqCst);
    assert_eq!(
        c.execute(
            &owner(),
            reply_command(&pending, &question_set, "wrong-task", value)
        ),
        Err(SessionError::ScopeDenied)
    );
    assert_eq!(c.details(&owner(), &pending.session).unwrap(), cp);
}

#[test]
fn available_validated_meaning_does_not_require_a_semantic_reply() {
    let c = semantic_coordinator();
    c.host
        .semantic
        .as_ref()
        .unwrap()
        .known_target
        .store(true, Ordering::SeqCst);
    let started = start(&c);
    assert_eq!(started.state, SessionState::Runnable);
    assert_eq!(
        continue_task(&c, &started).unwrap().state,
        SessionState::PendingConsent
    );
}

#[test]
fn journal_cannot_add_semantic_history_without_one_matching_pending_question() {
    let c = semantic_coordinator();
    let pending = start(&c);
    let from_pause = c.repository.load(&owner(), &pending.session).unwrap();
    let questions = questions(&c, &pending);
    let reply = SemanticReply {
        pending: questions.pending.clone(),
        question: RecordId::new(&questions.plan.questions[0].id).unwrap(),
        field: questions.plan.questions[0].field.clone(),
        value: Box::new(
            capture(from_pause.checkpoint.goal.scope())
                .relevant_facts
                .remove(0)
                .value,
        ),
    };
    let transition = |from: &FencedSession, replies, revision| {
        let mut next = from.checkpoint.clone();
        next.snapshot.state = SessionState::Runnable;
        next.snapshot.revision = Revision::new(revision).unwrap();
        next.snapshot.pending = None;
        next.pending = None;
        next.semantic_replies = replies;
        JournalAppend {
            session: next.snapshot.session.clone(),
            expected_revision: from.checkpoint.snapshot.revision,
            fence: from.fence,
            command: Some(CommandId::new("persist-semantic-reply").unwrap()),
            next,
            records: vec![],
        }
    };
    let baseline = coordinator(false);
    let started = start(&baseline);
    let without_pause = baseline
        .repository
        .load(&owner(), &started.session)
        .unwrap();
    assert_eq!(
        transition(&without_pause, vec![reply.clone()], 2).validate_against(&without_pause),
        Err(SessionError::InvalidInteraction)
    );
    let mut second = reply.clone();
    second.pending.issued_revision = Revision::new(2).unwrap();
    assert_eq!(
        transition(&from_pause, vec![reply.clone(), second], 3).validate_against(&from_pause),
        Err(SessionError::InvalidInteraction)
    );
    assert_eq!(
        transition(&from_pause, vec![reply; 129], 2).next.validate(),
        Err(SessionError::LimitExceeded)
    );
}

#[test]
fn semantic_validation_obeys_the_deadline_at_start_recovery_and_reply_commit() {
    let c = semantic_coordinator();
    let semantic = c.host.semantic.as_ref().unwrap();
    let expire = || {
        *semantic.expire_during_validation.lock().unwrap() = Some((0, c.host.now.clone()));
    };
    expire();
    let command = CommandId::new("start").unwrap();
    assert_eq!(
        c.execute(
            &owner(),
            SessionCommand::Start {
                command: command.clone(),
                intent: goal(false).intent().clone(),
                execution: selection(),
            },
        ),
        Err(SessionError::LimitExceeded)
    );
    assert_eq!(
        c.inspect(&owner(), InspectTarget::Command(command)),
        Err(SessionError::Unavailable)
    );
    c.host.now.store(100, Ordering::SeqCst);
    let pending = start(&c);
    let saved = c.details(&owner(), &pending.session).unwrap();
    let questions = questions(&c, &pending);
    let value = capture(saved.goal.scope()).relevant_facts.remove(0).value;
    expire();
    assert_eq!(
        c.execute(&owner(), reply_command(&pending, &questions, "late", value)),
        Err(SessionError::ExpiredInteraction)
    );
    assert_eq!(c.details(&owner(), &pending.session).unwrap(), saved);
    c.host.now.store(100, Ordering::SeqCst);
    expire();
    let failed = c.recover(&owner(), &pending.session).unwrap();
    assert_eq!(failed.state, SessionState::Failed);
    assert_eq!(
        c.details(&owner(), &pending.session).unwrap().budget,
        saved.budget
    );
}

#[test]
fn dependent_question_keeps_first_reply_across_recovery_and_revalidates_its_basis() {
    let c = semantic_coordinator();
    c.host
        .semantic
        .as_ref()
        .unwrap()
        .dependent_field
        .store(true, Ordering::SeqCst);
    let initial = start(&c);
    let question_set = questions(&c, &initial);
    assert_eq!(question_set.plan.questions.len(), 1);
    let cp = c.details(&owner(), &initial.session).unwrap();
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let paused = c
        .execute(
            &owner(),
            reply_command(&initial, &question_set, "answer-target", value.clone()),
        )
        .unwrap();
    let c = restart(&c, 500);
    let host = c.host.semantic.as_ref().unwrap();
    host.dependent_field.store(true, Ordering::SeqCst);
    assert_eq!(c.recover(&owner(), &paused.session).unwrap(), paused);
    let dependent = questions(&c, &paused);
    assert_eq!(dependent.plan.questions.len(), 1);
    assert_eq!(dependent.plan.questions[0].field.to_string(), "dependency");
    host.ignore_replies.store(true, Ordering::SeqCst);
    assert_eq!(
        c.recover(&owner(), &paused.session),
        Err(SessionError::StaleRevision)
    );
    host.ignore_replies.store(false, Ordering::SeqCst);
    host.capture_version.store(1, Ordering::SeqCst);
    assert_eq!(
        c.recover(&owner(), &paused.session),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(questions(&c, &paused), dependent);
    host.capture_version.store(0, Ordering::SeqCst);
    let resumed = c
        .execute(
            &owner(),
            reply_command(&paused, &dependent, "answer-dependency", value),
        )
        .unwrap();
    assert_eq!(resumed.state, SessionState::Runnable);
    let actual = c.details(&owner(), &resumed.session).unwrap();
    assert_eq!(actual.semantic_replies.len(), 2);
    assert_eq!(actual.budget, cp.budget);
    assert!(actual.accepted_consent.is_none());
    assert_eq!(
        continue_task(&c, &resumed).unwrap().state,
        SessionState::PendingConsent
    );
}

#[test]
fn connector_goal_can_pause_before_claiming_any_budget_or_effect() {
    let mut host = Host::connector_capture(false);
    host.semantic = Some(SemanticHost::default());
    let c = SessionCoordinator::new(Repository::default(), host);
    let initial = start(&c);
    let cp = c.details(&owner(), &initial.session).unwrap();
    assert_eq!(initial.state, SessionState::PendingClarification);
    let questions = questions(&c, &initial);
    let value = capture(cp.goal.scope()).relevant_facts.remove(0).value;
    let ready = c
        .execute(
            &owner(),
            reply_command(&initial, &questions, "connector-meaning", value),
        )
        .unwrap();
    let clarified = c.details(&owner(), &ready.session).unwrap();
    assert_eq!(ready.state, SessionState::Runnable);
    assert_eq!(clarified.resource_ledger, cp.resource_ledger);
    assert_eq!(clarified.budget, cp.budget);
    assert!(clarified.accepted_consent.is_none());
    assert!(clarified.snapshot.dispatch.is_none());
}

#[test]
fn approval_rechecks_expiry_and_live_withdrawal_after_preparing_the_artifact() {
    for (change, error) in [
        (3, SessionError::ExpiredInteraction),
        (8, SessionError::AuthorityDenied),
    ] {
        let c = coordinator(false);
        c.host.consent.store(1, Ordering::SeqCst);
        let pending = continue_task(&c, &start(&c)).unwrap();
        let checkpoint = c.details(&owner(), &pending.session).unwrap();
        let Some(PendingInteraction::Consent(binding)) = &checkpoint.pending else {
            panic!("consent pause required");
        };
        let consent = ConsentRecordRef(reference("revocable"));
        *c.host.grant.lock().unwrap() = Some(VerifiedConsent::from_trusted_record(
            consent.clone(),
            *binding.clone(),
            owner().principal,
        ));
        let at = mutation(&pending, "approve-raced");
        let key = CommandKey {
            owner: owner(),
            command: at.command.clone(),
        };
        c.host.change_at.store(1, Ordering::SeqCst);
        c.host.change.store(change, Ordering::SeqCst);
        assert_eq!(
            c.execute(
                &owner(),
                SessionCommand::Approve {
                    at,
                    pending: binding.pending.clone(),
                    consent,
                }
            ),
            Err(error)
        );
        assert_eq!(
            c.repository.command_outcome(&key),
            Err(SessionError::Unavailable)
        );
        assert_eq!(c.details(&owner(), &pending.session).unwrap(), checkpoint);
    }
}

#[test]
fn failed_interaction_id_derivation_keeps_the_restored_revision_and_budget() {
    for mode in ["source", "semantic", "consent", "artifact", "connector"] {
        let c = match mode {
            "semantic" => semantic_coordinator(),
            "connector" => {
                SessionCoordinator::new(Repository::default(), Host::connector_capture(false))
            }
            _ => coordinator(mode == "source"),
        };
        let mut snapshot = start(&c);
        if mode == "consent" {
            c.host.consent.store(1, Ordering::SeqCst);
            snapshot = continue_task(&c, &snapshot).unwrap();
        }
        let restored = {
            let mut rows = c.repository.rows.lock().unwrap();
            let cp = &mut rows.session.as_mut().unwrap().checkpoint;
            cp.snapshot.run = RunId::new("r".repeat(128)).unwrap();
            if let Some(PendingInteraction::Consent(binding)) = &mut cp.pending {
                binding.run = cp.snapshot.run.clone();
            }
            cp.validate().unwrap();
            cp.clone()
        };
        let result = if let Some(pending) = &snapshot.pending {
            c.host.now.store(pending.expires_at_ms, Ordering::SeqCst);
            c.recover(&owner(), &snapshot.session)
        } else {
            continue_task(&c, &snapshot)
        };
        assert_eq!(result, Err(SessionError::InvalidInput), "{mode}");
        assert_eq!(c.details(&owner(), &snapshot.session).unwrap(), restored);
    }
}
