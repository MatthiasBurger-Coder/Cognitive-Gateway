//! Transactional storage responsibilities owned by #276. The port specifies
//! acknowledgement/fencing semantics; it is not an in-memory recovery substitute.
use super::*;

/// Storage-owned fencing generation. A lost/ambiguous commit cannot be retried
/// by guessing a token or reusing transport connection identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FenceToken(u64);
impl FenceToken {
    pub fn new(value: u64) -> Result<Self, SessionError> {
        if value == 0 || value > MAX_REVISION {
            return Err(SessionError::InvalidInput);
        }
        Ok(Self(value))
    }
    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingInteraction {
    Source(SourceQuestion),
    Semantic(Box<SemanticQuestionSet>),
    Consent(Box<ActionBinding>),
}

/// CG-14's initial exact-goal verdict and the trusted input authority it assessed.
/// It is retained history, never an authorization or completed-result receipt.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialAssessment {
    pub goal: RecordRef,
    pub authority: RecordRef,
    pub outcome: String,
}

/// A selection pinned for the run, without granting effect authority.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionProcedureBinding {
    pub version: gateway_domain::procedure_promotion::ProcedureVersion,
    pub registration: RecordRef,
}

/// The recovery adapter persists each field in its own bounded/versioned format.
/// Rebuilding this typed checkpoint requires the supported-goal validator, full
/// pending payload and consumed budgets, not the redacted CG-14 diagnostic JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCheckpoint {
    pub owner: OwnerBinding,
    pub goal: SupportedSessionGoal,
    pub execution: RequestedExecution,
    pub snapshot: SessionSnapshot,
    pub budget: SessionBudget,
    pub pending: Option<PendingInteraction>,
    pub procedure: Option<SessionProcedureBinding>,
    pub semantic_before_profile: Option<RecordRef>,
    pub semantic_replies: Vec<SemanticReply>,
    pub accepted_consent: Option<VerifiedConsent>,
    pub authority_events: Vec<AuthorityEvent>,
    pub selected_source: Option<RecordRef>,
    pub artifact: Option<RecordRef>,
    pub lease_until_ms: Option<u64>,
    pub initial_assessment: Option<InitialAssessment>,
    pub resource_ledger: Option<SessionResourceLedger>,
    pub pre_execution_goal: Option<PreExecutionGoalRef>,
    pub prepared_before: Option<PreparedBeforeRef>,
    pub model_proposal: Option<SessionProposalClaim>,
    pub effect_claim: Option<SessionEffectClaim>,
    pub completed_steps: Vec<CompletedConnectorStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorityEvent {
    Denied {
        pending: PendingId,
        revision: Revision,
    },
    Withdrawn {
        record: ConsentRecordRef,
        revision: Revision,
    },
}

impl SessionCheckpoint {
    fn has_semantic_preparation(&self) -> bool {
        self.semantic_before_profile.is_some()
            && self.prepared_before.is_some()
            && self.snapshot.dispatch_knowledge == DispatchKnowledge::Prepared
    }

