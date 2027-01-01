//! Shared application component tests. Durable/executable acceptance is separate.
use gateway_application::{codex::CompileCommand, sessions::*};
use gateway_context::ContextDisclosurePolicy;
use gateway_domain::*;
use gateway_policy::*;
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};
#[allow(dead_code)]
#[path = "support/composition.rs"]
mod composition;
#[allow(dead_code)]
#[path = "support/context_fixture.rs"]
mod fixture;
#[path = "support/session_interaction_cases.rs"]
mod interaction;
#[path = "support/semantic_artifact.rs"]
mod semantic_artifact;
mod support;

fn owner() -> OwnerBinding {
    OwnerBinding {
        principal: PrincipalId::new("operator").unwrap(),
        workspace: WorkspaceId::new("w").unwrap(),
        project: ProjectId::new("p").unwrap(),
        binding: BindingId::new("b").unwrap(),
        client_owner: ClientOwnerId::new("stable").unwrap(),
    }
}
fn reference(name: &str) -> RecordRef {
    content_reference(name, name.as_bytes()).unwrap()
}
fn goal(sources: bool) -> SupportedArtifactGoal {
    let f = fixture::Fixture::new();
    let condition = DesiredCondition::new(
        ConditionId::new("context-verified").unwrap(),
        SubjectPath::new(["cg", "context", "projection", "verified"]).unwrap(),
        ComparisonOperator::Equals,
        Some(TypedValue::Boolean(true)),
    )
    .unwrap();
    let desired = DesiredState::new(
        DesiredStateId::new("artifact").unwrap(),
        vec![condition],
        ConditionExpression::condition(ConditionId::new("context-verified").unwrap()),
        vec![],
        vec![],
    )
    .unwrap();
    SupportedArtifactGoal::validate(
        Intent::new(IntentId::new("artifact-task").unwrap(), desired),
        ArtifactGoalBasis {
            scope: f.resolved.report.basis.scope.clone(),
            plan: reference("plan"),
            step: f.projection.mapping.step,
            projection: reference("projection"),
            sources: if sources {
                vec![reference("source")]
            } else {
                vec![]
            },
        },
    )
    .unwrap()
}
#[derive(Default)]
struct Rows {
    session: Option<FencedSession>,
    commands: BTreeMap<CommandKey, CommandOutcome>,
    records: Vec<(OwnerBinding, RecordWrite)>,
}
#[derive(Default)]
struct Repository {
    rows: std::sync::Arc<Mutex<Rows>>,
    appends: AtomicUsize,
    fail_at: AtomicUsize,
    corrupt: AtomicUsize,
    lookup_failure: AtomicUsize,
    fail_load: std::sync::Arc<AtomicBool>,
    omit_goal_marker_from_ack: AtomicBool,
    dispatch_append_hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    artifact_read_hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl SessionJournalPort for Repository {
    fn load(&self, owner: &OwnerBinding, id: &SessionId) -> Result<FencedSession, SessionError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(SessionError::StorageUnavailable);
        }
        self.rows
            .lock()
            .unwrap()
            .session
            .clone()
            .filter(|s| s.checkpoint.owner == *owner && s.checkpoint.snapshot.session == *id)
            .ok_or(SessionError::ScopeDenied)
    }
    fn command_outcome(&self, key: &CommandKey) -> Result<CommandOutcome, SessionError> {
        if self.lookup_failure.load(Ordering::SeqCst) != 0 {
            return Err(SessionError::StorageUnavailable);
        }
        self.rows
            .lock()
            .unwrap()
            .commands
            .get(key)
            .cloned()
            .ok_or(SessionError::Unavailable)
    }
    fn create(
        &self,
        cmd: &CommandId,
        cp: SessionCheckpoint,
    ) -> Result<FencedSession, SessionError> {
        cp.validate()?;
        let mut rows = self.rows.lock().unwrap();
        let key = CommandKey {
            owner: cp.owner.clone(),
            command: cmd.clone(),
        };
        if rows.commands.contains_key(&key) {
            return Err(SessionError::Duplicate);
        }
        rows.commands
            .insert(key, cp.snapshot.command_outcome.clone().unwrap());
        let fenced = FencedSession {
            checkpoint: cp,
            fence: FenceToken::new(1)?,
        };
        rows.session = Some(fenced.clone());
        Ok(fenced)
    }
    fn append(
        &self,
        owner: &OwnerBinding,
        transition: JournalAppend,
    ) -> Result<FencedSession, SessionError> {
        let mut rows = self.rows.lock().unwrap();
        let old = rows.session.as_ref().unwrap();
        if old.checkpoint.owner != *owner {
            return Err(SessionError::ScopeDenied);
        }
        transition.validate_against(old)?;
        let n = self.appends.fetch_add(1, Ordering::SeqCst) + 1;
        if n == self.fail_at.load(Ordering::SeqCst) {
            return Err(SessionError::StorageUnavailable);
        }
        let mut fenced = FencedSession {
            checkpoint: transition.next,
            fence: FenceToken::new(old.fence.value() + 1)?,
        };
        if let Some(command) = transition.command {
            rows.commands.insert(
                CommandKey {
                    owner: owner.clone(),
                    command,
                },
                fenced.checkpoint.snapshot.command_outcome.clone().unwrap(),
            );
        }
        rows.records
            .extend(transition.records.into_iter().map(|r| (owner.clone(), r)));
        rows.session = Some(fenced.clone());
        if fenced.checkpoint.snapshot.state == SessionState::Dispatching
            && let Some(hook) = self.dispatch_append_hook.lock().unwrap().take()
        {
            hook();
        }
        if self.omit_goal_marker_from_ack.load(Ordering::SeqCst) {
            fenced.checkpoint.pre_execution_goal = None;
        }
        Ok(fenced)
    }
}
impl ArtifactStoragePort for Repository {
    fn load_artifact(
        &self,
        owner: &OwnerBinding,
        reference: &RecordRef,
    ) -> Result<Vec<u8>, SessionError> {
        let mut bytes = self
            .rows
            .lock()
            .unwrap()
            .records
            .iter()
            .find(|(o, r)| o == owner && &r.reference == reference)
            .map(|(_, r)| r.bytes.clone())
            .ok_or(SessionError::Unavailable)?;
        if self.corrupt.load(Ordering::SeqCst) == 1 {
            bytes.push(b' ');
        }
        if let Some(hook) = self.artifact_read_hook.lock().unwrap().take() {
            hook();
        }
        Ok(bytes)
    }
}
impl SessionRepositoryPort for Repository {
    fn record_kind(
        &self,
        owner: &OwnerBinding,
        reference: &RecordRef,
    ) -> Result<RecordKind, SessionError> {
        if self.corrupt.load(Ordering::SeqCst) == 2 {
            return Ok(RecordKind::Evidence);
        }
        self.rows
            .lock()
            .unwrap()
            .records
            .iter()
            .find(|(o, r)| o == owner && &r.reference == reference)
            .map(|(_, r)| r.kind)
            .ok_or(SessionError::Unavailable)
    }
}
struct Host {
    now: std::sync::Arc<AtomicU64>,
    prepares: AtomicUsize,
    change_at: AtomicUsize,
    change: AtomicUsize,
    sources: bool,
    grant: Mutex<Option<VerifiedConsent>>,
    revoked: AtomicUsize,
    consent: AtomicUsize,
    connector: Option<ConnectorRegistration>,
    semantic: Option<interaction::SemanticHost>,
    mapped: Option<(
        SupportedArtifactGoal,
        gateway_application::resolution_snapshot::ResolutionSnapshotInput,
    )>,
}
impl Host {
    fn new(sources: bool) -> Self {
        Self {
            now: std::sync::Arc::new(AtomicU64::new(100)),
            prepares: AtomicUsize::new(0),
            change_at: AtomicUsize::new(0),
            change: AtomicUsize::new(0),
            sources,
            grant: Mutex::new(None),
            revoked: AtomicUsize::new(0),
            consent: AtomicUsize::new(0),
            connector: None,
            semantic: None,
            mapped: None,
        }
    }
}
impl InteractionAuthorityPort for Host {
    fn load_consent(
        &self,
        _: &OwnerBinding,
        r: &ConsentRecordRef,
    ) -> Result<ConsentStatus, SessionError> {
        let grant = self.grant.lock().unwrap();
        if self.revoked.load(Ordering::SeqCst) == 1 {
            return Ok(ConsentStatus::Denied);
        }
        if self.revoked.load(Ordering::SeqCst) == 2 {
            return Ok(ConsentStatus::Withdrawn);
        }
        match grant.as_ref() {
            Some(g) if g.record() == r => Ok(ConsentStatus::Granted(Box::new(g.clone()))),
            _ => Err(SessionError::Unavailable),
        }
    }
    fn live_status(&self, g: &VerifiedConsent) -> Result<ConsentStatus, SessionError> {
        self.load_consent(&g.binding().owner, g.record())
    }
}
impl StructuredSessionHost for Host {
    fn semantic_runtime(&self) -> Option<&dyn SemanticClarificationPort> {
        self.semantic
            .as_ref()
            .map(|host| host as &dyn SemanticClarificationPort)
    }
    fn now_ms(&self) -> Result<u64, SessionError> {
        Ok(self.now.load(Ordering::SeqCst))
    }
    fn disclose(&self, authenticated: &OwnerBinding, _: &SessionId) -> Result<(), SessionError> {
        if authenticated != &owner() {
            Err(SessionError::ScopeDenied)
        } else {
            Ok(())
        }
    }
    fn issuer(&self, authenticated: &OwnerBinding, _: &PrincipalId) -> Result<(), SessionError> {
        self.disclose(authenticated, &SessionId::new("authority").unwrap())
    }
    fn register(
        &self,
        authenticated: &OwnerBinding,
        intent: Intent,
        execution: RequestedExecution,
    ) -> Result<(SupportedArtifactGoal, SessionBudget), SessionError> {
        self.disclose(authenticated, &SessionId::new("start").unwrap())?;
        let goal = self
            .mapped
            .as_ref()
            .map(|m| m.0.clone())
            .unwrap_or_else(|| goal(self.sources));
        if intent != *goal.intent() || execution != selection() {
            return Err(SessionError::UnsupportedCapability);
        }
        Ok((
            goal,
            SessionBudget {
                actions: 0,
                retries: 0,
                max_actions: 2,
                max_retries: 2,
                deadline_ms: 1_000_000,
            },
        ))
    }
    fn register_goal(
        &self,
        authenticated: &OwnerBinding,
        intent: Intent,
        execution: RequestedExecution,
    ) -> Result<(SupportedSessionGoal, SessionBudget), SessionError> {
        let Some(connector) = &self.connector else {
            return self
                .register(authenticated, intent, execution)
                .map(|(goal, budget)| (goal.into(), budget));
        };
        self.disclose(authenticated, &SessionId::new("connector-registration")?)?;
        if &intent != connector.goal.intent() || execution != selection() {
            return Err(SessionError::UnsupportedCapability);
        }
        Ok((
            SupportedSessionGoal::Connector(connector.goal.clone()),
            SessionBudget {
                actions: 0,
                retries: 0,
                max_actions: 2,
                max_retries: 1,
                deadline_ms: self.now.load(Ordering::SeqCst) + 120_000,
            },
        ))
    }
    fn goal_observation_runtime(&self) -> Option<&dyn ReadonlyGoalObservationRuntimePort> {
        self.connector
            .as_ref()
            .map(|_| self as &dyn ReadonlyGoalObservationRuntimePort)
    }
    fn prepare(&self, _: &SessionCheckpoint) -> Result<PreparedTask, SessionError> {
        let n = self.prepares.fetch_add(1, Ordering::SeqCst) + 1;
        let changed =
            n >= self.change_at.load(Ordering::SeqCst) && self.change_at.load(Ordering::SeqCst) > 0;
        let mut f = self
            .mapped
            .as_ref()
            .map(|m| fixture::Fixture::from_input(m.1.clone()))
            .unwrap_or_else(fixture::Fixture::new);
        let change = if changed {
            self.change.load(Ordering::SeqCst)
        } else {
            0
        };
        if change == 7 {
            let mut input = fixture::input();
            input.scope = ContextScopeId::new("foreign-project").unwrap();
            input.plan_scope = input.scope.clone();
            input.situation_scope = input.scope.clone();
            f = fixture::Fixture::from_input(input);
        }
        if change == 1 {
            f.projection.mapping.step = PlanStepId::new("wrong").unwrap();
        }
        if change == 2 {
            f.policy
                .steps
                .values_mut()
                .for_each(|facts| facts.authorizations.clear());
        }
        if change == 3 {
            self.now.store(1_000_001, Ordering::SeqCst);
        }
        if change == 8 {
            self.revoked.store(2, Ordering::SeqCst);
        }
        let required = self.consent.load(Ordering::SeqCst) == 1 || change == 4;
        let action_policy = StepPolicyReport {
            schema_version: 1,
            step: f.projection.mapping.step.clone(),
            decision: if change == 6 {
                PolicyDecision::Deny
            } else if required {
                PolicyDecision::RequireConsent
            } else {
                PolicyDecision::Allow
            },
            policies: Default::default(),
            capability_classes: Default::default(),
            findings: Default::default(),
        };
        let input = CompileCommand {
            resolved: f.resolved,
            authority: f.authority,
            policy_context: f.policy,
            catalog: f.catalog,
            projection: f.projection,
            candidates: vec![],
            selected: Default::default(),
            disclosure: ContextDisclosurePolicy {
                maximum_sensitivity: SensitivityClass::Public,
                include_caller_input: true,
                include_external_content: false,
            },
        };
        Ok(PreparedTask {
            input,
            authority: reference(if change == 5 { "changed" } else { "authority" }),
            action_policy,
        })
    }
}
fn selection() -> RequestedExecution {
    RequestedExecution {
        mode: OperatingMode::Hardening,
        profile: ExecutionProfile::FullPath,
    }
}
fn coordinator(sources: bool) -> SessionCoordinator<Repository, Host> {
    SessionCoordinator::new(Repository::default(), Host::new(sources))
}
fn start(c: &SessionCoordinator<Repository, Host>) -> SessionSnapshot {
    c.execute(
        &owner(),
        SessionCommand::Start {
            command: CommandId::new("start").unwrap(),
            intent: match &c.host.connector {
                Some(connector) => connector.goal.intent().clone(),
                None => goal(c.host.sources).intent().clone(),
            },
            execution: selection(),
        },
    )
    .unwrap()
}
fn mutation(snapshot: &SessionSnapshot, cmd: &str) -> Mutation {
    Mutation {
        session: snapshot.session.clone(),
        command: CommandId::new(cmd).unwrap(),
        expected_revision: snapshot.revision,
    }
}
fn continue_task(
    c: &SessionCoordinator<Repository, Host>,
    s: &SessionSnapshot,
) -> Result<SessionSnapshot, SessionError> {
    c.execute(
        &owner(),
        SessionCommand::Continue {
            at: mutation(s, "continue"),
        },
    )
}
fn approve(c: &SessionCoordinator<Repository, Host>, s: &SessionSnapshot) -> SessionSnapshot {
    let cp = c.details(&owner(), &s.session).unwrap();
    let Some(PendingInteraction::Consent(binding)) = cp.pending else {
        panic!("consent pause required")
    };
    let grant = crate::consent::verified(*binding);
    let reference = grant.record().clone();
    *c.host.grant.lock().unwrap() = Some(grant);
    c.execute(
        &owner(),
        SessionCommand::Approve {
            at: mutation(s, "approve"),
            pending: s.pending.as_ref().unwrap().id.clone(),
            consent: reference,
        },
    )
    .unwrap()
}

