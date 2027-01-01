//! PostgreSQL adapter failure/rollback tests, run by the disposable-host gate.
use super::*;
#[path = "session_store_development_tests.rs"]
mod development;
#[path = "session_store_handoff_tests.rs"]
mod handoff_tests;
use gateway_domain::{ContextScopeId, ExecutionProfile, OperatingMode, PlanStepId};
use std::time::{SystemTime, UNIX_EPOCH};
fn owner() -> OwnerBinding {
    OwnerBinding {
        principal: PrincipalId::new("operator").unwrap(),
        workspace: WorkspaceId::new("w").unwrap(),
        project: ProjectId::new("p").unwrap(),
        binding: BindingId::new("b").unwrap(),
        client_owner: ClientOwnerId::new("owner").unwrap(),
    }
}
fn reference(id: &str) -> RecordRef {
    content_reference(id, id.as_bytes()).unwrap()
}
fn checkpoint(repo: &PostgresSessionStore, id: &str) -> SessionCheckpoint {
    let mut intent: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/declarative-cli/intent.json"
    ))
    .unwrap();
    intent["desired_state"]["conditions"][0]["id"] = serde_json::json!("context-verified");
    intent["desired_state"]["conditions"][0]["subject"] =
        serde_json::json!("cg.context.projection.verified");
    intent["desired_state"]["expression"]["value"] = serde_json::json!("context-verified");
    let goal = SupportedArtifactGoal::validate(
        serde_json::from_value(intent).unwrap(),
        ArtifactGoalBasis {
            scope: repo.store.scope().clone(),
            plan: reference("plan"),
            step: PlanStepId::new("step").unwrap(),
            projection: reference("projection"),
            sources: vec![],
        },
    )
    .unwrap();
    let session = SessionId::new(id).unwrap();
    let initial_assessment = InitialAssessment {
        goal: content_reference(
            "supported-goal",
            &serde_json::to_vec(goal.intent()).unwrap(),
        )
        .unwrap(),
        authority: reference("authority"),
        outcome: "UNKNOWN".into(),
    };
    SessionCheckpoint {
        owner: owner(),
        goal: SupportedSessionGoal::artifact(goal),
        execution: RequestedExecution {
            mode: OperatingMode::Development,
            profile: ExecutionProfile::FullPath,
        },
        snapshot: SessionSnapshot {
            session: session.clone(),
            run: RunId::new(format!("run-{id}")).unwrap(),
            revision: Revision::new(1).unwrap(),
            state: SessionState::Runnable,
            pending: None,
            dispatch: None,
            dispatch_knowledge: DispatchKnowledge::None,
            command_outcome: Some(CommandOutcome {
                command: CommandId::new(id).unwrap(),
                session,
                revision: Revision::new(1).unwrap(),
            }),
            final_evidence: None,
        },
        budget: SessionBudget {
            actions: 0,
            retries: 0,
            max_actions: 3,
            max_retries: 1,
            deadline_ms: MAX_REVISION,
        },
        resource_ledger: None,
        pre_execution_goal: None,
        prepared_before: None,
        model_proposal: None,
        effect_claim: None,
        completed_steps: Vec::new(),
        pending: None,
        accepted_consent: None,
        authority_events: vec![],
        semantic_replies: vec![],
        selected_source: None,
        artifact: None,
        lease_until_ms: None,
        initial_assessment: Some(initial_assessment),
    }
}
fn repository() -> Option<PostgresSessionStore> {
    let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").ok()?;
    let scope = ContextScopeId::new(format!(
        "session-test-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
    .unwrap();
    Some(PostgresSessionStore::new(CognitiveStore::connect(&connection, scope).unwrap()).unwrap())
}
fn append(current: &FencedSession) -> JournalAppend {
    let mut next = current.checkpoint.clone();
    next.snapshot.revision = next.snapshot.revision.next().unwrap();
    JournalAppend {
        session: next.snapshot.session.clone(),
        expected_revision: current.checkpoint.snapshot.revision,
        fence: current.fence,
        command: None,
        next,
        records: vec![],
    }
}
fn pause(current: &FencedSession) -> JournalAppend {
    let mut transition = append(current);
    let cp = &mut transition.next;
    let pending = PendingRef {
        id: PendingId::new(format!("pending-{}", cp.snapshot.revision.value())).unwrap(),
        issued_revision: cp.snapshot.revision,
        expires_at_ms: MAX_REVISION,
    };
    let binding = ActionBinding {
        owner: cp.owner.clone(),
        session: cp.snapshot.session.clone(),
        run: cp.snapshot.run.clone(),
        pending: pending.id.clone(),
        issued_revision: pending.issued_revision,
        dispatch: DispatchId::new("compile").unwrap(),
        step: RecordId::new("step").unwrap(),
        action: reference("action"),
        arguments: reference("arguments"),
        artifact_basis: reference("basis"),
        authority: reference("authority"),
        expires_at_ms: pending.expires_at_ms,
    };
    cp.snapshot.state = SessionState::PendingConsent;
    cp.snapshot.pending = Some(pending);
    cp.snapshot.dispatch = Some(binding.dispatch.clone());
    cp.snapshot.dispatch_knowledge = DispatchKnowledge::Prepared;
    cp.pending = Some(PendingInteraction::Consent(Box::new(binding)));
    transition
}

#[test]
fn postgres_atomic_append_rejects_invalid_records_and_keeps_predecessor() {
    let Some(repo) = repository() else {
        return;
    };
    let cp = checkpoint(&repo, "atomic");
    let mut foreign = cp.clone();
    let mut basis = foreign.goal.as_artifact().unwrap().basis().clone();
    basis.scope = ContextScopeId::new("foreign").unwrap();
    foreign.goal = SupportedSessionGoal::artifact(
        SupportedArtifactGoal::validate(foreign.goal.intent().clone(), basis).unwrap(),
    );
    assert_eq!(
        repo.create(&CommandId::new("foreign").unwrap(), foreign),
        Err(SessionError::ScopeDenied)
    );
    let initial = repo
        .create(&CommandId::new("atomic").unwrap(), cp.clone())
        .unwrap();
    assert_eq!(
        repo.create(&CommandId::new("atomic").unwrap(), cp.clone()),
        Err(SessionError::Duplicate)
    );
    for fault in 0..7 {
        let mut transition = append(&initial);
        let bytes = b"{}".to_vec();
        let mut record = RecordWrite {
            reference: content_reference("compile", &bytes).unwrap(),
            kind: RecordKind::Artifact,
            bytes,
        };
        transition.next.artifact = Some(record.reference.clone());
        transition.next.snapshot.dispatch = Some(DispatchId::new("compile").unwrap());
        transition.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
        let expected = match fault {
            0 => {
                transition.fence = FenceToken::new(2).unwrap();
                SessionError::StaleRevision
            }
            1 => {
                transition.next.owner.principal = PrincipalId::new("foreign").unwrap();
                SessionError::ScopeDenied
            }
            2 => {
                record.bytes.push(b' ');
                SessionError::InvalidInput
            }
            3 => {
                transition.records = vec![record.clone(), record.clone(), record.clone()];
                SessionError::LimitExceeded
            }
            4 => {
                transition.next.artifact = None;
                SessionError::InvalidState
            }
            5 => {
                record.bytes = vec![0; 1_048_577];
                SessionError::InvalidInput
            }
            _ => {
                transition.next.budget.actions = 4;
                SessionError::LimitExceeded
            }
        };
        if transition.records.is_empty() {
            transition.records.push(record);
        }
        assert_eq!(repo.append(&owner(), transition), Err(expected));
        assert_eq!(repo.load(&owner(), &cp.snapshot.session).unwrap(), initial);
    }
    let bytes = b"{}".to_vec();
    let reference = content_reference("compile", &bytes).unwrap();
    let mut transition = append(&initial);
    transition.next.artifact = Some(reference.clone());
    transition.next.snapshot.dispatch = Some(DispatchId::new("compile").unwrap());
    transition.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
    transition.records.push(RecordWrite {
        reference: reference.clone(),
        kind: RecordKind::Artifact,
        bytes: bytes.clone(),
    });
    let committed = repo.append(&owner(), transition).unwrap();
    assert_eq!(repo.load_artifact(&owner(), &reference).unwrap(), bytes);
    assert_eq!(
        repo.record_kind(&owner(), &reference).unwrap(),
        RecordKind::Artifact
    );
    let mut duplicate = append(&committed);
    duplicate.records.push(RecordWrite {
        reference: reference.clone(),
        kind: RecordKind::Artifact,
        bytes,
    });
    assert_eq!(
        repo.append(&owner(), duplicate),
        Err(SessionError::Duplicate)
    );
    assert_eq!(
        repo.load(&owner(), &cp.snapshot.session).unwrap(),
        committed
    );
    assert_eq!(
        repo.load_artifact(&owner(), &super::content_reference("absent", b"?").unwrap()),
        Err(SessionError::Unavailable)
    );
    let mut invalid = checkpoint(&repo, "invalid");
    invalid.snapshot.revision = Revision::new(2).unwrap();
    assert_eq!(
        repo.create(&CommandId::new("invalid").unwrap(), invalid),
        Err(SessionError::InvalidState)
    );
}
#[test]
fn postgres_trusted_grants_preserve_denial_withdrawal_and_consumed_history() {
    for decision in ["deny", "withdraw", "consume-withdraw"] {
        let Some(repo) = repository() else {
            return;
        };
        let cp = checkpoint(&repo, decision);
        let current = repo.create(&CommandId::new(decision).unwrap(), cp).unwrap();
        let base = gateway_domain::context_content_digest(b"authority");
        let step = PlanStepId::new("step").unwrap();
        repo.reserve_solver(
            &solver::Work {
                session: &current,
                step: &step,
                base: &base,
            },
            solver_reservation(),
        )
        .unwrap();
        let pending = repo.append(&owner(), pause(&current)).unwrap();
        let target = pending.checkpoint.snapshot.pending.as_ref().unwrap();
        let mut stale = target.clone();
        stale.issued_revision = current.checkpoint.snapshot.revision;
        assert_eq!(
            repo.issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                "approve",
                100,
                Some(&stale),
            ),
            Err(SessionError::InvalidInteraction)
        );
        let mut foreign = owner();
        foreign.client_owner = ClientOwnerId::new("foreign").unwrap();
        assert_eq!(
            repo.load(&foreign, &pending.checkpoint.snapshot.session),
            Err(SessionError::ScopeDenied)
        );
        assert_eq!(
            repo.issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                "bad",
                100,
                None,
            ),
            Err(SessionError::InvalidInput)
        );
        assert_eq!(
            repo.issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                "approve",
                MAX_REVISION,
                None,
            ),
            Err(SessionError::ExpiredInteraction)
        );
        let reference = repo
            .issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                if decision == "deny" {
                    "deny"
                } else {
                    "approve"
                },
                100,
                Some(target),
            )
            .unwrap();
        if decision != "deny" {
            let reference = ConsentRecordRef(reference.unwrap());
            assert_eq!(
                repo.issue(
                    &owner(),
                    &pending.checkpoint.snapshot.session,
                    &owner().principal,
                    "approve",
                    100,
                    None,
                ),
                Err(SessionError::Duplicate)
            );
            let ConsentStatus::Granted(grant) = repo.consent(&owner(), &reference).unwrap() else {
                panic!("trusted grant")
            };
            assert_eq!(
                repo.consent(&foreign, &reference),
                Err(SessionError::Unavailable)
            );
            if decision == "consume-withdraw" {
                let mut transition = append(&pending);
                transition.next.accepted_consent = Some(grant.evidence().clone());
                transition.next.pending = None;
                transition.next.snapshot.pending = None;
                transition.next.snapshot.state = SessionState::Runnable;
                repo.append(&owner(), transition).unwrap();
            }
            repo.issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                "withdraw",
                100,
                None,
            )
            .unwrap();
            assert_eq!(
                repo.consent(&owner(), &reference).unwrap(),
                ConsentStatus::Withdrawn
            );
        } else {
            let denied = repo
                .run(|journal| Ok(journal.grants[0].reference.clone()))
                .unwrap();
            assert_eq!(
                repo.consent(&owner(), &denied).unwrap(),
                ConsentStatus::Denied
            );
        }
        let stopped = repo
            .load(&owner(), &pending.checkpoint.snapshot.session)
            .unwrap();
        assert_eq!(stopped.checkpoint.snapshot.state, SessionState::Failed);
        assert_eq!(stopped.checkpoint.authority_events.len(), 1);
        assert_eq!(
            repo.issue(
                &owner(),
                &pending.checkpoint.snapshot.session,
                &owner().principal,
                "approve",
                100,
                None,
            ),
            Err(SessionError::InvalidState)
        );
        repo.read(|j| {
            assert!(
                j.sessions[0]
                    .solver_ledgers
                    .as_ref()
                    .unwrap()
                    .contains_key("step")
            );
            Ok(())
        })
        .unwrap();
    }
}
#[test]
fn corrupted_journal_versions_links_and_digest_fail_closed() {
    let Some(repo) = repository() else {
        return;
    };
    let cp = checkpoint(&repo, "corrupt");
    repo.create(&CommandId::new("corrupt").unwrap(), cp)
        .unwrap();
    for fault in 0..9 {
        let original = repo
            .run(|journal| serde_json::to_value(&*journal).map_err(|_| SessionError::InvalidInput))
            .unwrap();
        let mut wire = original.clone();
        match fault {
            0 => wire["schema_version"] = serde_json::json!(9),
            1 => wire["sessions"][0]["fence"] = serde_json::json!(0),
            2 => wire["sessions"][0]["checkpoint"]["snapshot"]["revision"] = serde_json::json!(0),
            3 => {
                wire["sessions"][0]["checkpoint"]["selected_source"] =
                    serde_json::to_value(reference("unknown")).unwrap()
            }
            4 => wire["commands"] = serde_json::json!([]),
            5 => {
                let row = wire["sessions"][0].clone();
                wire["sessions"].as_array_mut().unwrap().push(row);
            }
            6 => {
                wire["sessions"][0]["checkpoint"]["artifact"] =
                    serde_json::to_value(reference("missing")).unwrap()
            }
            7 => {
                let cmd = wire["commands"][0].clone();
                wire["commands"].as_array_mut().unwrap().push(cmd);
            }
            _ => wire["sessions"][0]["checkpoint"]["basis"]["scope"] = serde_json::json!("foreign"),
        }
        // Write through the raw transaction owner to represent retained damaged data.
        repo.store
            .transact::<serde_json::Value, _, SessionError>(
                "task-sessions-v2",
                &serde_json::Value::Null,
                |stored| {
                    *stored = wire;
                    Ok(())
                },
            )
            .unwrap();
        assert!(
            repo.load(&owner(), &SessionId::new("corrupt").unwrap())
                .is_err()
        );
        repo.store
            .transact::<serde_json::Value, _, SessionError>(
                "task-sessions-v2",
                &serde_json::Value::Null,
                |stored| {
                    *stored = original;
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(
        SessionError::from(StoreError::CommitUnknown),
        SessionError::OutcomeUnknown
    );
    assert_eq!(
        SessionError::from(StoreError::Limit),
        SessionError::LimitExceeded
    );
    assert!(matches!(
        CognitiveStore::connect("invalid connection", ContextScopeId::new("p").unwrap()),
        Err(StoreError::Storage)
    ));
}

#[test]
fn postgres_commit_ambiguity_and_checksum_damage_are_explicit() {
    let Some(repo) = repository() else {
        return;
    };
    let scope = repo.store.scope().as_str().to_string();
    let cp = checkpoint(&repo, "ambiguous");
    repo.create(&CommandId::new("ambiguous").unwrap(), cp)
        .unwrap();
    let connection = std::env::var("CG_TEST_ADMIN_DATABASE").unwrap();
    let mut database = postgres::Client::connect(&connection, postgres::NoTls).unwrap();
    let name = format!(
        "cg_failure_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    database.batch_execute(&format!("CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.scope='{scope}' THEN RAISE EXCEPTION 'qualification deferred commit failure'; END IF; RETURN NEW; END $$; CREATE CONSTRAINT TRIGGER {name} AFTER UPDATE ON cg_cognitive_journals DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION {name}();")).unwrap();
    let current = repo
        .load(&owner(), &SessionId::new("ambiguous").unwrap())
        .unwrap();
    let result = repo.append(&owner(), append(&current));
    database
        .batch_execute(&format!(
            "DROP TRIGGER {name} ON cg_cognitive_journals; DROP FUNCTION {name}();"
        ))
        .unwrap();
    assert_eq!(result, Err(SessionError::OutcomeUnknown));
    assert_eq!(
        repo.load(&owner(), &SessionId::new("ambiguous").unwrap())
            .unwrap(),
        current
    );
    // Keep the cached digest but change the committed bytes behind it.
    database.execute("UPDATE cg_cognitive_journals SET payload=payload || ' ' WHERE scope=$1 AND kind='task-sessions-v2'",&[&scope]).unwrap();
    assert_eq!(
        repo.load(&owner(), &SessionId::new("ambiguous").unwrap()),
        Err(SessionError::StorageUnavailable)
    );
}

#[test]
fn terminal_revocation_updates_authority_audit_without_revising_the_task() {
    let Some(repo) = repository() else {
        return;
    };
    let cp = checkpoint(&repo, "terminal-audit");
    let initial = repo
        .create(&CommandId::new("terminal-audit").unwrap(), cp)
        .unwrap();
    let pending = repo.append(&owner(), pause(&initial)).unwrap();
    let reference = ConsentRecordRef(
        repo.issue(
            &owner(),
            &pending.checkpoint.snapshot.session,
            &owner().principal,
            "approve",
            100,
            None,
        )
        .unwrap()
        .unwrap(),
    );
    let mut transition = append(&pending);
    transition.next.snapshot.state = SessionState::Cancelled;
    transition.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
    transition.next.snapshot.pending = None;
    transition.next.pending = None;
    let terminal = repo.append(&owner(), transition).unwrap();
    // Force the withdrawal through the archived authority path.
    for i in 0..63 {
        start_session(&repo, &format!("other-{i}")).unwrap();
    }
    start_session(&repo, "reclaimed").unwrap();
    assert_eq!(repo.read(|j| Ok(j.grants.len())).unwrap(), 0);
    repo.issue(
        &owner(),
        &terminal.checkpoint.snapshot.session,
        &owner().principal,
        "withdraw",
        MAX_REVISION,
        pending.checkpoint.snapshot.pending.as_ref(),
    )
    .unwrap();
    assert_eq!(
        repo.consent(&owner(), &reference).unwrap(),
        ConsentStatus::Withdrawn
    );
    assert_eq!(
        repo.load(&owner(), &terminal.checkpoint.snapshot.session)
            .unwrap(),
        terminal
    );
    assert_eq!(
        repo.issue(
            &owner(),
            &terminal.checkpoint.snapshot.session,
            &owner().principal,
            "withdraw",
            100,
            None,
        ),
        Err(SessionError::Unavailable)
    );
    let mut invalid = checkpoint(&repo, "no-assessment");
    invalid.initial_assessment = None;
    assert_eq!(
        repo.create(&CommandId::new("no-assessment").unwrap(), invalid),
        Err(SessionError::InvalidState)
    );
}

#[test]
fn postgres_checkpoint_goal_wire_preserves_legacy_artifact_and_rejects_ambiguous_goals() {
    let Some(repo) = repository() else { return };
    let artifact = checkpoint(&repo, "legacy-goal-wire");
    let legacy = serde_json::to_value(Checkpoint::from_typed(&artifact)).unwrap();
    for new_field in ["connector_goal", "resource_ledger", "pre_execution_goal"] {
        assert!(
            legacy.get(new_field).is_none(),
            "legacy artifact wire gained {new_field}"
        );
    }
    assert!(legacy["basis"].is_object());
    let decoded: Checkpoint = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(decoded.typed().unwrap(), artifact);
    assert_eq!(serde_json::to_value(decoded).unwrap(), legacy);
    let condition = artifact.goal.intent().desired_state().conditions()[0]
        .id()
        .clone();
    let connector = SupportedConnectorGoal::from_host_registration(
        artifact.goal.intent().clone(),
        repo.store.scope().clone(),
        reference("native-plan"),
        vec![PlanStepId::new("native-read-step").unwrap()],
        vec![
            ConditionObservationMapping::new(
                condition,
                gateway_domain::SourceId::new("native-source").unwrap(),
                gateway_domain::CapabilityId::new("native.inspect").unwrap(),
                gateway_application::connectors::ConnectorOperationClass::Inspect,
            )
            .unwrap(),
        ],
    )
    .unwrap();
    let mut cp = artifact.clone();
    cp.goal = SupportedSessionGoal::connector(connector);
    cp.resource_ledger = Some(
        SessionResourceLedger::new(SessionResourceLimits {
            cost_unit: gateway_domain::ReferenceId::new("fixture-read-units").unwrap(),
            amounts: SessionResourceAmounts {
                connector_calls: 1,
                ..Default::default()
            },
        })
        .unwrap(),
    );
    let wire = serde_json::to_value(Checkpoint::from_typed(&cp)).unwrap();
    assert!(wire.get("basis").is_none());
    assert_eq!(
        serde_json::from_value::<Checkpoint>(wire.clone())
            .unwrap()
            .typed()
            .unwrap(),
        cp
    );
    for fault in [
        "both",
        "neither",
        "duplicate-step",
        "foreign-condition",
        "mutating-evidence",
    ] {
        let mut damaged = wire.clone();
        match fault {
            "both" => damaged["basis"] = legacy["basis"].clone(),
            "neither" => {
                damaged.as_object_mut().unwrap().remove("connector_goal");
            }
            "duplicate-step" => {
                damaged["connector_goal"]["steps"] =
                    serde_json::json!(["native-read-step", "native-read-step"])
            }
            "foreign-condition" => {
                damaged["connector_goal"]["observations"][0]["condition"] =
                    serde_json::json!("foreign-condition")
            }
            _ => {
                damaged["connector_goal"]["observations"][0]["operation_class"] =
                    serde_json::json!("mutate")
            }
        }
        assert!(
            serde_json::from_value::<Checkpoint>(damaged)
                .map_err(|_| SessionError::StorageUnavailable)
                .and_then(|wire| wire.typed())
                .is_err(),
            "{fault}"
        );
    }
}

#[path = "session_store_goal_tests.rs"]
mod observed_goal_tests;

#[test]
fn postgres_reopens_semantic_interaction_and_preserves_a_consumed_budget() {
    let Some(repo) = repository() else { return };
    let cp = checkpoint(&repo, "semantic-resume");
    let scope = cp.goal.scope().clone();
    let command = CommandId::new("semantic-resume").unwrap();
    let initial = repo.create(&command, cp).unwrap();
    let mut pause = append(&initial);
    pause.next.budget.reserve(100, true).unwrap();
    let pending = PendingRef {
        id: PendingId::new("semantic-pause").unwrap(),
        issued_revision: pause.next.snapshot.revision,
        expires_at_ms: 1000,
    };
    let binding = serde_json::from_str::<serde_json::Value>(include_str!(
        "../../../tests/fixtures/interpretation-v1/pronoun.json"
    ))
    .unwrap()["binding"]
        .to_string()
        .replace("project-p", scope.as_str());
    let question_id = format!("q-{}", "c".repeat(64));
    let questions: SemanticQuestionSet = serde_json::from_value(serde_json::json!({
        "pending":pending,
        "plan":{"version":"1.0", "binding":serde_json::from_str::<serde_json::Value>(&binding).unwrap(),
            "semantic_revision":"a".repeat(64), "capture_digest":"b".repeat(64),
            "questions":[{"id":question_id,"field":"target","expected":"Literal",
                "reason":"MISSING_REQUIRED_FIELD","diagnostic":"SEM_MISSING_REQUIRED_FIELD"}]}
    })).unwrap();
    pause.next.snapshot.state = SessionState::PendingClarification;
    pause.next.snapshot.pending = Some(pending.clone());
    pause.next.pending = Some(PendingInteraction::Semantic(Box::new(questions)));
    let paused = repo.append(&owner(), pause).unwrap();
    let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    let reopen = || {
        PostgresSessionStore::new(CognitiveStore::connect(&connection, scope.clone()).unwrap())
            .unwrap()
    };
    drop(repo);
    let repo = reopen();
    let session = &paused.checkpoint.snapshot.session;
    assert_eq!(repo.load(&owner(), session).unwrap(), paused);
    let mut reply = append(&paused);
    let command = CommandId::new("semantic-reply").unwrap();
    reply.next.snapshot.command_outcome = Some(CommandOutcome {
        command: command.clone(),
        session: session.clone(),
        revision: reply.next.snapshot.revision,
    });
    reply.command = Some(command.clone());
    reply.next.pending = None;
    reply.next.snapshot.pending = None;
    reply.next.snapshot.state = SessionState::Runnable;
    reply.next.semantic_replies.push(SemanticReply {
        pending,
        question: RecordId::new(question_id).unwrap(),
        field: "target".parse().unwrap(),
        value: Box::new(
            gateway_domain::interpretation::InterpretationValue::Literal(
                gateway_domain::TypedValue::set(vec![
                    gateway_domain::TypedValue::Integer(1),
                    gateway_domain::TypedValue::Integer(2),
                ])
                .unwrap(),
            ),
        ),
    });
    for fault in 0..5 {
        let mut next = reply.next.clone();
        let mut command = reply.command.clone();
        match fault {
            0 => command = None,
            1 => next.budget.actions += 1,
            2 => next.semantic_replies[0].field = "wrong.field".parse().unwrap(),
            3 => next.semantic_replies[0].pending.issued_revision = next.snapshot.revision,
            _ => next.semantic_replies[0].pending.issued_revision = Revision::new(0).unwrap(),
        }
        let invalid = JournalAppend {
            session: reply.session.clone(),
            expected_revision: reply.expected_revision,
            fence: reply.fence,
            command,
            next,
            records: vec![],
        };
        assert_eq!(
            repo.append(&owner(), invalid),
            Err(SessionError::InvalidInteraction)
        );
    }
    let accepted = repo.append(&owner(), reply).unwrap();
    drop(repo);
    let repo = reopen();
    let reloaded = repo.load(&owner(), session).unwrap();
    assert_eq!(reloaded, accepted);
    assert_eq!(reloaded.checkpoint.budget, paused.checkpoint.budget);
    assert_eq!(reloaded.checkpoint.budget.actions, 1);
    assert_eq!(reloaded.checkpoint.budget.retries, 1);
    assert!(reloaded.checkpoint.accepted_consent.is_none());
    assert_eq!(
        repo.command_outcome(&CommandKey {
            owner: owner(),
            command
        })
        .unwrap()
        .revision,
        accepted.checkpoint.snapshot.revision
    );
}

#[test]
fn scope_dispatch_backpressure_leaves_the_refused_claim_retryable() {
    let Some(repo) = repository() else { return };
    let sessions: Vec<_> = (0..9)
        .map(|index| {
            let name = format!("budget-{index}");
            repo.create(&CommandId::new(&name).unwrap(), checkpoint(&repo, &name))
                .unwrap()
        })
        .collect();
    let claim = |current: &FencedSession| {
        let mut transition = append(current);
        transition.next.budget.reserve(1, false).unwrap();
        transition.next.snapshot.state = SessionState::Dispatching;
        transition.next.snapshot.dispatch = Some(DispatchId::new("reserved").unwrap());
        transition.next.snapshot.dispatch_knowledge = DispatchKnowledge::Reserved;
        transition.next.lease_until_ms = Some(100);
        transition
    };
    let mut running: Vec<_> = sessions[..7]
        .iter()
        .map(|session| repo.append(&owner(), claim(session)).unwrap())
        .collect();
    let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    let peer = PostgresSessionStore::new(
        CognitiveStore::connect(&connection, repo.store.scope().clone()).unwrap(),
    )
    .unwrap();
    let (left, right) = std::thread::scope(|threads| {
        let first = threads.spawn(|| repo.append(&owner(), claim(&sessions[7])));
        let second = threads.spawn(|| peer.append(&owner(), claim(&sessions[8])));
        (first.join().unwrap(), second.join().unwrap())
    });
    let (admitted, waiting) = match (left, right) {
        (Ok(claimed), Err(SessionError::LimitExceeded)) => (claimed, &sessions[8]),
        (Err(SessionError::LimitExceeded), Ok(claimed)) => (claimed, &sessions[7]),
        other => panic!("expected exactly one final slot: {other:?}"),
    };
    running.push(admitted);
    assert_eq!(
        repo.load(&owner(), &waiting.checkpoint.snapshot.session)
            .unwrap(),
        *waiting
    );

    let mut stop = append(&running[0]);
    stop.next.snapshot.state = SessionState::Cancelled;
    stop.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
    stop.next.lease_until_ms = None;
    repo.append(&owner(), stop).unwrap();
    assert_eq!(
        repo.append(&owner(), claim(waiting))
            .unwrap()
            .checkpoint
            .budget
            .actions,
        1
    );
}

#[test]
fn postgres_consent_reauthenticates_after_restart_and_rejects_journal_substitution() {
    let Some(repo) = repository() else { return };
    let cp = checkpoint(&repo, "signed");
    let current = repo.create(&CommandId::new("signed").unwrap(), cp).unwrap();
    let pending = repo.append(&owner(), pause(&current)).unwrap();
    let id = &pending.checkpoint.snapshot.session;
    assert_eq!(
        repo.issue(
            &owner(),
            id,
            &PrincipalId::new("foreign").unwrap(),
            "approve",
            100,
            None
        ),
        Err(SessionError::AuthorityDenied)
    );
    let reference = ConsentRecordRef(
        repo.issue(&owner(), id, &owner().principal, "approve", 100, None)
            .unwrap()
            .unwrap(),
    );
    let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    let scope = repo.store.scope().clone();
    let reopen = || {
        PostgresSessionStore::new(CognitiveStore::connect(&connection, scope.clone()).unwrap())
            .unwrap()
    };
    let peer = reopen();
    let ConsentStatus::Granted(grant) = peer.consent(&owner(), &reference).unwrap() else {
        panic!("grant")
    };
    let approval = |evidence| {
        let mut transition = append(&pending);
        transition.next.accepted_consent = Some(evidence);
        transition.next.pending = None;
        transition.next.snapshot.pending = None;
        transition.next.snapshot.state = SessionState::Runnable;
        transition
    };
    let foreign = ConsentAuthority::new([42; 32])
        .sign(
            grant.binding().clone(),
            owner().principal,
            GrantState::Granted,
        )
        .unwrap();
    assert_eq!(foreign.record(), grant.record());
    assert_eq!(
        repo.append(&owner(), approval(foreign)),
        Err(SessionError::AuthorityDenied)
    );
    repo.append(&owner(), approval(grant.evidence().clone()))
        .unwrap();
    assert_eq!(
        repo.append(&owner(), approval(grant.evidence().clone())),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(
        peer.run(|j| {
            j.grants.clear();
            Ok(())
        }),
        Err(SessionError::StorageUnavailable)
    );
    assert_eq!(
        peer.run(|j| {
            j.sessions[0]
                .checkpoint
                .accepted_consent
                .as_mut()
                .unwrap()
                .tag[0] ^= 1;
            Ok(())
        }),
        Err(SessionError::AuthorityDenied)
    );
    repo.issue(&owner(), id, &owner().principal, "withdraw", 100, None)
        .unwrap();
    assert_eq!(
        peer.consent(&owner(), &reference).unwrap(),
        ConsentStatus::Withdrawn
    );
    assert_eq!(
        reopen().consent(&owner(), &reference).unwrap(),
        ConsentStatus::Withdrawn
    );
    // Recompute the outer journal checksum like an independent journal writer.
    repo.store
        .transact("task-sessions-v2", &Journal::initial(), |j| {
            j.grants[0].status = GrantState::Granted;
            Ok::<_, SessionError>(())
        })
        .unwrap();
    assert_eq!(
        peer.consent(&owner(), &reference),
        Err(SessionError::AuthorityDenied)
    );
    assert_eq!(
        reopen().consent(&owner(), &reference),
        Err(SessionError::AuthorityDenied)
    );
}

fn start_session(repo: &PostgresSessionStore, name: &str) -> Result<FencedSession, SessionError> {
    repo.create(&CommandId::new(name).unwrap(), checkpoint(repo, name))
}

fn reconnect(repo: &PostgresSessionStore) -> PostgresSessionStore {
    let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    PostgresSessionStore::new(
        CognitiveStore::connect(&connection, repo.store.scope().clone()).unwrap(),
    )
    .unwrap()
}

fn cancel_session(repo: &PostgresSessionStore, current: &FencedSession) -> FencedSession {
    let mut stop = append(current);
    stop.next.snapshot.state = SessionState::Cancelled;
    repo.append(&owner(), stop).unwrap()
}

#[test]
fn postgres_session_saturation_reclaims_exactly_one_slot_across_hosts() {
    let Some(repo) = repository() else { return };
    let pending = repo
        .append(&owner(), pause(&start_session(&repo, "waiting").unwrap()))
        .unwrap();
    let mut claim = append(&start_session(&repo, "running").unwrap());
    claim.next.budget.reserve(1, false).unwrap();
    claim.next.snapshot.state = SessionState::Dispatching;
    claim.next.snapshot.dispatch = Some(DispatchId::new("reserved").unwrap());
    claim.next.snapshot.dispatch_knowledge = DispatchKnowledge::Reserved;
    claim.next.lease_until_ms = Some(100);
    let running = repo.append(&owner(), claim).unwrap();
    let first = start_session(&repo, "retire").unwrap();
    for i in 0..61 {
        start_session(&repo, &format!("protected-{i}")).unwrap();
    }
    assert_eq!(
        start_session(&repo, "retry"),
        Err(SessionError::LimitExceeded)
    );
    let terminal = cancel_session(&repo, &first);
    // Duplicate admission rolls the split and its indexes back together.
    assert_eq!(start_session(&repo, "retire"), Err(SessionError::Duplicate));
    assert!(repo.read(|j| Ok(j.retention.is_none())).unwrap());
    let peer = reconnect(&repo);
    let (a, b) = std::thread::scope(|threads| {
        let a = threads.spawn(|| start_session(&repo, "retry"));
        let b = threads.spawn(|| start_session(&peer, "competing"));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert!(
        matches!(
            (&a, &b),
            (Ok(_), Err(SessionError::LimitExceeded)) | (Err(SessionError::LimitExceeded), Ok(_))
        ),
        "{a:?} {b:?}"
    );
    for expected in [pending, running, terminal] {
        assert_eq!(
            peer.load(&owner(), &expected.checkpoint.snapshot.session)
                .unwrap(),
            expected
        );
    }
}

#[test]
fn postgres_terminal_churn_preserves_records_and_replay_after_reconnect() {
    let Some(repo) = repository() else { return };
    let mut write = append(&start_session(&repo, "original").unwrap());
    let record = content_reference("compile", b"{}").unwrap();
    write.next.artifact = Some(record.clone());
    write.next.snapshot.dispatch = Some(DispatchId::new("compile").unwrap());
    write.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
    write.records.push(RecordWrite {
        reference: record.clone(),
        kind: RecordKind::Artifact,
        bytes: b"{}".to_vec(),
    });
    let terminal = cancel_session(&repo, &repo.append(&owner(), write).unwrap());
    for i in 1..=192 {
        cancel_session(&repo, &start_session(&repo, &format!("churn-{i}")).unwrap());
    }
    let peer = reconnect(&repo);
    peer.read(|j| {
        assert_eq!(j.sessions.len(), 1);
        assert_eq!(j.commands.len(), 1);
        assert!(j.records.is_empty());
        let metrics = serde_json::to_value(j.retention).unwrap();
        assert_eq!(metrics["batches"], 3);
        assert_eq!(metrics["archived_sessions"], 192);
        Ok(())
    })
    .unwrap();
    let id = &terminal.checkpoint.snapshot.session;
    assert_eq!(peer.load(&owner(), id).unwrap(), terminal);
    let key = CommandKey {
        owner: owner(),
        command: CommandId::new("original").unwrap(),
    };
    assert_eq!(peer.command_outcome(&key).unwrap().session, *id);
    assert_eq!(peer.load_artifact(&owner(), &record).unwrap(), b"{}");
    assert_eq!(
        peer.record_kind(&owner(), &record).unwrap(),
        RecordKind::Artifact
    );
    let mut other = owner();
    other.principal = PrincipalId::new("foreign").unwrap();
    assert_eq!(peer.load(&other, id), Err(SessionError::ScopeDenied));
    assert_eq!(
        peer.load_artifact(&other, &record),
        Err(SessionError::Unavailable)
    );
    let mut collision = checkpoint(&peer, "different");
    collision.snapshot.command_outcome.as_mut().unwrap().command = key.command.clone();
    assert_eq!(
        peer.create(&key.command, collision),
        Err(SessionError::Duplicate)
    );
    let mut db = peer.database().get().unwrap();
    assert_eq!(db.execute("UPDATE cg_cognitive_journals SET digest='invalid' WHERE scope=$1 AND kind='task-archive-v2-1'", &[&peer.store.scope().as_str()]).unwrap(),1);
    assert_eq!(
        peer.load(&owner(), id),
        Err(SessionError::StorageUnavailable)
    );
}

#[test]
fn postgres_durable_quota_stops_only_starts_and_recovers_after_operator_increase() {
    let Some(repo) = repository() else { return };
    let configured = |limit: u64| {
        let connection = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
        let connection = format!("{connection} options='-c cg.max_retained_sessions={limit}'");
        PostgresSessionStore::new(
            CognitiveStore::connect(&connection, repo.store.scope().clone()).unwrap(),
        )
        .unwrap()
    };
    let limited = configured(1);
    let first = start_session(&limited, "first").unwrap();
    assert_eq!(
        start_session(&limited, "second"),
        Err(SessionError::LimitExceeded)
    );
    let cancelled = cancel_session(&limited, &first);
    assert_eq!(limited.archive_terminal().unwrap(), 1);
    assert_eq!(
        start_session(&configured(1), "second"),
        Err(SessionError::LimitExceeded)
    );
    let expanded = configured(2);
    start_session(&expanded, "second").unwrap();
    assert_eq!(
        expanded
            .load(&owner(), &first.checkpoint.snapshot.session)
            .unwrap(),
        cancelled
    );
}

#[test]
fn postgres_full_command_ledger_reserves_cancellation_and_archives_replay_keys() {
    let Some(repo) = repository() else { return };
    let initial = start_session(&repo, "long-running").unwrap();
    let id = initial.checkpoint.snapshot.session.clone();
    // Seed a long, validated history in one transaction to avoid 4095 full rewrites.
    repo.run(|j| {
        for revision in 2..MAX_ENTRIES as u64 {
            let command = CommandId::new(format!("history-{revision}")).unwrap();
            let outcome = CommandOutcome {
                command: command.clone(),
                session: id.clone(),
                revision: Revision::new(revision)?,
            };
            let current = &mut j.sessions[0];
            current.checkpoint.snapshot.revision = outcome.revision;
            current.checkpoint.snapshot.command_outcome = Some(outcome.clone());
            current.fence = revision;
            j.commands.push(Ledger {
                key: CommandKey {
                    owner: owner(),
                    command,
                },
                outcome,
            });
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        start_session(&repo, "next"),
        Err(SessionError::LimitExceeded)
    );
    let current = repo.load(&owner(), &id).unwrap();
    let mut stop = append(&current);
    let command = CommandId::new("last-cancel").unwrap();
    stop.command = Some(command.clone());
    stop.next.snapshot.command_outcome = Some(CommandOutcome {
        command: command.clone(),
        session: id.clone(),
        revision: stop.next.snapshot.revision,
    });
    stop.next.snapshot.state = SessionState::Cancelled;
    repo.append(&owner(), stop).unwrap();
    start_session(&repo, "next").unwrap();
    assert_eq!(repo.read(|j| Ok(j.commands.len())).unwrap(), 1);
    let key = CommandKey {
        owner: owner(),
        command,
    };
    assert_eq!(reconnect(&repo).command_outcome(&key).unwrap().session, id);
}

fn solver_reservation() -> solver::Reservation<'static> {
    solver::Reservation {
        trace: None,
        candidate: "local",
        cost: 0,
        latency_ms: 10,
        request: gateway_domain::context_content_digest(b"same-step"),
        budget: solver::Budget {
            attempts: 1,
            cost: 0,
            unit: "microcredits".into(),
            latency_ms: 30000,
        },
    }
}

#[test]
fn solver_binding_and_first_attempt_roll_back_together() {
    let Some(repo) = repository() else { return };
    let id = "rollback";
    let session = repo
        .create(&CommandId::new(id).unwrap(), checkpoint(&repo, id))
        .unwrap();
    let step = PlanStepId::new("step").unwrap();
    let base = gateway_domain::context_content_digest(b"base");
    let work = solver::Work {
        session: &session,
        step: &step,
        base: &base,
    };
    let scope = repo.store.scope().as_str();
    let mut db = postgres::Client::connect(
        &std::env::var("CG_TEST_ADMIN_DATABASE").unwrap(),
        postgres::NoTls,
    )
    .unwrap();
    let name = format!(
        "cg_solver_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    db.batch_execute(&format!(
        "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN IF NEW.scope='{scope}' AND NEW.kind LIKE 'solver-v1-%' THEN
            RAISE EXCEPTION 'fixture failure after session update';
         END IF; RETURN NEW; END $$;
         CREATE TRIGGER {name} BEFORE UPDATE ON cg_cognitive_journals
         FOR EACH ROW EXECUTE FUNCTION {name}();"
    ))
    .unwrap();
    let rejected = repo.reserve_solver(&work, solver_reservation());
    db.batch_execute(&format!(
        "DROP TRIGGER {name} ON cg_cognitive_journals; DROP FUNCTION {name}();"
    ))
    .unwrap();
    assert_eq!(rejected.unwrap_err(), SessionError::StorageUnavailable);
    let peer = reconnect(&repo);
    assert!(peer.solver_history(&work).unwrap().is_none());
    peer.read(|j| {
        assert!(j.sessions[0].solver_ledgers.as_ref().unwrap().is_empty());
        Ok(())
    })
    .unwrap();
    peer.reserve_solver(&work, solver_reservation()).unwrap();
    // A surviving binding must never recreate a missing ledger.
    assert_eq!(
        db.execute(
            "DELETE FROM cg_cognitive_journals WHERE scope=$1 AND kind LIKE 'solver-v1-%'",
            &[&scope],
        )
        .unwrap(),
        1
    );
    assert_eq!(
        repo.reserve_solver(&work, solver_reservation())
            .unwrap_err(),
        SessionError::OutcomeUnknown
    );
    assert!(peer.solver_history(&work).unwrap().is_none());
}

#[test]
fn solver_unmapped_sessions_cannot_adopt_ledgers_or_switch_bases() {
    use gateway_domain::context_content_digest;
    let Some(repo) = repository() else { return };
    let id = "unmapped";
    let session = repo
        .create(&CommandId::new(id).unwrap(), checkpoint(&repo, id))
        .unwrap();
    let step = PlanStepId::new("step").unwrap();
    let base = context_content_digest(b"base");
    let work = solver::Work {
        session: &session,
        step: &step,
        base: &base,
    };
    let ticket = repo.reserve_solver(&work, solver_reservation()).unwrap();
    repo.record_solver(
        ticket,
        solver::Outcome::Unknown,
        context_content_digest(b"lost"),
    )
    .unwrap();
    let peer = reconnect(&repo);
    for marker in [Some(Default::default()), None] {
        repo.run(|j| {
            j.sessions[0].solver_ledgers = marker;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            peer.reserve_solver(&work, solver_reservation())
                .unwrap_err(),
            SessionError::OutcomeUnknown
        );
    }
    let next = context_content_digest(b"changed");
    assert_eq!(
        peer.reserve_solver(
            &solver::Work {
                base: &next,
                ..work
            },
            solver_reservation()
        )
        .unwrap_err(),
        SessionError::OutcomeUnknown
    );
    assert_eq!(
        peer.solver_history(&work).unwrap().unwrap().attempts.len(),
        1
    );
    peer.append(&owner(), append(&session)).unwrap();
}

#[test]
fn solver_concurrent_base_changes_cannot_reset_a_step() {
    use super::solver::*;
    use gateway_domain::context_content_digest;
    let Some(repo) = repository() else { return };
    let other = reconnect(&repo);
    let id = "base-race";
    let session = repo
        .create(&CommandId::new(id).unwrap(), checkpoint(&repo, id))
        .unwrap();
    let step = PlanStepId::new("step").unwrap();
    let reserve = |store: &PostgresSessionStore, session: &FencedSession, base: &[u8]| {
        store.reserve_solver(
            &Work {
                session,
                step: &step,
                base: &context_content_digest(base),
            },
            solver_reservation(),
        )
    };
    let barrier = std::sync::Barrier::new(2);
    let first = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            barrier.wait();
            reserve(&repo, &session, b"a")
        });
        barrier.wait();
        let b = reserve(&other, &session, b"b");
        let a = a.join().unwrap();
        match (a, b) {
            (Ok(_), Err(SessionError::StaleRevision)) => true,
            (Err(SessionError::StaleRevision), Ok(_)) => false,
            other => panic!("expected exactly one reservation, got {other:?}"),
        }
    });
    repo.append(&owner(), append(&session)).unwrap();
    let current = other
        .load(&owner(), &session.checkpoint.snapshot.session)
        .unwrap();
    let changed = if first { b"b" } else { b"a" };
    assert_eq!(
        reserve(&other, &current, changed).unwrap_err(),
        SessionError::StaleRevision
    );
    let next = "separate-task";
    let independent = repo
        .create(&CommandId::new(next).unwrap(), checkpoint(&repo, next))
        .unwrap();
    assert_eq!(reserve(&repo, &independent, changed).unwrap().ordinal(), 1);
}

#[test]
fn solver_late_reports_are_quarantined_after_restart() {
    use super::solver::*;
    use gateway_domain::context_content_digest;
    for outcome in [Outcome::Proposal, Outcome::OutOfMemoryBeforeEffect] {
        let Some(repo) = repository() else { return };
        let id = "late-solver";
        let session = repo
            .create(&CommandId::new(id).unwrap(), checkpoint(&repo, id))
            .unwrap();
        let base = context_content_digest(b"base");
        let step = PlanStepId::new("step").unwrap();
        let work = Work {
            session: &session,
            step: &step,
            base: &base,
        };
        let reserve = |candidate| Reservation {
            trace: None,
            candidate,
            cost: 1,
            latency_ms: 10,
            request: context_content_digest(b"late"),
            budget: Budget {
                attempts: 2,
                cost: 2,
                unit: "microcredits".into(),
                latency_ms: 250,
            },
        };
        let ticket = repo.reserve_solver(&work, reserve("first")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let digest = context_content_digest(b"late report");
        assert_eq!(
            repo.record_solver(ticket, outcome, digest.clone()),
            Err(SessionError::LimitExceeded)
        );
        let restart = reconnect(&repo);
        let history = restart.solver_history(&work).unwrap().unwrap();
        assert_eq!(history.attempts.len(), 1);
        assert_eq!(history.attempts[0].outcome, Outcome::Unknown);
        assert_eq!(history.attempts[0].observation, Some(digest));
        assert_eq!(
            restart.reserve_solver(&work, reserve("next")).unwrap_err(),
            SessionError::OutcomeUnknown
        );
    }
}

#[test]
fn solver_reservations_survive_restart_and_hold_unknown_effects() {
    check_solver_restart(solver::Outcome::RejectedBeforeEffect);
}

#[test]
fn solver_oom_holds_budget_and_excludes_failed_candidate_on_restart() {
    check_solver_restart(solver::Outcome::OutOfMemoryBeforeEffect);
}

fn check_solver_restart(failure: solver::Outcome) {
    use super::solver::*;
    use gateway_domain::context_content_digest;
    let Some(repo) = repository() else { return };
    let id = "solver-ledger";
    let session = repo
        .create(&CommandId::new(id).unwrap(), checkpoint(&repo, id))
        .unwrap();
    let base = context_content_digest(b"base");
    let step = PlanStepId::new("step").unwrap();
    let work = Work {
        session: &session,
        step: &step,
        base: &base,
    };
    let reserve = |candidate, cost| Reservation {
        trace: None,
        candidate,
        cost,
        latency_ms: 100,
        request: context_content_digest(b"request"),
        budget: Budget {
            attempts: 2,
            cost: 8,
            unit: "microcredits".into(),
            latency_ms: 30000,
        },
    };
    let a = repo.reserve_solver(&work, reserve("local-a", 4)).unwrap();
    let restart = PostgresSessionStore::new(repo.store.clone()).unwrap();
    assert_eq!(
        restart
            .reserve_solver(&work, reserve("local-b", 3))
            .unwrap_err(),
        SessionError::OutcomeUnknown
    );
    repo.record_solver(a, failure, context_content_digest(b"failed"))
        .unwrap();
    assert_eq!(
        restart
            .reserve_solver(&work, reserve("local-a", 4))
            .unwrap_err(),
        SessionError::Duplicate
    );
    assert_eq!(
        restart
            .reserve_solver(&work, reserve("local-b", 5))
            .unwrap_err(),
        SessionError::LimitExceeded
    );
    let b = restart
        .reserve_solver(&work, reserve("local-b", 4))
        .unwrap();
    restart
        .record_solver(b, Outcome::Unknown, context_content_digest(b"interrupted"))
        .unwrap();
    assert_eq!(
        repo.reserve_solver(&work, reserve("local-c", 0))
            .unwrap_err(),
        SessionError::OutcomeUnknown
    );
    let history = repo.solver_history(&work).unwrap().unwrap();
    assert_eq!(history.attempts.len(), 2);
    assert_eq!(history.attempts[0].outcome, failure);
    assert_eq!(history.attempts[1].ordinal, 2);
    let changed = context_content_digest(b"next");
    // A changed checkout alone cannot erase an unresolved attempt.
    let moved = Work {
        base: &changed,
        ..work
    };
    assert_eq!(
        restart
            .reserve_solver(&moved, reserve("local-c", 0))
            .unwrap_err(),
        SessionError::StaleRevision
    );
    assert_eq!(
        restart
            .solver_history(&work)
            .unwrap()
            .unwrap()
            .attempts
            .len(),
        2
    );
    assert!(restart.solver_history(&moved).unwrap().is_none());
    repo.append(&owner(), append(&session)).unwrap();
    assert_eq!(
        repo.reserve_solver(
            &Work {
                base: &changed,
                ..work
            },
            reserve("local-a", 4)
        )
        .unwrap_err(),
        SessionError::StaleRevision
    );
}
#[cfg(target_os = "linux")]
#[path = "solver_evidence_tests.rs"]
mod solver_evidence_tests;
#[path = "solver_host_tests.rs"]
mod solver_host;
