//! #276 PostgreSQL journal: scoped row locks, immutable records and global owner ledger.
use crate::cognitive_store::{CognitiveStore, StoreError};
use gateway_application::codex::security::{credential_free, credential_free_payload};
use gateway_application::sessions::*;
use gateway_domain::{CapabilityId, ConditionId, ContextScopeId, Intent, PlanStepId, SourceId};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
#[path = "session_store_observation_audit.rs"]
mod observation_audit;
use observation_audit::ObservationPolicyAudit;
#[path = "session_store_development.rs"]
mod development_evidence;
pub(crate) use development_evidence::{learning_status, now_seconds};
#[path = "session_store_retention.rs"]
mod retention;
use retention::Lookup;
#[path = "session_store_handoff.rs"]
pub(crate) mod handoff;

#[path = "session_store_attempts.rs"]
mod repair_attempts;

const MAX_SESSIONS: usize = 64;
const MAX_ENTRIES: usize = 4096;

impl From<StoreError> for SessionError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::CommitUnknown => Self::OutcomeUnknown,
            StoreError::Limit => Self::LimitExceeded,
            _ => Self::StorageUnavailable,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    owner: OwnerBinding,
    intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    basis: Option<ArtifactGoalBasis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connector_goal: Option<ConnectorGoalWire>,
    execution: RequestedExecution,
    snapshot: SessionSnapshot,
    budget: SessionBudget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resource_ledger: Option<SessionResourceLedger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pre_execution_goal: Option<PreExecutionGoalRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prepared_before: Option<PreparedBeforeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_proposal: Option<SessionProposalClaim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect_claim: Option<SessionEffectClaim>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    completed_steps: Vec<CompletedConnectorStep>,
    pending: Option<PendingWire>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    semantic_replies: Vec<SemanticReply>,
    accepted_consent: Option<ConsentEvidence>,
    authority_events: Vec<EventWire>,
    selected_source: Option<RecordRef>,
    artifact: Option<RecordRef>,
    lease_until_ms: Option<u64>,
    initial_assessment: Option<InitialAssessment>,
}
fn checked_checkpoint(checkpoint: &SessionCheckpoint) -> Result<Checkpoint, SessionError> {
    let checkpoint = Checkpoint::from_typed(checkpoint);
    let projection = serde_json::to_value(&checkpoint).map_err(|_| SessionError::InvalidState)?;
    if !credential_free(&projection) {
        return Err(SessionError::AuthorityDenied);
    }
    Ok(checkpoint)
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectorGoalWire {
    scope: ContextScopeId,
    plan: RecordRef,
    steps: Vec<String>,
    observations: Vec<ConditionObservationWire>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionObservationWire {
    condition: ConditionId,
    source: SourceId,
    capability: CapabilityId,
    operation_class: ReadOperationWire,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReadOperationWire {
    Read,
    Search,
    Inspect,
}

impl From<ReadOperationWire> for gateway_application::connectors::ConnectorOperationClass {
    fn from(value: ReadOperationWire) -> Self {
        match value {
            ReadOperationWire::Read => Self::Read,
            ReadOperationWire::Search => Self::Search,
            ReadOperationWire::Inspect => Self::Inspect,
        }
    }
}
impl From<gateway_application::connectors::ConnectorOperationClass> for ReadOperationWire {
    fn from(value: gateway_application::connectors::ConnectorOperationClass) -> Self {
        match value {
            gateway_application::connectors::ConnectorOperationClass::Read => Self::Read,
            gateway_application::connectors::ConnectorOperationClass::Search => Self::Search,
            gateway_application::connectors::ConnectorOperationClass::Inspect => Self::Inspect,
            gateway_application::connectors::ConnectorOperationClass::Mutate
            | gateway_application::connectors::ConnectorOperationClass::Admin => {
                unreachable!("validated connector goals only contain read operations")
            }
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "payload",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum PendingWire {
    Source(SourceQuestion),
    Semantic(Box<SemanticQuestionSet>),
    Consent(Box<ActionBinding>),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum EventWire {
    Denied {
        pending: PendingId,
        revision: Revision,
    },
    Withdrawn {
        record: RecordRef,
        revision: Revision,
    },
}
impl Checkpoint {
    fn from_typed(c: &SessionCheckpoint) -> Self {
        let (basis, connector_goal) = match c.goal.as_artifact() {
            Some(goal) => (Some(goal.basis().clone()), None),
            None => {
                let goal = c
                    .goal
                    .as_connector()
                    .expect("session goal has one supported variant");
                (
                    None,
                    Some(ConnectorGoalWire {
                        scope: goal.scope().clone(),
                        plan: goal.plan().clone(),
                        steps: goal
                            .steps()
                            .iter()
                            .map(|step| step.as_str().to_owned())
                            .collect(),
                        observations: goal
                            .observations()
                            .iter()
                            .map(|mapping| ConditionObservationWire {
                                condition: mapping.condition().clone(),
                                source: mapping.source().clone(),
                                capability: mapping.capability().clone(),
                                operation_class: mapping.operation_class().into(),
                            })
                            .collect(),
                    }),
                )
            }
        };
        Self {
            owner: c.owner.clone(),
            intent: c.goal.intent().clone(),
            basis,
            connector_goal,
            execution: c.execution,
            snapshot: c.snapshot.clone(),
            budget: c.budget.clone(),
            resource_ledger: c.resource_ledger.clone(),
            pre_execution_goal: c.pre_execution_goal.clone(),
            prepared_before: c.prepared_before.clone(),
            model_proposal: c.model_proposal.clone(),
            effect_claim: c.effect_claim.clone(),
            completed_steps: c.completed_steps.clone(),
            pending: c.pending.as_ref().map(|p| match p {
                PendingInteraction::Source(q) => PendingWire::Source(q.clone()),
                PendingInteraction::Semantic(q) => PendingWire::Semantic(q.clone()),
                PendingInteraction::Consent(a) => PendingWire::Consent(a.clone()),
            }),
            semantic_replies: c.semantic_replies.clone(),
            accepted_consent: c.accepted_consent.clone(),
            authority_events: c
                .authority_events
                .iter()
                .map(|e| match e {
                    AuthorityEvent::Denied { pending, revision } => EventWire::Denied {
                        pending: pending.clone(),
                        revision: *revision,
                    },
                    AuthorityEvent::Withdrawn { record, revision } => EventWire::Withdrawn {
                        record: record.0.clone(),
                        revision: *revision,
                    },
                })
                .collect(),
            selected_source: c.selected_source.clone(),
            artifact: c.artifact.clone(),
            lease_until_ms: c.lease_until_ms,
            initial_assessment: c.initial_assessment.clone(),
        }
    }
    fn typed(&self) -> Result<SessionCheckpoint, SessionError> {
        let goal = match (&self.basis, &self.connector_goal) {
            (Some(basis), None) => SupportedSessionGoal::artifact(SupportedArtifactGoal::validate(
                self.intent.clone(),
                basis.clone(),
            )?),
            (None, Some(goal)) => {
                SupportedSessionGoal::connector(SupportedConnectorGoal::from_host_registration(
                    self.intent.clone(),
                    goal.scope.clone(),
                    goal.plan.clone(),
                    goal.steps
                        .iter()
                        .map(|step| {
                            PlanStepId::new(step.clone())
                                .map_err(|_| SessionError::StorageUnavailable)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    goal.observations
                        .iter()
                        .map(|mapping| {
                            ConditionObservationMapping::new(
                                mapping.condition.clone(),
                                mapping.source.clone(),
                                mapping.capability.clone(),
                                mapping.operation_class.into(),
                            )
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                )?)
            }
            _ => return Err(SessionError::StorageUnavailable),
        };
        let result = SessionCheckpoint {
            owner: self.owner.clone(),
            goal,
            execution: self.execution,
            snapshot: self.snapshot.clone(),
            budget: self.budget.clone(),
            resource_ledger: self.resource_ledger.clone(),
            pre_execution_goal: self.pre_execution_goal.clone(),
            prepared_before: self.prepared_before.clone(),
            model_proposal: self.model_proposal.clone(),
            effect_claim: self.effect_claim.clone(),
            completed_steps: self.completed_steps.clone(),
            pending: self.pending.as_ref().map(|p| match p {
                PendingWire::Source(q) => PendingInteraction::Source(q.clone()),
                PendingWire::Semantic(q) => PendingInteraction::Semantic(q.clone()),
                PendingWire::Consent(a) => PendingInteraction::Consent(a.clone()),
            }),
            semantic_replies: self.semantic_replies.clone(),
            accepted_consent: self.accepted_consent.clone(),
            authority_events: self
                .authority_events
                .iter()
                .map(|e| match e {
                    EventWire::Denied { pending, revision } => AuthorityEvent::Denied {
                        pending: pending.clone(),
                        revision: *revision,
                    },
                    EventWire::Withdrawn { record, revision } => AuthorityEvent::Withdrawn {
                        record: ConsentRecordRef(record.clone()),
                        revision: *revision,
                    },
                })
                .collect(),
            selected_source: self.selected_source.clone(),
            artifact: self.artifact.clone(),
            lease_until_ms: self.lease_until_ms,
            initial_assessment: self.initial_assessment.clone(),
        };
        result.validate()?;
        if result.selected_source.as_ref().is_some_and(|r| {
            result
                .goal
                .as_artifact()
                .is_none_or(|goal| !goal.basis().sources.contains(r))
        }) {
            return Err(SessionError::StorageUnavailable);
        }
        Ok(result)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSession {
    // Missing on pre-binding sessions. Never infer an empty history for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    solver_ledgers: Option<std::collections::BTreeMap<String, String>>,
    checkpoint: Checkpoint,
    fence: u64,
}
impl StoredSession {
    fn typed(&self) -> Result<FencedSession, SessionError> {
        Ok(FencedSession {
            checkpoint: self.checkpoint.typed()?,
            fence: FenceToken::new(self.fence)?,
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    key: CommandKey,
    outcome: CommandOutcome,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    owner: OwnerBinding,
    reference: RecordRef,
    kind: RecordKind,
    bytes: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retention: Option<retention::Retention>,
    sessions: Vec<StoredSession>,
    commands: Vec<Ledger>,
    records: Vec<Record>,
    grants: Vec<ConsentEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    observation_policy_audits: Vec<ObservationPolicyAudit>,
}
impl Journal {
    fn initial() -> Self {
        Self {
            schema_version: 2,
            retention: None,
            sessions: vec![],
            commands: vec![],
            records: vec![],
            grants: vec![],
            observation_policy_audits: vec![],
        }
    }
    fn validate(
        &self,
        scope: &ContextScopeId,
        authority: &ConsentAuthority,
    ) -> Result<(), SessionError> {
        if self.schema_version != 2
            || self.sessions.len() > MAX_SESSIONS
            || self.commands.len() > MAX_ENTRIES
            || self.records.len() > MAX_ENTRIES
            || self.grants.len() > MAX_ENTRIES
        {
            return Err(SessionError::StorageUnavailable);
        }
        for (i, s) in self.sessions.iter().enumerate() {
            let typed = s.typed()?;
            if s.checkpoint.initial_assessment.is_none() {
                return Err(SessionError::StorageUnavailable);
            }
            if typed.checkpoint.goal.scope() != scope {
                return Err(SessionError::StorageUnavailable);
            }
            if let Some(accepted) = &typed.checkpoint.accepted_consent {
                authority.authenticate(accepted)?;
                if accepted.status != GrantState::Granted
                    || !self.grants.iter().any(|row| {
                        row.reference == accepted.reference
                            && row.binding == accepted.binding
                            && row.issuer == accepted.issuer
                            && row.status != GrantState::Denied
                    })
                {
                    return Err(SessionError::StorageUnavailable);
                }
            }
            if s.checkpoint
                .snapshot
                .command_outcome
                .as_ref()
                .is_none_or(|outcome| {
                    !self.commands.iter().any(|entry| {
                        entry.key.owner == s.checkpoint.owner && entry.outcome == *outcome
                    })
                })
            {
                return Err(SessionError::StorageUnavailable);
            }
            if self.sessions[..i]
                .iter()
                .any(|p| p.checkpoint.snapshot.session == s.checkpoint.snapshot.session)
            {
                return Err(SessionError::StorageUnavailable);
            }
            if let Some(marker) = &s.checkpoint.pre_execution_goal
                && !self.records.iter().any(|record| {
                    record.owner == s.checkpoint.owner
                        && record.reference == marker.record
                        && record.kind == RecordKind::PreExecutionGoal
                })
            {
                return Err(SessionError::StorageUnavailable);
            }
            if let Some(before) = &s.checkpoint.prepared_before {
                let record = self
                    .records
                    .iter()
                    .find(|record| {
                        record.owner == s.checkpoint.owner
                            && record.reference == before.record
                            && record.kind == RecordKind::CompleteBefore
                    })
                    .ok_or(SessionError::StorageUnavailable)?;
                // This validator already holds the PostgreSQL journal lock.
                // Revalidate DATA directly; calling a repository loader here
                // would recursively enter the same connection/transaction.
                decode_before_record(before, &record.bytes, before.validated_at_ms)
                    .map_err(|_| SessionError::StorageUnavailable)?;
            }
            if let Some(model) = &s.checkpoint.model_proposal
                && let Some(reference) = &model.result
            {
                let record = self
                    .records
                    .iter()
                    .find(|record| {
                        record.owner == s.checkpoint.owner
                            && record.reference == *reference
                            && record.kind == RecordKind::ModelProposal
                    })
                    .ok_or(SessionError::StorageUnavailable)?;
                decode_session_proposal(model, &record.bytes)
                    .map_err(|_| SessionError::StorageUnavailable)?;
            }
            if let Some(effect) = &s.checkpoint.effect_claim
                && let Some(after) = &effect.after
            {
                let record = self
                    .records
                    .iter()
                    .find(|record| {
                        record.owner == s.checkpoint.owner
                            && record.reference == after.record
                            && record.kind == RecordKind::CompleteAfter
                    })
                    .ok_or(SessionError::StorageUnavailable)?;
                let before = s
                    .checkpoint
                    .prepared_before
                    .as_ref()
                    .ok_or(SessionError::StorageUnavailable)?;
                decode_effect_after(effect, before, &record.bytes)
                    .map_err(|_| SessionError::StorageUnavailable)?;
            }
            for step in &s.checkpoint.completed_steps {
                let after = step
                    .effect
                    .after
                    .as_ref()
                    .ok_or(SessionError::StorageUnavailable)?;
                let proposal = step
                    .proposal
                    .result
                    .as_ref()
                    .ok_or(SessionError::StorageUnavailable)?;
                let load = |reference: &RecordRef, kind: RecordKind| {
                    self.records
                        .iter()
                        .find(|record| {
                            record.owner == s.checkpoint.owner
                                && &record.reference == reference
                                && record.kind == kind
                        })
                        .map(|record| record.bytes.as_slice())
                        .ok_or(SessionError::StorageUnavailable)
                };
                decode_before_record(
                    &step.before,
                    load(&step.before.record, RecordKind::CompleteBefore)?,
                    step.before.validated_at_ms,
                )
                .map_err(|_| SessionError::StorageUnavailable)?;
                decode_session_proposal(&step.proposal, load(proposal, RecordKind::ModelProposal)?)
                    .map_err(|_| SessionError::StorageUnavailable)?;
                decode_effect_after(
                    &step.effect,
                    &step.before,
                    load(&after.record, RecordKind::CompleteAfter)?,
                )
                .map_err(|_| SessionError::StorageUnavailable)?;
                if !self.grants.iter().any(|grant| {
                    grant.reference == step.consent && grant.binding == step.effect.action
                }) {
                    return Err(SessionError::StorageUnavailable);
                }
            }
            for (reference, kind) in [
                (&s.checkpoint.artifact, RecordKind::Artifact),
                (&s.checkpoint.snapshot.final_evidence, RecordKind::Evidence),
            ] {
                let Some(r) = reference else {
                    continue;
                };
                if !self.records.iter().any(|record| {
                    record.owner == s.checkpoint.owner
                        && record.reference == *r
                        && record.kind == kind
                }) {
                    return Err(SessionError::StorageUnavailable);
                }
            }
        }
        let mut command_keys = std::collections::BTreeSet::new();
        for c in &self.commands {
            if !command_keys.insert(&c.key)
                || c.key.command != c.outcome.command
                || !self.sessions.iter().any(|s| {
                    s.checkpoint.owner == c.key.owner
                        && s.checkpoint.snapshot.session == c.outcome.session
                        && c.outcome.revision.value() > 0
                        && c.outcome.revision <= s.checkpoint.snapshot.revision
                })
            {
                return Err(SessionError::StorageUnavailable);
            }
        }
        for (i, r) in self.records.iter().enumerate() {
            if r.bytes.len() > 1_048_576
                || content_reference(r.reference.id().as_str(), &r.bytes)? != r.reference
                || self.records[..i].iter().any(|p| {
                    p.owner == r.owner
                        && p.reference.id() == r.reference.id()
                        && p.reference.revision() == r.reference.revision()
                })
            {
                return Err(SessionError::StorageUnavailable);
            }
            if r.kind == RecordKind::CompleteBefore
                && self
                    .sessions
                    .iter()
                    .filter(|session| {
                        session.checkpoint.owner == r.owner
                            && (session
                                .checkpoint
                                .prepared_before
                                .as_ref()
                                .is_some_and(|before| before.record == r.reference)
                                || session
                                    .checkpoint
                                    .completed_steps
                                    .iter()
                                    .any(|step| step.before.record == r.reference))
                    })
                    .count()
                    != 1
            {
                return Err(SessionError::StorageUnavailable);
            }
            if r.kind == RecordKind::ModelProposal
                && self
                    .sessions
                    .iter()
                    .filter(|session| {
                        session.checkpoint.owner == r.owner
                            && (session
                                .checkpoint
                                .model_proposal
                                .as_ref()
                                .and_then(|model| model.result.as_ref())
                                == Some(&r.reference)
                                || session.checkpoint.completed_steps.iter().any(|step| {
                                    step.proposal.result.as_ref() == Some(&r.reference)
                                }))
                    })
                    .count()
                    != 1
            {
                return Err(SessionError::StorageUnavailable);
            }
            if r.kind == RecordKind::CompleteAfter
                && self
                    .sessions
                    .iter()
                    .filter(|session| {
                        session.checkpoint.owner == r.owner
                            && (session
                                .checkpoint
                                .effect_claim
                                .as_ref()
                                .and_then(|effect| effect.after.as_ref())
                                .is_some_and(|after| after.record == r.reference)
                                || session.checkpoint.completed_steps.iter().any(|step| {
                                    step.effect
                                        .after
                                        .as_ref()
                                        .is_some_and(|after| after.record == r.reference)
                                }))
                    })
                    .count()
                    != 1
            {
                return Err(SessionError::StorageUnavailable);
            }
        }
        observation_audit::validate(self, scope)?;
        for (i, grant) in self.grants.iter().enumerate() {
            authority.authenticate(grant)?;
            if self.grants[..i].iter().any(|prior| {
                prior.reference == grant.reference && prior.binding.owner == grant.binding.owner
            }) || !self.sessions.iter().any(|session| {
                session.checkpoint.owner == grant.binding.owner
                    && session.checkpoint.snapshot.session == grant.binding.session
                    && session.checkpoint.snapshot.run == grant.binding.run
                    && session.checkpoint.snapshot.revision >= grant.binding.issued_revision
            }) {
                return Err(SessionError::StorageUnavailable);
            }
        }
        Ok(())
    }
    fn index(&self, owner: &OwnerBinding, id: &SessionId) -> Result<usize, SessionError> {
        self.sessions
            .iter()
            .position(|s| s.checkpoint.snapshot.session == *id && s.checkpoint.owner == *owner)
            .ok_or(SessionError::ScopeDenied)
    }
}
#[derive(Clone)]
pub struct PostgresSessionStore {
    store: CognitiveStore,
    consent_authority: Arc<ConsentAuthority>,
    verified_journal: Arc<Mutex<Option<(String, Journal)>>>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct ReviewDenials {
    count: u64,
    last_at: Option<i64>,
    last_code: Option<String>,
}

impl PostgresSessionStore {
    pub(crate) fn review_sessions(
        &self,
        owner: &OwnerBinding,
    ) -> Result<Vec<SessionId>, SessionError> {
        let mut sessions = Vec::new();
        let mut collect = |journal: &Journal| {
            sessions.extend(
                journal
                    .sessions
                    .iter()
                    .filter(|s| &s.checkpoint.owner == owner)
                    .map(|s| s.checkpoint.snapshot.session.clone()),
            )
        };
        let batches = self.read(|journal| {
            collect(journal);
            Ok(journal.retention.map_or(0, |stats| stats.batches))
        })?;
        for batch in 1..=batches {
            let name = format!("task-archive-v2-{batch}");
            self.store
                .inspect(&name, |row| -> Result<(), SessionError> {
                    let journal =
                        self.decode_archive(&name, row.ok_or(SessionError::StorageUnavailable)?.0)?;
                    collect(&journal);
                    Ok(())
                })?;
        }
        Ok(sessions)
    }

    pub(crate) fn review_denials(
        &self,
        key: &str,
        denial: Option<SessionError>,
    ) -> Result<ReviewDenials, SessionError> {
        if let Some(error) = denial {
            self.store
                .transact(key, &ReviewDenials::default(), |audit| {
                    audit.count = audit.count.saturating_add(1);
                    audit.last_at = Some(now_seconds()?);
                    audit.last_code = Some(error.code().to_owned());
                    Ok(audit.clone())
                })
        } else {
            self.store.inspect(key, |row| {
                row.map_or(Ok(ReviewDenials::default()), |r| {
                    serde_json::from_str(r.0).map_err(|_| SessionError::StorageUnavailable)
                })
            })
        }
    }

    pub(crate) fn database(&self) -> crate::database::Database {
        self.store.pool.clone()
    }

    pub fn new(store: CognitiveStore) -> Result<Self, SessionError> {
        Ok(Self {
            consent_authority: Arc::new(store.consent_authority()?),
            store,
            verified_journal: Arc::default(),
        })
    }
    fn read<R>(
        &self,
        operation: impl FnOnce(&Journal) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        self.store.inspect("task-sessions-v2", |row| {
            let Some((payload, digest)) = row else {
                return operation(&Journal::initial());
            };
            let mut verified = self
                .verified_journal
                .lock()
                .map_err(|_| SessionError::StorageUnavailable)?;
            // The database read verifies the exact bytes under its row lock.
            // Reuse their validation while the same journal digest is current.
            if let Some((prior, journal)) = verified.as_ref()
                && prior == digest
            {
                return operation(journal);
            }
            let journal: Journal =
                serde_json::from_str(payload).map_err(|_| SessionError::StorageUnavailable)?;
            journal.validate(self.store.scope(), &self.consent_authority)?;
            let result = operation(&journal);
            *verified = Some((digest.to_owned(), journal));
            result
        })
    }
    fn run<R>(
        &self,
        operation: impl FnOnce(&mut Journal) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        self.update(None, operation)
    }
    fn verify_locked(
        &self,
        journal: &Journal,
        evidence: &ConsentEvidence,
        owner: &OwnerBinding,
        action: &ActionBinding,
        now: u64,
    ) -> Result<VerifiedConsent, SessionError> {
        if !journal.grants.contains(evidence) {
            return Err(SessionError::AuthorityDenied);
        }
        self.consent_authority.verify(evidence, owner, action, now)
    }

    pub(crate) fn consent(
        &self,
        owner: &OwnerBinding,
        reference: &ConsentRecordRef,
    ) -> Result<ConsentStatus, SessionError> {
        self.lookup(Lookup::Consent(owner, reference), |j| {
            let g = j
                .grants
                .iter()
                .find(|g| g.binding.owner == *owner && &g.reference == reference)
                .ok_or(SessionError::Unavailable)?;
            Ok(match g.status {
                GrantState::Granted => {
                    let cp = &j.sessions[j.index(owner, &g.binding.session)?].checkpoint;
                    if cp.snapshot.state.terminal() {
                        return Err(SessionError::AuthorityDenied);
                    }
                    let expected = match (&cp.pending, &cp.accepted_consent) {
                        (Some(PendingWire::Consent(action)), None)
                            if cp.snapshot.revision == action.issued_revision =>
                        {
                            action.as_ref()
                        }
                        (_, Some(accepted)) if accepted == g => accepted.binding(),
                        _ => return Err(SessionError::InvalidInteraction),
                    };
                    ConsentStatus::Granted(Box::new(self.consent_authority.verify(
                        g,
                        owner,
                        expected,
                        observation_audit::now_ms()?,
                    )?))
                }
                GrantState::Denied => ConsentStatus::Denied,
                GrantState::Withdrawn => ConsentStatus::Withdrawn,
            })
        })
    }
    /// The caller authenticates an allowed issuer through the trusted host. This
    /// operation is intentionally absent from the MCP command surface.
    pub(crate) fn issue(
        &self,
        owner: &OwnerBinding,
        session: &SessionId,
        issuer: &PrincipalId,
        decision: &str,
        now: u64,
        expected: Option<&PendingRef>,
    ) -> Result<Option<RecordRef>, SessionError> {
        if issuer != &owner.principal {
            return Err(SessionError::AuthorityDenied);
        }
        let authority = &self.consent_authority;
        self.update(Some(session), |j| {
            let i = j.index(owner, session)?;
            let current = j.sessions[i].typed()?;
            if current.checkpoint.snapshot.state.terminal() {
                if decision != "withdraw" {
                    return Err(SessionError::InvalidState);
                }
                let grant = j
                    .grants
                    .iter_mut()
                    .filter(|grant| {
                        grant.binding.owner == *owner
                            && grant.binding.session == *session
                            && grant.binding.run == current.checkpoint.snapshot.run
                            && grant.status == GrantState::Granted
                            && expected.is_none_or(|target| matches_target(&grant.binding, target))
                    })
                    .max_by_key(|grant| grant.binding.issued_revision)
                    .ok_or(SessionError::Unavailable)?;
                // Authority audit remains live while the task's terminal snapshot,
                // revision and immutable verification receipt remain historical.
                *grant =
                    authority.sign(grant.binding.clone(), issuer.clone(), GrantState::Withdrawn)?;
                return Ok(None);
            }
            let binding = match (
                &current.checkpoint.pending,
                &current.checkpoint.accepted_consent,
            ) {
                (Some(PendingInteraction::Consent(a)), _) => a.as_ref().clone(),
                (_, Some(g)) if decision == "withdraw" => g.binding().clone(),
                _ => return Err(SessionError::InvalidInteraction),
            };
            if expected.is_some_and(|target| !matches_target(&binding, target)) {
                return Err(SessionError::InvalidInteraction);
            }
            if now >= binding.expires_at_ms && decision != "withdraw" {
                return Err(SessionError::ExpiredInteraction);
            }
            let status = match decision {
                "approve" => GrantState::Granted,
                "deny" => GrantState::Denied,
                "withdraw" => GrantState::Withdrawn,
                _ => return Err(SessionError::InvalidInput),
            };
            let mut withdrawn_reference = None;
            if decision == "withdraw" {
                let g = j
                    .grants
                    .iter_mut()
                    .find(|g| g.binding == binding && g.status == GrantState::Granted)
                    .ok_or(SessionError::Unavailable)?;
                *g = authority.sign(binding.clone(), issuer.clone(), status)?;
                withdrawn_reference = Some(g.reference.clone());
            } else {
                if j.grants.iter().any(|g| g.binding == binding) {
                    return Err(SessionError::Duplicate);
                }
                if j.grants.len() == MAX_ENTRIES {
                    return Err(SessionError::LimitExceeded);
                }
                let row = authority.sign(binding.clone(), issuer.clone(), status)?;
                let reference = row.reference.0.clone();
                j.grants.push(row);
                if status == GrantState::Granted {
                    return Ok(Some(reference));
                }
            }
            let mut next = current.checkpoint.clone();
            next.snapshot.revision = next.snapshot.revision.next()?;
            if status == GrantState::Denied {
                next.authority_events.push(AuthorityEvent::Denied {
                    pending: binding.pending,
                    revision: next.snapshot.revision,
                });
            } else {
                next.authority_events.push(AuthorityEvent::Withdrawn {
                    record: withdrawn_reference.ok_or(SessionError::InvalidInteraction)?,
                    revision: next.snapshot.revision,
                });
            }
            // Pure compilation has no external effect; replacing the fence stops
            // all later result commits from an outstanding compiler.
            let uncertain = next
                .effect_claim
                .as_ref()
                .is_some_and(|claim| claim.claim_revision.is_some());
            next.snapshot.state = if uncertain {
                SessionState::OutcomeUnknown
            } else {
                SessionState::Failed
            };
            next.snapshot.pending = None;
            next.pending = None;
            next.lease_until_ms = None;
            next.snapshot.dispatch_knowledge = if uncertain {
                DispatchKnowledge::Unknown
            } else {
                DispatchKnowledge::Stopped
            };
            next.validate()?;
            j.sessions[i].checkpoint = Checkpoint::from_typed(&next);
            j.sessions[i].fence = current
                .fence
                .value()
                .checked_add(1)
                .ok_or(SessionError::LimitExceeded)?;
            Ok(None)
        })
    }
}
fn matches_target(binding: &ActionBinding, target: &PendingRef) -> bool {
    binding.pending == target.id
        && binding.issued_revision == target.issued_revision
        && binding.expires_at_ms == target.expires_at_ms
}
impl SessionJournalPort for PostgresSessionStore {
    fn load(
        &self,
        owner: &OwnerBinding,
        session: &SessionId,
    ) -> Result<FencedSession, SessionError> {
        self.lookup(Lookup::Session(session), |j| {
            j.sessions[j.index(owner, session)?].typed()
        })
    }
    fn command_outcome(&self, key: &CommandKey) -> Result<CommandOutcome, SessionError> {
        self.lookup(Lookup::Command(key), |j| {
            j.commands
                .iter()
                .find(|c| c.key == *key)
                .map(|c| c.outcome.clone())
                .ok_or(SessionError::Unavailable)
        })
    }
    fn create(
        &self,
        command: &CommandId,
        initial: SessionCheckpoint,
    ) -> Result<FencedSession, SessionError> {
        initial.validate()?;
        if initial.initial_assessment.is_none() {
            return Err(SessionError::InvalidState);
        }
        if initial.goal.scope() != self.store.scope() {
            return Err(SessionError::ScopeDenied);
        }
        if initial.snapshot.revision.value() != 1
            || initial.budget.actions != 0
            || initial.budget.retries != 0
            || initial.snapshot.command_outcome.as_ref().is_none_or(|o| {
                o.command != *command
                    || o.revision.value() != 1
                    || o.session != initial.snapshot.session
            })
        {
            return Err(SessionError::InvalidState);
        }
        let checkpoint = checked_checkpoint(&initial)?;
        self.run(|j| {
            let key = CommandKey {
                owner: initial.owner.clone(),
                command: command.clone(),
            };
            if j.commands.iter().any(|c| c.key == key) {
                return Err(SessionError::Duplicate);
            }
            if j.sessions
                .iter()
                .any(|s| s.checkpoint.snapshot.session == initial.snapshot.session)
            {
                return Err(SessionError::Duplicate);
            }
            if j.sessions.len() == MAX_SESSIONS || j.commands.len() == MAX_ENTRIES {
                return Err(SessionError::LimitExceeded);
            }
            let outcome = initial
                .snapshot
                .command_outcome
                .clone()
                .ok_or(SessionError::InvalidState)?;
            j.commands.push(Ledger { key, outcome });
            j.sessions.push(StoredSession {
                solver_ledgers: Some(Default::default()),
                checkpoint,
                fence: 1,
            });
            Ok(FencedSession {
                checkpoint: initial,
                fence: FenceToken::new(1)?,
            })
        })
    }
    fn append(
        &self,
        owner: &OwnerBinding,
        transition: JournalAppend,
    ) -> Result<FencedSession, SessionError> {
        let session = transition.session.clone();
        self.update(Some(&session), |j| {
            let i = j.index(owner, &transition.session)?;
            let current = j.sessions[i].typed()?;
            if let Some(command) = &transition.command
                && j.commands
                    .iter()
                    .any(|c| c.key.owner == *owner && c.key.command == *command)
            {
                return Err(SessionError::Duplicate);
            }
            transition.validate_against(&current)?;
            if let Some(evidence) = &transition.next.accepted_consent
                && current.checkpoint.accepted_consent.as_ref() != Some(evidence)
            {
                let Some(PendingInteraction::Consent(action)) = &current.checkpoint.pending else {
                    return Err(SessionError::InvalidInteraction);
                };
                let now = observation_audit::now_ms()?;
                self.verify_locked(j, evidence, owner, action, now)?
                    .check_approval(action, transition.expected_revision, now, false)?;
            }
            let checkpoint = checked_checkpoint(&transition.next)?;
            const MAX_IN_FLIGHT_PER_SCOPE: usize = 8;
            if transition.next.snapshot.state == SessionState::Dispatching
                && current.checkpoint.snapshot.state != SessionState::Dispatching
                && j.sessions
                    .iter()
                    .filter(|entry| entry.checkpoint.snapshot.state == SessionState::Dispatching)
                    .take(MAX_IN_FLIGHT_PER_SCOPE)
                    .count()
                    == MAX_IN_FLIGHT_PER_SCOPE
            {
                return Err(SessionError::LimitExceeded);
            }
            if transition.records.len() > 2
                || j.records.len() + transition.records.len() > MAX_ENTRIES
                || (transition.command.is_some() && j.commands.len() == MAX_ENTRIES)
            {
                return Err(SessionError::LimitExceeded);
            }
            for record in transition.records {
                if content_reference(record.reference.id().as_str(), &record.bytes)?
                    != record.reference
                    || record.bytes.len() > 1_048_576
                {
                    return Err(SessionError::InvalidInput);
                }
                if !credential_free_payload(&record.bytes) {
                    return Err(SessionError::AuthorityDenied);
                }
                let target = match record.kind {
                    RecordKind::Artifact => transition.next.artifact.as_ref(),
                    RecordKind::Evidence => transition.next.snapshot.final_evidence.as_ref(),
                    RecordKind::PreExecutionGoal => transition
                        .next
                        .pre_execution_goal
                        .as_ref()
                        .map(|marker| &marker.record),
                    RecordKind::CompleteBefore => transition
                        .next
                        .prepared_before
                        .as_ref()
                        .map(|before| &before.record),
                    RecordKind::ModelProposal => transition
                        .next
                        .model_proposal
                        .as_ref()
                        .and_then(|model| model.result.as_ref()),
                    RecordKind::CompleteAfter => transition
                        .next
                        .effect_claim
                        .as_ref()
                        .and_then(|claim| claim.after.as_ref())
                        .or_else(|| {
                            transition
                                .next
                                .completed_steps
                                .last()
                                .and_then(|step| step.effect.after.as_ref())
                        })
                        .map(|after| &after.record),
                };
                if target != Some(&record.reference) {
                    return Err(SessionError::InvalidState);
                }
                if j.records.iter().any(|r| {
                    r.owner == *owner
                        && r.reference.id() == record.reference.id()
                        && r.reference.revision() == record.reference.revision()
                }) {
                    return Err(SessionError::Duplicate);
                }
                j.records.push(Record {
                    owner: owner.clone(),
                    reference: record.reference,
                    kind: record.kind,
                    bytes: record.bytes,
                });
            }
            if let Some(command) = transition.command {
                j.commands.push(Ledger {
                    key: CommandKey {
                        owner: owner.clone(),
                        command,
                    },
                    outcome: transition
                        .next
                        .snapshot
                        .command_outcome
                        .clone()
                        .ok_or(SessionError::InvalidState)?,
                });
            }
            let fence = current
                .fence
                .value()
                .checked_add(1)
                .ok_or(SessionError::LimitExceeded)?;
            j.sessions[i].checkpoint = checkpoint;
            j.sessions[i].fence = fence;
            Ok(FencedSession {
                checkpoint: transition.next,
                fence: FenceToken::new(fence)?,
            })
        })
    }
}
impl ArtifactStoragePort for PostgresSessionStore {
    fn load_artifact(
        &self,
        owner: &OwnerBinding,
        reference: &RecordRef,
    ) -> Result<Vec<u8>, SessionError> {
        self.lookup(Lookup::Record(owner, reference), |j| {
            j.records
                .iter()
                .find(|r| r.owner == *owner && r.reference == *reference)
                .map(|r| r.bytes.clone())
                .ok_or(SessionError::Unavailable)
        })
    }
}
impl SessionRepositoryPort for PostgresSessionStore {
    fn record_kind(
        &self,
        owner: &OwnerBinding,
        reference: &RecordRef,
    ) -> Result<RecordKind, SessionError> {
        self.lookup(Lookup::Record(owner, reference), |j| {
            j.records
                .iter()
                .find(|r| r.owner == *owner && r.reference == *reference)
                .map(|r| r.kind)
                .ok_or(SessionError::Unavailable)
        })
    }
}

#[path = "session_store_solver.rs"]
pub mod solver;
#[cfg(test)]
#[path = "session_store_tests.rs"]
mod tests;