#[test]
fn real_coordinator_verifies_goal_and_rejects_corrupt_stored_artifacts() {
    for fault in 0..3 {
        let c = coordinator(false);
        let s = start(&c);
        c.repository.corrupt.store(fault, Ordering::SeqCst);
        let result = continue_task(&c, &s);
        if fault == 0 {
            assert_eq!(result.unwrap().state, SessionState::Completed);
        } else {
            assert_eq!(result, Err(SessionError::InvalidInput));
            assert_ne!(
                c.details(&owner(), &s.session).unwrap().snapshot.state,
                SessionState::Completed
            );
        }
    }
}
#[test]
fn failure_before_and_after_artifact_commit_is_reconciled_without_budget_reset() {
    for point in 2..=3 {
        let c = coordinator(false);
        let s = start(&c);
        c.repository.fail_at.store(point, Ordering::SeqCst);
        assert_eq!(continue_task(&c, &s), Err(SessionError::StorageUnavailable));
        let old = c.details(&owner(), &s.session).unwrap();
        assert_eq!(old.budget.actions, 1);
        assert_eq!(
            c.recover(&owner(), &s.session),
            Err(SessionError::InvalidState)
        );
        c.host.now.store(31_000, Ordering::SeqCst);
        let recovered = c.recover(&owner(), &s.session).unwrap();
        assert_eq!(
            recovered.state,
            if point == 2 {
                SessionState::Failed
            } else {
                SessionState::Completed
            }
        );
        let budget = c.details(&owner(), &s.session).unwrap().budget;
        assert_eq!(budget.actions, old.budget.actions);
        assert_eq!(budget.retries, old.budget.retries + u32::from(point == 3));
        assert_eq!(budget.deadline_ms, old.budget.deadline_ms);
        assert_eq!(c.recover(&owner(), &s.session).unwrap(), recovered);
    }
}