    pub fn validate(&self) -> Result<(), SessionError> {
        self.snapshot.validate()?;
        self.budget.validate()?;
        if self.procedure.as_ref().is_some_and(|binding| {
            binding.version.version == 0
                || self
                    .goal
                    .as_connector()
                    .is_none_or(|goal| goal.steps().len() != 1)
        }) {
            return Err(SessionError::InvalidState);
        }
        if self.semantic_before_profile.is_some()
            && (self
                .goal
                .as_connector()
                .is_none_or(|goal| goal.steps().len() != 1)
                || self.pre_execution_goal.is_some()
                || self.prepared_before.is_none()
                    && (self.pending.is_some() || !self.semantic_replies.is_empty())
                || self.semantic_replies.is_empty()
                    && (self.model_proposal.is_some() || self.effect_claim.is_some()))
        {
            return Err(SessionError::InvalidState);
        }
        match (&self.goal, &self.resource_ledger) {
            (SupportedSessionGoal::Artifact(_), None)
                if self.pre_execution_goal.is_none()
                    && self.prepared_before.is_none()
                    && self.model_proposal.is_none()
                    && self.effect_claim.is_none()
                    && self.completed_steps.is_empty() => {}
            (SupportedSessionGoal::Connector(goal), Some(ledger)) => {
                ledger.validate()?;
                if (self.effect_claim.is_none()
                    && ledger.connector_reservations().count() > self.completed_steps.len() * 2 + 1)
                    || (self.snapshot.state == SessionState::Completed
                        && self.pre_execution_goal.is_none()
                        && self
                            .effect_claim
                            .as_ref()
                            .is_none_or(|effect| effect.after.is_none()))
                    || self
                        .lease_until_ms
                        .is_some_and(|d| d == 0 || d > self.budget.deadline_ms)
                {
                    return Err(SessionError::InvalidState);
                }
                if (self.effect_claim.is_none()
                    && (matches!(self.pending, Some(PendingInteraction::Consent(_)))
                        || self.accepted_consent.is_some()))
                    || self.selected_source.is_some()
                    || self.artifact.is_some()
                {
                    return Err(SessionError::InvalidState);
                }
                let model_claims =
                    self.completed_steps.len() + usize::from(self.model_proposal.is_some());
                if (ledger.limits().amounts.model_attempts != 0
                    && ledger.used().model_attempts != model_claims as u64)
                    || self.completed_steps.len() >= goal.steps().len()
                    || ledger.connector_reservations().count() < self.completed_steps.len() * 2
                    || (!self.completed_steps.is_empty() && self.pre_execution_goal.is_some())
                {
                    return Err(SessionError::InvalidState);
                }
                for (ordinal, step) in self.completed_steps.iter().enumerate() {
                    step.validate_history(self, ordinal)?;
                }
                for r in ledger.reservations() {
                    let b = r.binding();
                    if b.owner != self.owner
                        || b.scope != *goal.scope()
                        || b.session != self.snapshot.session
                        || b.run != self.snapshot.run
                        || !goal.steps().contains(&b.step)
                        || b.revision > self.snapshot.revision
                    {
                        return Err(SessionError::InvalidState);
                    }
                }
                if self.snapshot.state == SessionState::Dispatching && self.effect_claim.is_none() {
                    let r = ledger
                        .connector_reservations()
                        .next_back()
                        .ok_or(SessionError::InvalidState)?;
                    if self.lease_until_ms.is_none()
                        || self.snapshot.dispatch.as_ref() != Some(&r.binding().dispatch)
                        || (self.model_proposal.is_none()
                            && r.binding().revision != self.snapshot.revision)
                        || self.pre_execution_goal.is_some()
                        || self.prepared_before.is_some() != self.model_proposal.is_some()
                    {
                        return Err(SessionError::InvalidState);
                    }
                }
                if let Some(before) = &self.prepared_before {
                    before.validate_for(self)?;
                    if goal.steps().get(self.completed_steps.len())
                        != Some(&before.binding.capture.step)
                    {
                        return Err(SessionError::InvalidState);
                    }
                    if self.pre_execution_goal.is_some()
                        || (self.snapshot.final_evidence.is_some()
                            && self
                                .effect_claim
                                .as_ref()
                                .is_none_or(|effect| effect.after.is_none()))
                        || (self.effect_claim.is_none()
                            && !matches!(
                                self.snapshot.state,
                                SessionState::Runnable
                                    | SessionState::Failed
                                    | SessionState::Cancelled
                                    | SessionState::Dispatching
                            ))
                            && !(self.has_semantic_preparation()
                                && matches!(self.pending, Some(PendingInteraction::Semantic(_))))
                        || (self.snapshot.state != SessionState::Dispatching
                            && self.lease_until_ms.is_some())
                        || (self.snapshot.state == SessionState::Runnable
                            && self.snapshot.dispatch_knowledge != DispatchKnowledge::Prepared)
                    {
                        return Err(SessionError::InvalidState);
                    }
                }
                if let Some(proposal) = &self.model_proposal {
                    proposal.validate(self)?;
                }
                if let Some(claim) = &self.effect_claim {
                    claim.validate(self)?;
                }
                if let Some(marker) = &self.pre_execution_goal {
                    marker.validate_for(self)?;
                    if !matches!(
                        self.snapshot.state,
                        SessionState::Runnable
                            | SessionState::Completed
                            | SessionState::Failed
                            | SessionState::Cancelled
                    ) || self.lease_until_ms.is_some()
                    {
                        return Err(SessionError::InvalidState);
                    }
                }
            }
            _ => return Err(SessionError::InvalidState),
        }
        if let Some(assessment) = &self.initial_assessment {
            if assessment.goal
                != content_reference(
                    "supported-goal",
                    &serde_json::to_vec(self.goal.intent())
                        .map_err(|_| SessionError::InvalidInput)?,
                )?
                || !["UNKNOWN", "INSUFFICIENT_EVIDENCE", "UNRESOLVED_INPUT"]
                    .contains(&assessment.outcome.as_str())
            {
                return Err(SessionError::InvalidState);
            }
        }
        if self.authority_events.len() > 4096 {
            return Err(SessionError::LimitExceeded);
        }
        match (&self.pending, self.snapshot.state, &self.snapshot.pending) {
            (
                Some(PendingInteraction::Source(question)),
                SessionState::PendingClarification,
                Some(reference),
            ) => {
                let artifact_basis = self.goal.artifact_basis()?;
                if &question.pending != reference
                    || question.alternatives.is_empty()
                    || question.alternatives.len() > 256
                    || question.basis != self.goal.artifact_basis()?.projection
                    || question
                        .alternatives
                        .iter()
                        .any(|r| !artifact_basis.sources.contains(r))
                    || question
                        .alternatives
                        .iter()
                        .enumerate()
                        .any(|(i, r)| question.alternatives[..i].contains(r))
                {
                    return Err(SessionError::InvalidInteraction);
                }
            }
            (
                Some(PendingInteraction::Semantic(questions)),
                SessionState::PendingClarification,
                Some(reference),
            ) if &questions.pending == reference
                && (self.snapshot.dispatch.is_none() || self.has_semantic_preparation())
                && self.accepted_consent.is_none() =>
            {
                questions.validate_for(self)?;
            }
            (
                Some(PendingInteraction::Consent(binding)),
                SessionState::PendingConsent,
                Some(reference),
            ) => {
                if binding.owner != self.owner
                    || binding.session != self.snapshot.session
                    || binding.run != self.snapshot.run
                    || binding.pending != reference.id
                    || binding.issued_revision != reference.issued_revision
                    || binding.expires_at_ms != reference.expires_at_ms
                    || self.snapshot.dispatch.as_ref() != Some(&binding.dispatch)
                {
                    return Err(SessionError::InvalidInteraction);
                }
            }
            (None, _, None) => {}
            _ => return Err(SessionError::InvalidInteraction),
        }
        if self.semantic_replies.len() > 128 {
            return Err(SessionError::LimitExceeded);
        }
        let mut previous = Revision::new(0)?;
        for reply in &self.semantic_replies {
            if reply.pending.issued_revision <= previous
                || reply.pending.issued_revision >= self.snapshot.revision
                || reply.pending.expires_at_ms > self.budget.deadline_ms
            {
                return Err(SessionError::InvalidInteraction);
            }
            previous = reply.pending.issued_revision;
            reply.validate_value(self.goal.scope())?;
        }
        if let Some(consent) = &self.accepted_consent {
            let binding = consent.binding();
            if binding.owner != self.owner
                || binding.session != self.snapshot.session
                || binding.run != self.snapshot.run
                || self.snapshot.dispatch.as_ref() != Some(&binding.dispatch)
                || binding.issued_revision >= self.snapshot.revision
            {
                return Err(SessionError::InvalidInteraction);
            }
        }
        if self.authority_events.iter().any(|event| {
            let revision = match event {
                AuthorityEvent::Denied { revision, .. }
                | AuthorityEvent::Withdrawn { revision, .. } => *revision,
            };
            revision.value() == 0 || revision > self.snapshot.revision
        }) {
            return Err(SessionError::InvalidState);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FencedSession {
    pub checkpoint: SessionCheckpoint,
    pub fence: FenceToken,
}

/// Conditional transition metadata is independent of the next state. Storage
/// checks all predecessor conditions atomically, including the global owner
/// command ledger. Autonomous application events have no client command key.
pub struct JournalAppend {
    pub session: SessionId,
    pub expected_revision: Revision,
    pub fence: FenceToken,
    pub command: Option<CommandId>,
    pub next: SessionCheckpoint,
    pub records: Vec<RecordWrite>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordWrite {
    pub reference: RecordRef,
    pub kind: RecordKind,
    pub bytes: Vec<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Artifact,
    Evidence,
    PreExecutionGoal,
    CompleteBefore,
    ModelProposal,
    CompleteAfter,
}

pub trait SessionRepositoryPort: SessionJournalPort + ArtifactStoragePort {
    fn record_kind(
        &self,
        owner: &OwnerBinding,
        reference: &RecordRef,
    ) -> Result<RecordKind, SessionError>;
}
impl JournalAppend {
    /// The adapter additionally checks the current fence and ledger while locked.
    /// No state/budget/event change may escape a failed append.
    pub fn validate_against(&self, current: &FencedSession) -> Result<(), SessionError> {
        current.checkpoint.validate()?;
        if self.next.owner != current.checkpoint.owner {
            return Err(SessionError::ScopeDenied);
        }
        if self.fence != current.fence
            || self.session != current.checkpoint.snapshot.session
            || self.expected_revision != current.checkpoint.snapshot.revision
        {
            return Err(SessionError::StaleRevision);
        }
        if current.checkpoint.snapshot.state.terminal() {
            return Err(SessionError::InvalidState);
        }
        self.next.validate()?;
        let old = &current.checkpoint;
        self.validate_semantic_transition(old)?;
        let advanced = self.next.completed_steps.len() == old.completed_steps.len() + 1;
        if !self.next.completed_steps.starts_with(&old.completed_steps)
            || self.next.completed_steps.len() > old.completed_steps.len() + 1
            || (advanced
                && (old.effect_claim.is_none()
                    || self.next.effect_claim.is_some()
                    || self.next.prepared_before.is_some()
                    || self.next.model_proposal.is_some()))
        {
            return Err(SessionError::InvalidState);
        }
        if self.next.goal != old.goal
            || self.next.initial_assessment != old.initial_assessment
            || self.next.procedure != old.procedure
            || self.next.semantic_before_profile != old.semantic_before_profile
            || self.next.execution != old.execution
            || self.next.snapshot.session != old.snapshot.session
            || self.next.snapshot.run != old.snapshot.run
            || self.next.snapshot.revision != self.expected_revision.next()?
            || self.next.budget.max_actions != old.budget.max_actions
            || self.next.budget.max_retries != old.budget.max_retries
            || self.next.budget.deadline_ms != old.budget.deadline_ms
            || self.next.budget.actions < old.budget.actions
            || self.next.budget.actions - old.budget.actions > 1
            || self.next.budget.retries < old.budget.retries
            || self.next.budget.retries - old.budget.retries > 1
            || old.snapshot.state == SessionState::OutcomeUnknown
                && old.goal.as_connector().is_some()
            || !self
                .next
                .authority_events
                .starts_with(&old.authority_events)
        {
            return Err(SessionError::InvalidState);
        }
        match (&old.resource_ledger, &self.next.resource_ledger) {
            (None, None) => {}
            (Some(old_ledger), Some(new_ledger)) => {
                new_ledger.validate_successor(old_ledger)?;
                let added = new_ledger.reservations().len() - old_ledger.reservations().len();
                if added > 1
                    || (added == 1
                        && (old.snapshot.state != SessionState::Runnable
                            || old.pre_execution_goal.is_some()
                            || old.budget.actions.checked_add(1) != Some(self.next.budget.actions)
                            || old.budget.retries != self.next.budget.retries
                            || self.next.snapshot.state != SessionState::Dispatching
                            || !new_ledger.reservations().last().is_some_and(|reservation| {
                                reservation.binding().revision == self.next.snapshot.revision
                                    && if old.model_proposal.is_none()
                                        && self.next.model_proposal.is_some()
                                    {
                                        reservation.amounts().model_attempts == 1
                                    } else {
                                        reservation.amounts().validate_readonly().is_ok()
                                            && (old.prepared_before.is_none()
                                                || self.next.effect_claim.as_ref().is_some_and(
                                                    |claim| {
                                                        claim.claim_revision
                                                            == Some(self.next.snapshot.revision)
                                                    },
                                                ))
                                    }
                            })))
                {
                    return Err(SessionError::InvalidState);
                }
            }
            _ => return Err(SessionError::InvalidState),
        }
        if old.goal.as_connector().is_some()
            && old.snapshot.state == SessionState::Dispatching
            && self.next.snapshot.state == SessionState::Runnable
            && self.next.pre_execution_goal.is_none()
            && self.next.prepared_before.is_none()
            && !advanced
        {
            return Err(SessionError::InvalidState);
        }
        match (&old.pre_execution_goal, &self.next.pre_execution_goal) {
            (Some(a), Some(b)) if a == b => {}
            (None, None) => {}
            (None, Some(marker))
                if old.snapshot.state == SessionState::Dispatching
                    && self.next.snapshot.state == SessionState::Runnable
                    && marker.binding.claim_revision == old.snapshot.revision
                    && marker.committed_revision == self.next.snapshot.revision =>
            {
                if self
                    .records
                    .iter()
                    .filter(|r| {
                        r.kind == RecordKind::PreExecutionGoal
                            && r.reference == marker.record
                            && content_reference(r.reference.id().as_str(), &r.bytes)
                                .ok()
                                .as_ref()
                                == Some(&r.reference)
                    })
                    .count()
                    != 1
                {
                    return Err(SessionError::InvalidState);
                }
            }
            _ => return Err(SessionError::InvalidState),
        }
        if self.records.iter().any(|r| {
            r.kind == RecordKind::PreExecutionGoal
                && (old.pre_execution_goal.is_some()
                    || self
                        .next
                        .pre_execution_goal
                        .as_ref()
                        .is_none_or(|m| m.record != r.reference))
        }) {
            return Err(SessionError::InvalidState);
        }
        match (&old.prepared_before, &self.next.prepared_before) {
            (Some(a), Some(b)) if a == b => {}
            (Some(before), None)
                if advanced
                    && self
                        .next
                        .completed_steps
                        .last()
                        .is_some_and(|step| &step.before == before) => {}

            (None, None) => {}
            (None, Some(before))
                if old.snapshot.state == SessionState::Dispatching
                    && self.next.snapshot.state == SessionState::Runnable
                    && before.binding.capture.revision == old.snapshot.revision
                    && before
                        .binding
                        .reservation
                        .as_ref()
                        .is_some_and(|r| r.fence == current.fence)
                    && before.committed_revision == self.next.snapshot.revision =>
            {
                let matching = self
                    .records
                    .iter()
                    .filter(|r| {
                        r.kind == RecordKind::CompleteBefore && r.reference == before.record
                    })
                    .collect::<Vec<_>>();
                if matching.len() != 1 {
                    return Err(SessionError::InvalidState);
                }
                decode_before_record(before, &matching[0].bytes, before.validated_at_ms)?;
            }
            _ => return Err(SessionError::InvalidState),
        }
        if self.records.iter().any(|record| {
            record.kind == RecordKind::CompleteBefore
                && (old.prepared_before.is_some()
                    || self
                        .next
                        .prepared_before
                        .as_ref()
                        .is_none_or(|r| r.record != record.reference))
        }) {
            return Err(SessionError::InvalidState);
        }
        self.validate_model_transition(old)?;
        if self.command.is_some()
            && old.effect_claim.is_some()
            && old.snapshot.state == SessionState::Dispatching
            && self.next.snapshot.state == SessionState::Dispatching
        {
            return Err(SessionError::InvalidState);
        }
        SessionEffectClaim::validate_transition(old, &self.next)?;
        let mut after_records = self
            .records
            .iter()
            .filter(|record| record.kind == RecordKind::CompleteAfter);
        let previous_after = old
            .effect_claim
            .as_ref()
            .and_then(|effect| effect.after.as_ref());
        let next_claim = if advanced {
            self.next
                .completed_steps
                .last()
                .map(|step| (&step.effect, &step.before))
        } else {
            self.next
                .effect_claim
                .as_ref()
                .zip(self.next.prepared_before.as_ref())
        };
        match (
            previous_after,
            next_claim.and_then(|(claim, _)| claim.after.as_ref()),
        ) {
            (None, Some(after)) => {
                let record = after_records.next().ok_or(SessionError::InvalidState)?;
                if record.reference != after.record
                    || after
                        .binding
                        .reservation
                        .as_ref()
                        .is_none_or(|binding| binding.fence != current.fence)
                {
                    return Err(SessionError::InvalidInteraction);
                }
                let (claim, before) = next_claim.ok_or(SessionError::InvalidState)?;
                decode_effect_after(claim, before, &record.bytes)?;
            }
            (previous, next) if previous == next => {}
            _ => return Err(SessionError::InvalidState),
        }
        if after_records.next().is_some() {
            return Err(SessionError::InvalidState);
        }
        match (&self.command, &self.next.snapshot.command_outcome) {
            (Some(command), Some(outcome))
                if command == &outcome.command
                    && outcome.revision == self.next.snapshot.revision =>
            {
                Ok(())
            }
            (None, outcome) if outcome == &old.snapshot.command_outcome => Ok(()),
            _ => Err(SessionError::InvalidState),
        }
    }

    fn validate_semantic_transition(&self, old: &SessionCheckpoint) -> Result<(), SessionError> {
        let replies = &self.next.semantic_replies;
        let prior = &old.semantic_replies;
        if replies == prior {
            return Ok(());
        }
        let Some(PendingInteraction::Semantic(questions)) = &old.pending else {
            return Err(SessionError::InvalidInteraction);
        };
        let Some(reply) = replies
            .last()
            .filter(|_| replies.len() == prior.len() + 1 && replies.starts_with(prior))
        else {
            return Err(SessionError::InvalidInteraction);
        };
        if self.command.is_none()
            || self.next.budget != old.budget
            || self.next.resource_ledger != old.resource_ledger
            || self.next.accepted_consent.is_some()
            || self.next.snapshot.dispatch.is_some()
                && !(old.has_semantic_preparation()
                    && self.next.has_semantic_preparation()
                    && self.next.snapshot.dispatch == old.snapshot.dispatch)
            || questions.reply(
                ClarificationAnswer::Semantic {
                    question: reply.question.clone(),
                    value: reply.value.clone(),
                },
                old.goal.scope(),
            )? != *reply
        {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(())
    }

    fn validate_model_transition(&self, old: &SessionCheckpoint) -> Result<(), SessionError> {
        let records = self
            .records
            .iter()
            .filter(|r| r.kind == RecordKind::ModelProposal);
        match (&old.model_proposal, &self.next.model_proposal) {
            (None, None) => {}
            (Some(model), None)
                if self.next.completed_steps.len() == old.completed_steps.len() + 1
                    && self
                        .next
                        .completed_steps
                        .last()
                        .is_some_and(|step| &step.proposal == model) => {}

            (Some(a), Some(b)) if a == b => {}
            (None, Some(claim))
                if old.prepared_before.is_some()
                    && old.snapshot.state == SessionState::Runnable
                    && self.next.snapshot.state == SessionState::Dispatching
                    && claim.result.is_none()
                    && old
                        .resource_ledger
                        .as_ref()
                        .zip(self.next.resource_ledger.as_ref())
                        .is_some_and(|(a, b)| {
                            b.reservations().len() == a.reservations().len() + 1
                        })
                    && old.budget.actions.checked_add(1) == Some(self.next.budget.actions) => {}
            (Some(a), Some(b))
                if old.snapshot.state == SessionState::Dispatching
                    && self.next.snapshot.state == SessionState::Runnable
                    && a.result.is_none()
                    && b.result.is_some() =>
            {
                let mut expected = a.clone();
                expected.result = b.result.clone();
                let mut records = records;
                let record = records.next().ok_or(SessionError::InvalidState)?;
                if expected != *b
                    || records.next().is_some()
                    || b.result.as_ref() != Some(&record.reference)
                {
                    return Err(SessionError::InvalidState);
                }
                decode_session_proposal(b, &record.bytes)?;
                return Ok(());
            }
            _ => return Err(SessionError::InvalidState),
        }
        if records.count() != 0 {
            return Err(SessionError::InvalidState);
        }
        Ok(())
    }
}

pub trait SessionJournalPort {
    /// Owner-scoped lookup must not reveal a different owner's task existence.
    /// Neither read changes revision, resumes effects, or resets a budget.
    fn load(
        &self,
        owner: &OwnerBinding,
        session: &SessionId,
    ) -> Result<FencedSession, SessionError>;
    fn command_outcome(&self, key: &CommandKey) -> Result<CommandOutcome, SessionError>;
    /// Validate and atomically insert revision 1, immutable goal/owner/run and a
    /// globally owner-unique command outcome. Acknowledge only after durable commit.
    fn create(
        &self,
        command: &CommandId,
        initial: SessionCheckpoint,
    ) -> Result<FencedSession, SessionError>;
    /// Atomically compare revision/fence, refuse a duplicate owner command key,
    /// and persist next state, outcome, budget and any reservation together.
    /// Ambiguous commit returns OutcomeUnknown; inspect before another mutation.
    fn append(
        &self,
        owner: &OwnerBinding,
        transition: JournalAppend,
    ) -> Result<FencedSession, SessionError>;
}