#[test]
fn interrupted_artifact_verification_stops_at_the_cumulative_retry_limit() {
    let c = coordinator(false);
    let initial = start(&c);
    c.repository.fail_at.store(3, Ordering::SeqCst);
    assert_eq!(
        continue_task(&c, &initial),
        Err(SessionError::StorageUnavailable)
    );

    for attempt in 1..=2 {
        c.host.now.store(attempt * 31_000, Ordering::SeqCst);
        let stop_before_evidence = c.repository.appends.load(Ordering::SeqCst) + 2;
        c.repository
            .fail_at
            .store(stop_before_evidence, Ordering::SeqCst);
        assert_eq!(
            c.recover(&owner(), &initial.session),
            Err(SessionError::StorageUnavailable)
        );
        let checkpoint = c.details(&owner(), &initial.session).unwrap();
        assert_eq!(checkpoint.budget.retries, attempt as u32);
        assert_eq!(checkpoint.budget.actions, 1);
        assert!(checkpoint.artifact.is_some());
    }

    c.host.now.store(93_000, Ordering::SeqCst);
    let failed = c.recover(&owner(), &initial.session).unwrap();
    assert_eq!(failed.state, SessionState::Failed);
    assert!(failed.final_evidence.is_none());
    assert_eq!(
        c.details(&owner(), &initial.session)
            .unwrap()
            .budget
            .retries,
        2
    );
}

#[test]
fn start_with_expired_preparation_commits_neither_session_nor_command() {
    let c = coordinator(false);
    c.host.change_at.store(1, Ordering::SeqCst);
    c.host.change.store(3, Ordering::SeqCst);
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
}

#[test]
fn continue_at_the_session_deadline_closes_without_claiming_an_action() {
    let c = coordinator(false);
    let initial = start(&c);
    let budget = c.details(&owner(), &initial.session).unwrap().budget;
    c.host.now.store(budget.deadline_ms, Ordering::SeqCst);
    let failed = continue_task(&c, &initial).unwrap();
    assert_eq!(failed.state, SessionState::Failed);
    assert_eq!(
        c.details(&owner(), &initial.session).unwrap().budget,
        budget
    );
    assert!(failed.command_outcome.is_some());
}

#[test]
fn scope_drift_before_commit_or_independent_verification_never_satisfies_the_registered_goal() {
    for point in [3, 4] {
        let c = coordinator(false);
        let initial = start(&c);
        c.host.change_at.store(point, Ordering::SeqCst);
        c.host.change.store(7, Ordering::SeqCst);
        let failed = continue_task(&c, &initial).unwrap();
        assert_eq!(failed.state, SessionState::Failed);
        let checkpoint = c.details(&owner(), &initial.session).unwrap();
        assert_eq!(checkpoint.budget.actions, 1);
        assert_eq!(checkpoint.artifact.is_some(), point == 4);
        assert!(checkpoint.snapshot.final_evidence.is_none());
        for (_, record) in &c.repository.rows.lock().unwrap().records {
            if record.kind == RecordKind::Artifact {
                let artifact: serde_json::Value = serde_json::from_slice(&record.bytes).unwrap();
                assert_eq!(
                    artifact["scope"],
                    checkpoint.goal.artifact_basis().unwrap().scope.as_str()
                );
            }
        }
        assert_eq!(c.recover(&owner(), &initial.session).unwrap(), failed);
    }
}

#[test]
fn recovery_of_a_journaled_cancellation_fences_the_claim_without_redispatch() {
    let c = coordinator(false);
    let initial = start(&c);
    c.repository.fail_at.store(2, Ordering::SeqCst);
    assert_eq!(
        continue_task(&c, &initial),
        Err(SessionError::StorageUnavailable)
    );
    let current = c.repository.load(&owner(), &initial.session).unwrap();
    let mut next = current.checkpoint.clone();
    next.snapshot.state = SessionState::Cancelling;
    next.snapshot.revision = next.snapshot.revision.next().unwrap();
    next.lease_until_ms = None;
    let cancelling = c
        .repository
        .append(
            &owner(),
            JournalAppend {
                session: initial.session.clone(),
                expected_revision: current.checkpoint.snapshot.revision,
                fence: current.fence,
                command: None,
                next,
                records: vec![],
            },
        )
        .unwrap();
    let prepares = c.host.prepares.load(Ordering::SeqCst);
    let cancelled = c.recover(&owner(), &initial.session).unwrap();
    assert_eq!(cancelled.state, SessionState::Cancelled);
    assert_eq!(cancelled.dispatch_knowledge, DispatchKnowledge::Stopped);
    let stopped = c.repository.load(&owner(), &initial.session).unwrap();
    assert!(stopped.fence.value() > cancelling.fence.value());
    assert_eq!(stopped.checkpoint.budget, current.checkpoint.budget);
    assert_eq!(c.host.prepares.load(Ordering::SeqCst), prepares);
    assert!(stopped.checkpoint.artifact.is_none());
    assert!(stopped.checkpoint.snapshot.final_evidence.is_none());
    assert_eq!(c.recover(&owner(), &initial.session).unwrap(), cancelled);
}
#[test]
fn current_inputs_policy_authority_and_deadline_are_checked_after_reservation() {
    for (point, change, state) in [
        (3, 2, SessionState::Failed),
        (3, 4, SessionState::PendingConsent),
        (4, 4, SessionState::PendingConsent),
        (4, 5, SessionState::Failed),
        (3, 3, SessionState::Failed),
        (4, 3, SessionState::Failed),
    ] {
        let c = coordinator(false);
        let s = start(&c);
        c.host.change_at.store(point, Ordering::SeqCst);
        c.host.change.store(change, Ordering::SeqCst);
        let result = continue_task(&c, &s).unwrap();
        assert_eq!(result.state, state);
        assert_eq!(c.details(&owner(), &s.session).unwrap().budget.actions, 1);
    }
}
#[test]
fn expired_questions_are_renewed_only_by_explicit_recovery() {
    for source in [false, true] {
        let c = coordinator(source);
        c.host.consent.store(1, Ordering::SeqCst);
        let initial = start(&c);
        let pending = if source {
            initial
        } else {
            continue_task(&c, &initial).unwrap()
        };
        c.host.now.store(300_101, Ordering::SeqCst);
        assert_eq!(
            c.inspect(&owner(), InspectTarget::Session(pending.session.clone()))
                .unwrap(),
            pending
        );
        let renewed = c.recover(&owner(), &pending.session).unwrap();
        assert_eq!(renewed.state, pending.state);
        assert_ne!(
            renewed.pending.as_ref().unwrap().id,
            pending.pending.as_ref().unwrap().id
        );
        assert!(renewed.revision > pending.revision);
        let mut current = renewed;
        for expected in [2, 2] {
            c.host.now.store(
                current.pending.as_ref().unwrap().expires_at_ms,
                Ordering::SeqCst,
            );
            current = c.recover(&owner(), &pending.session).unwrap();
            let budget = c.details(&owner(), &pending.session).unwrap().budget;
            assert_eq!(budget.retries, expected);
            assert_eq!(budget.actions, 0);
        }
        assert_eq!(current.state, SessionState::Failed);
        assert!(c.host.now.load(Ordering::SeqCst) < 1_000_000);
    }
}
#[test]
fn accepted_consent_is_checked_live_and_again_after_current_authority_changes() {
    for revoked in 0..=2 {
        let c = coordinator(false);
        c.host.consent.store(1, Ordering::SeqCst);
        let initial = start(&c);
        let pending = continue_task(&c, &initial).unwrap();
        let runnable = approve(&c, &pending);
        c.host.revoked.store(revoked, Ordering::SeqCst);
        let result = c
            .execute(
                &owner(),
                SessionCommand::Continue {
                    at: mutation(&runnable, "run"),
                },
            )
            .unwrap();
        assert_eq!(
            result.state,
            if revoked == 0 {
                SessionState::Completed
            } else {
                SessionState::PendingConsent
            }
        );
    }
    let c = coordinator(false);
    c.host.consent.store(1, Ordering::SeqCst);
    let s = start(&c);
    let p = continue_task(&c, &s).unwrap();
    let ready = approve(&c, &p);
    c.host.change_at.store(1, Ordering::SeqCst);
    c.host.change.store(5, Ordering::SeqCst);
    assert_eq!(
        c.execute(
            &owner(),
            SessionCommand::Continue {
                at: mutation(&ready, "changed")
            }
        )
        .unwrap()
        .state,
        SessionState::PendingConsent
    );
}

#[test]
fn solver_selection_is_strict_and_only_for_continue() {
    use serde_json::json;
    let mut request = json!({"schema_version":"2.0","scope":{"workspace_id":"w","project_id":"p","binding_id":"b"},"operation":"session.continue","correlation":{"request_id":"r"},"execution":{"operating_mode":"DEVELOPMENT","execution_profile":"FULL_PATH"},"input":{"session_id":"host","command_id":"next","expected_revision":1}});
    let decode = |r: &serde_json::Value| boundary::decode("session.continue", r);
    assert!(matches!(
        decode(&request),
        Ok(boundary::Decoded::Command(SessionCommand::Continue { .. }))
    ));
    for preview in [true, false] {
        let auto = json!({"schema":"solver-selection/v1","mode":"auto","preview":preview});
        let manual = json!({"schema":"solver-selection/v1","mode":"manual","candidate_id":"local-a","preview":preview});
        for selection in [auto.clone(), manual.clone()] {
            request["input"]["solver_selection"] = selection.clone();
            let Ok(boundary::Decoded::Solver(_, parsed)) = decode(&request) else {
                panic!("selection rejected")
            };
            assert_eq!(json!(parsed), selection);
            let mut cancel = request.clone();
            cancel["operation"] = json!("session.cancel");
            assert!(boundary::decode("session.cancel", &cancel).is_err());
        }
        for (mut value, key, field) in [
            (auto.clone(), "candidate_id", json!("a")),
            (auto.clone(), "mode", json!("manual")),
            (auto.clone(), "schema", json!("solver-selection/v2")),
            (auto, "preview", json!("false")),
            (manual.clone(), "candidate_id", json!("")),
            (manual, "allow_external", json!(true)),
        ] {
            value[key] = field;
            request["input"]["solver_selection"] = value;
            assert!(decode(&request).is_err());
        }
    }
}

#[test]
fn v2_boundary_refuses_wrong_versions_claims_and_invalid_projections() {
    use serde_json::json;
    let request = json!({"schema_version":"2.0","scope":{"workspace_id":"w","project_id":"p","binding_id":"b"},"operation":"session.start","correlation":{"request_id":"r"},"execution":{"operating_mode":"HARDENING","execution_profile":"FULL_PATH"},"input":{"command_id":"start","intent":{"kind":"document","contract":"cg.intent","contract_version":"1.0","document":goal(false).intent()}}});
    assert!(matches!(
        boundary::decode("session.start", &request),
        Ok(boundary::Decoded::Command(SessionCommand::Start { intent, .. }))
            if &intent == goal(false).intent()
    ));
    let task: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/semantic-task-v1/minimal.json"
    ))
    .unwrap();
    for input in [
        json!({"command_id":"start", "text":"Inspect it"}),
        json!({"command_id":"start", "intent":"Inspect artifact report"}),
        json!({"command_id":"start", "intent":request["input"]["intent"], "text":"override"}),
        json!({"command_id":"start", "intent":{"kind":"document","contract":"cg.intent",
            "contract_version":"1.0","document":task}}),
    ] {
        let mut invalid = request.clone();
        invalid["input"] = input;
        assert!(matches!(
            boundary::decode("session.start", &invalid),
            Err("CG_INVALID_INPUT")
        ));
    }
    let mut invalid = request.clone();
    invalid["schema_version"] = json!("3.0");
    assert!(matches!(
        boundary::decode("session.start", &invalid),
        Err("CG_UNSUPPORTED_VERSION")
    ));
    assert!(matches!(
        boundary::decode("session.approve", &request),
        Err("CG_INVALID_INPUT")
    ));
    let mut invalid = request.clone();
    invalid["input"]["intent"]["document"]["unexpected"] = json!(true);
    assert!(matches!(
        boundary::decode("session.start", &invalid),
        Err("CG_INVALID_INPUT")
    ));
    let mut invalid = request.clone();
    invalid["input"]["intent"]["document"]["original_input"] = json!("password=boundary-sentinel");
    assert!(matches!(
        boundary::decode("session.start", &invalid),
        Err("CG_SENSITIVITY_DENIED")
    ));
    assert!(boundary::artifact("missing").is_none());
    assert!(boundary::artifact("catalog.schema.json").is_some());
    let c = coordinator(false);
    let s = start(&c);
    let cp = c.details(&owner(), &s.session).unwrap();
    let mut invalid = request.clone();
    invalid["scope"] = json!({});
    assert_eq!(
        boundary::response(&invalid, s, &cp)["diagnostics"][0]["code"],
        "CG_INTERNAL_ERROR"
    );
    assert_eq!(boundary::execution(&json!({})), Err("CG_INVALID_INPUT"));
    assert_eq!(
        boundary::execution(
            &json!({"execution":{"operating_mode":"DEVELOPMENT","execution_profile":"UNKNOWN"}})
        ),
        Err("CG_INVALID_INPUT")
    );
}

#[test]
fn initial_goal_assessment_is_real_retained_and_cannot_claim_observed_success() {
    let c = coordinator(false);
    let s = start(&c);
    let cp = c.details(&owner(), &s.session).unwrap();
    let assessment = cp.initial_assessment.as_ref().unwrap();
    assert_eq!(assessment.outcome, "UNKNOWN");
    assert_eq!(
        assessment.goal,
        content_reference(
            "supported-goal",
            &serde_json::to_vec(cp.goal.intent()).unwrap()
        )
        .unwrap()
    );
    for fault in 0..2 {
        let mut altered = cp.clone();
        let report = altered.initial_assessment.as_mut().unwrap();
        if fault == 0 {
            report.outcome = "SATISFIED".into();
        } else {
            report.goal = reference("foreign-goal");
        }
        assert_eq!(altered.validate(), Err(SessionError::InvalidState));
    }
    let done = continue_task(&c, &s).unwrap();
    assert_eq!(
        c.details(&owner(), &done.session)
            .unwrap()
            .initial_assessment,
        cp.initial_assessment
    );
}

#[path = "support/goal_observation_cases.rs"]
mod goal_observation_cases;

#[path = "support/goal_observation_harness.rs"]
mod goal_observation_harness;
#[path = "support/retained_resource_adversarial.rs"]
mod retained_resource_adversarial;
#[test]
fn shared_resource_harness_uses_actual_private_coordinator_mint() {
    goal_observation_harness::with_preparation_resources(
        ContextScopeId::new("project-a").unwrap(),
        ReferenceId::new("credits").unwrap(),
        SessionResourceAmounts {
            connector_calls: 2,
            ..Default::default()
        },
        |checkpoint, resources| {
            let original = *resources.remaining();
            assert_eq!(resources.phase(), SessionResourcePhase::Preparation);
            assert_eq!(resources.cost_unit().as_str(), "credits");
            assert_eq!(resources.claim_revision(), checkpoint.snapshot.revision);
            assert_eq!(resources.binding().owner, checkpoint.owner);
            assert!(resources.deadline() > std::time::Instant::now());
            assert_eq!(
                resources
                    .allocate(SessionResourceAmounts::default())
                    .unwrap_err(),
                SessionError::InvalidInput
            );
            assert_eq!(*resources.remaining(), original);
            let child = resources.allocate(SessionResourceAmounts {
                connector_calls: 1,
                ..Default::default()
            })?;
            assert_eq!(child.binding().owner, checkpoint.owner);
            assert_eq!(child.claim_revision(), checkpoint.snapshot.revision);
            assert_eq!(child.reservation_id(), resources.reservation_id());
            assert_eq!(child.binding(), resources.binding());
            assert_eq!(child.phase(), resources.phase());
            assert_eq!(child.cost_unit(), resources.cost_unit());
            assert_eq!(child.fence(), resources.fence());
            assert_eq!(child.deadline(), resources.deadline());
            assert_eq!(child.amounts().connector_calls, 1);
            assert_eq!(resources.remaining().connector_calls, 1);
            assert_eq!(
                resources.allocate(original).unwrap_err(),
                SessionError::LimitExceeded
            );
            assert_eq!(resources.remaining().connector_calls, 1);
            drop(child);
            let _second = resources.allocate(SessionResourceAmounts {
                connector_calls: 1,
                ..Default::default()
            })?;
            assert!(resources.remaining().is_zero());
            Ok(())
        },
    );
}

#[test]
fn legacy_artifact_deadline_is_checked_after_claim_commit_and_after_actual_readback() {
    for after_read in [false, true] {
        let c = coordinator(false);
        let started = start(&c);
        let deadline = c
            .details(&owner(), &started.session)
            .unwrap()
            .budget
            .deadline_ms;
        let now = c.host.now.clone();
        let hook: Box<dyn FnOnce() + Send> = Box::new(move || {
            now.store(deadline, Ordering::SeqCst);
        });
        if after_read {
            *c.repository.artifact_read_hook.lock().unwrap() = Some(hook);
        } else {
            *c.repository.dispatch_append_hook.lock().unwrap() = Some(hook);
        }
        assert_eq!(
            continue_task(&c, &started).unwrap().state,
            SessionState::Failed
        );
        let cp = c.details(&owner(), &started.session).unwrap();
        assert_eq!(cp.artifact.is_some(), after_read);
        assert!(cp.snapshot.final_evidence.is_none());
        assert_eq!(cp.budget.actions, 1);
    }
}

#[test]
fn denied_or_withdrawn_consent_cannot_approve_or_consume_an_approval_command() {
    for status in [1, 2] {
        let c = coordinator(false);
        c.host.consent.store(1, Ordering::SeqCst);
        let started = start(&c);
        let pending = continue_task(&c, &started).unwrap();
        assert_eq!(pending.state, SessionState::PendingConsent);
        let before = c.details(&owner(), &started.session).unwrap();
        c.host.revoked.store(status, Ordering::SeqCst);
        let at = mutation(&pending, "denied-approval");
        let key = CommandKey {
            owner: owner(),
            command: at.command.clone(),
        };
        assert_eq!(
            c.execute(
                &owner(),
                SessionCommand::Approve {
                    at,
                    pending: pending.pending.unwrap().id,
                    consent: ConsentRecordRef(reference("denied-consent")),
                }
            ),
            Err(SessionError::AuthorityDenied)
        );
        assert_eq!(c.details(&owner(), &started.session).unwrap(), before);
        assert_eq!(
            c.repository.command_outcome(&key),
            Err(SessionError::Unavailable)
        );
        assert!(before.accepted_consent.is_none());
        assert!(before.artifact.is_none());
    }
}

#[test]
fn an_additional_current_action_denial_cannot_be_converted_into_a_consent_question() {
    let c = coordinator(false);
    let started = start(&c);
    let before = c.details(&owner(), &started.session).unwrap();
    c.host.change.store(6, Ordering::SeqCst);
    c.host
        .change_at
        .store(c.host.prepares.load(Ordering::SeqCst) + 1, Ordering::SeqCst);
    assert_eq!(
        continue_task(&c, &started),
        Err(SessionError::AuthorityDenied)
    );
    assert_eq!(c.details(&owner(), &started.session).unwrap(), before);
    assert!(before.pending.is_none());
    assert!(before.artifact.is_none());
    assert!(c.repository.rows.lock().unwrap().records.is_empty());
}

#[path = "support/complete_scoped_snapshot_fixture.rs"]
pub mod complete_snapshot_fixture;
#[path = "support/mixed_goal_recovery_cases.rs"]
mod mixed_goal_recovery_cases;
#[path = "support/prepared_before_fixture.rs"]
mod prepared_before_fixture;
use mixed_goal_recovery_cases::ConnectorRegistration;

#[path = "support/legacy_default_host_cases.rs"]
mod legacy_default_host_cases;

#[path = "support/consent.rs"]
mod consent;
