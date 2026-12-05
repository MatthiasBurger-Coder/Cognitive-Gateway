//! Durable authority coordinates for the connector effect phase.
use super::{
    scoped_snapshots::{CompleteScopedSnapshot, SnapshotBinding, SnapshotPhase},
    *,
};
use crate::{
    connector_proposals::{ProposalBatch, ProposalBatchBinding, ProposalError},
    connector_results::ConnectorResult,
    connectors::ConnectorEffect,
};
use gateway_domain::{ContentDigest, SourceId, SourceTimestamp};
use serde::{Deserialize, Serialize};

/// The model, Before and consent references are established while preparing
/// the batch. A claim revision marks the boundary from which restart must
/// conservatively assume that an external effect may have occurred.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEffectClaim {
    pub action: ActionBinding,
    pub proposal: RecordRef,
    pub batch: ProposalBatchBinding,
    pub resources: SessionResourceAmounts,
    #[serde(default, skip_serializing_if = "SessionResourceAmounts::is_zero")]
    pub readback_resources: SessionResourceAmounts,
    pub claim_revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readback: Option<SessionEffectReadback>,
    pub report: Option<SessionEffectReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<SessionEffectAfter>,
}

/// A validated provider acknowledgement is committed before the read is claimed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEffectReadback {
    pub effect_started_at_ms: u64,
    pub revision: Option<Revision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEffectAfter {
    pub record: RecordRef,
    pub binding: SnapshotBinding,
    pub snapshot_digest: ContentDigest,
    pub verified_at_ms: u64,
    pub effect_started_at_seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletedConnectorStep {
    pub before: PreparedBeforeRef,
    pub proposal: SessionProposalClaim,
    pub effect: SessionEffectClaim,
    pub consent: ConsentRecordRef,
}

impl CompletedConnectorStep {
    pub(crate) fn validate_history(
        &self,
        cp: &SessionCheckpoint,
        ordinal: usize,
    ) -> Result<(), SessionError> {
        let before = &self.before.binding.capture;
        let after = self
            .effect
            .after
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let after_binding = &after.binding.capture;
        let goal = cp.goal.as_connector().ok_or(SessionError::InvalidState)?;
        let ledger = cp
            .resource_ledger
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let report = self
            .effect
            .report
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        report.validate(&self.effect.batch)?;
        self.effect.validate_readback(cp)?;
        self.proposal.validate_reservation(cp, &before.step)?;
        if before.owner != cp.owner
            || before.session != cp.snapshot.session
            || before.run != cp.snapshot.run
            || &before.scope != goal.scope()
            || goal.steps().get(ordinal) != Some(&before.step)
            || before.step != after_binding.step
            || before.revision >= after_binding.revision
            || after_binding.revision >= cp.snapshot.revision
            || self.proposal.before != self.before.record
            || self.proposal.result.as_ref() != Some(&self.effect.proposal)
            || self.effect.action.owner != cp.owner
            || self.effect.action.session != cp.snapshot.session
            || self.effect.action.run != cp.snapshot.run
            || self.effect.action.artifact_basis != self.before.record
            || self.effect.action.dispatch != after_binding.dispatch
            || self.effect.claim_revision != Some(after_binding.revision)
            || self.effect.batch.invocation_id() != &self.proposal.invocation
            || self.before.binding.reservation.as_ref().is_none_or(|r| {
                ledger
                    .connector_reservations()
                    .nth(ordinal * 2)
                    .is_none_or(|saved| saved.binding() != before || saved.id() != &r.reservation)
            })
            || after.binding.reservation.as_ref().is_none_or(|r| {
                ledger
                    .connector_reservations()
                    .nth(ordinal * 2 + 1)
                    .is_none_or(|saved| {
                        saved.binding() != after_binding
                            || saved.id() != &r.reservation
                            || saved.amounts() != &self.effect.resources
                    })
            })
        {
            return Err(SessionError::InvalidState);
        }
        let (action, args) = self.effect.batch.action_references()?;
        if self.effect.action.action != action || self.effect.action.arguments != args {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(())
    }
}

pub fn decode_effect_after(
    claim: &SessionEffectClaim,
    before: &PreparedBeforeRef,
    bytes: &[u8],
) -> Result<CompleteScopedSnapshot, SessionError> {
    let after = claim.after.as_ref().ok_or(SessionError::InvalidState)?;
    if content_reference(after.record.id().as_str(), bytes)? != after.record {
        return Err(SessionError::InvalidInteraction);
    }
    let decoded = CompleteScopedSnapshot::decode_bound(
        bytes,
        &after.binding,
        &before.universe,
        &before.profile,
        after.verified_at_ms,
    )
    .map_err(|_| SessionError::InvalidInteraction)?;
    let [acquisition] = decoded.acquisitions() else {
        return Err(SessionError::InvalidInteraction);
    };
    let original = acquisition
        .observation
        .metadata
        .verifies
        .as_ref()
        .ok_or(SessionError::InvalidInteraction)?;
    let digest = connector_request_digest(original)?;
    if decoded.digest() != &after.snapshot_digest
        || claim.batch.ordered_requests() != [digest]
        || acquisition.observation.basis
            != crate::connectors::ConnectorObservationBasis::IndependentPostEffectRead
    {
        return Err(SessionError::InvalidInteraction);
    }
    Ok(decoded)
}

/// Typed, content-addressed transport results and the first failed ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEffectReport {
    pub returned: Vec<RecordedConnectorCall>,
    pub failure: Option<(usize, ProposalError)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedConnectorCall {
    pub request: ContentDigest,
    pub result: ContentDigest,
    pub source: SourceId,
    pub source_revision: Option<SourceTimestamp>,
    pub effect: ConnectorEffect,
    pub partial: bool,
}

impl SessionEffectReport {
    pub(crate) fn from_batch(
        batch: &ProposalBatch,
        expected: &ProposalBatchBinding,
    ) -> Result<Self, SessionError> {
        if &batch.invocation != expected.invocation_digest()
            || batch.all_calls_returned != batch.failure.is_none()
        {
            return Err(SessionError::InvalidInteraction);
        }
        let mut returned = Vec::with_capacity(batch.results.len());
        for (ordinal, item) in batch.results.iter().enumerate() {
            if ordinal != item.ordinal
                || ConnectorResult::validate_for_request(&item.request, &item.observation).is_err()
            {
                return Err(SessionError::InvalidInteraction);
            }
            returned.push(RecordedConnectorCall {
                request: connector_request_digest(&item.request)?,
                result: item.observation.content_digest.clone(),
                source: item.observation.source.clone(),
                source_revision: item.observation.source_revision.clone(),
                effect: item.observation.metadata.effect,
                partial: item.observation.metadata.partial,
            });
        }
        let report = Self {
            returned,
            failure: batch.failure.clone(),
        };
        report.validate(expected)?;
        Ok(report)
    }

    fn validate(&self, expected: &ProposalBatchBinding) -> Result<(), SessionError> {
        let requests = expected.ordered_requests();
        let returned = self.returned.len();
        if returned > requests.len()
            || self
                .failure
                .as_ref()
                .map_or(returned != requests.len(), |(ordinal, _)| {
                    *ordinal != returned || *ordinal >= requests.len()
                })
            || self
                .returned
                .iter()
                .zip(requests)
                .any(|(call, request)| &call.request != request)
        {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(())
    }

    pub fn acknowledgement(&self) -> Option<&RecordedConnectorCall> {
        match (self.returned.as_slice(), &self.failure) {
            ([call], None)
                if !call.partial
                    && call.effect == ConnectorEffect::Acknowledged
                    && call.source_revision.is_some() =>
            {
                Some(call)
            }
            _ => None,
        }
    }

    pub(crate) fn no_effect(&self) -> bool {
        self.returned.is_empty()
            && self.failure.as_ref().is_some_and(|(_, error)| match error {
                ProposalError::Connector(failure) => {
                    failure.effect == ConnectorEffect::NotDispatched
                }
                _ => true,
            })
    }
}

/// A fresh preparation pin returned by the native host before consent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedConnectorEffect {
    pub batch: ProposalBatchBinding,
    pub authority: RecordRef,
    pub resources: SessionResourceAmounts,
    pub readback_resources: SessionResourceAmounts,
}

impl SessionEffectClaim {
    /// Stable dispatch identity during preparation, approval and release.
    pub fn dispatch_id(checkpoint: &SessionCheckpoint) -> Result<DispatchId, SessionError> {
        if let Some(effect) = &checkpoint.effect_claim {
            return Ok(effect.action.dispatch.clone());
        }
        DispatchId::new(format!(
            "effect-{}-{}",
            checkpoint.snapshot.run.as_str(),
            checkpoint.snapshot.revision.next()?.value()
        ))
    }

    pub(crate) fn prepare(
        checkpoint: &SessionCheckpoint,
        prepared: PreparedConnectorEffect,
        now_ms: u64,
    ) -> Result<Self, SessionError> {
        let before = checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let proposal = checkpoint
            .model_proposal
            .as_ref()
            .and_then(|model| model.result.clone())
            .ok_or(SessionError::InvalidState)?;
        if now_ms >= checkpoint.budget.deadline_ms {
            return Err(SessionError::ExpiredInteraction);
        }
        let revision = checkpoint.snapshot.revision.next()?;
        let suffix = format!("{}-{}", checkpoint.snapshot.run.as_str(), revision.value());
        let (action, arguments) = prepared.batch.action_references()?;
        Ok(Self {
            action: ActionBinding {
                owner: checkpoint.owner.clone(),
                session: checkpoint.snapshot.session.clone(),
                run: checkpoint.snapshot.run.clone(),
                pending: PendingId::new(format!("effect-consent-{suffix}"))?,
                issued_revision: revision,
                dispatch: Self::dispatch_id(checkpoint)?,
                step: RecordId::new(before.binding.capture.step.as_str())?,
                action,
                arguments,
                artifact_basis: before.record.clone(),
                authority: prepared.authority,
                expires_at_ms: now_ms
                    .saturating_add(300_000)
                    .min(checkpoint.budget.deadline_ms),
            },
            proposal,
            batch: prepared.batch,
            resources: prepared.resources,
            readback_resources: prepared.readback_resources,
            claim_revision: None,
            readback: None,
            report: None,
            after: None,
        })
    }

    pub fn check_prepared(&self, prepared: PreparedConnectorEffect) -> Result<(), SessionError> {
        if self.batch != prepared.batch
            || self.action.authority != prepared.authority
            || self.resources != prepared.resources
            || self.readback_resources != prepared.readback_resources
        {
            return Err(SessionError::StaleRevision);
        }
        Ok(())
    }

    pub(crate) fn validate(&self, checkpoint: &SessionCheckpoint) -> Result<(), SessionError> {
        let snapshot = &checkpoint.snapshot;
        let before = checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let proposal = checkpoint
            .model_proposal
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let (action, arguments) = self.batch.action_references()?;
        self.resources.validate_readonly()?;
        self.readback_resources.validate_readonly()?;
        if self
            .resources
            .checked_sub(&self.readback_resources)?
            .connector_calls
            < self.batch.ordered_requests().len() as u64
        {
            return Err(SessionError::InvalidInteraction);
        }
        let dispatch_revision = self.validate_readback(checkpoint)?;
        let ledger = checkpoint
            .resource_ledger
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let reserved = ledger
            .connector_reservations()
            .next_back()
            .ok_or(SessionError::InvalidState)?;
        let history_reservations = checkpoint.completed_steps.len() * 2;
        let resources_bound = match self.claim_revision {
            Some(revision) => {
                ledger.connector_reservations().count() == history_reservations + 2
                    && reserved.binding().dispatch == self.action.dispatch
                    && reserved.binding().revision == revision
                    && reserved.binding().step == before.binding.capture.step
                    && reserved.amounts() == &self.resources
            }
            None => ledger.connector_reservations().count() == history_reservations + 1,
        };
        if self.action.owner != checkpoint.owner
            || self.action.session != snapshot.session
            || self.action.run != snapshot.run
            || self.action.step.as_str() != before.binding.capture.step.as_str()
            || self.action.artifact_basis != before.record
            || self.action.action != action
            || self.action.arguments != arguments
            || self.batch.invocation_id() != &proposal.invocation
            || proposal.result.as_ref() != Some(&self.proposal)
            || self.action.issued_revision <= proposal.revision
            || self.action.issued_revision > snapshot.revision
            || self.action.expires_at_ms == 0
            || self.action.expires_at_ms > checkpoint.budget.deadline_ms
            || self.action.dispatch == before.binding.capture.dispatch
            || snapshot.dispatch.as_ref() != Some(&self.action.dispatch)
            || !resources_bound
            || self.resources.connector_calls < self.batch.ordered_requests().len() as u64
        {
            return Err(SessionError::InvalidInteraction);
        }
        let grant_matches = checkpoint
            .accepted_consent
            .as_ref()
            .is_some_and(|grant| grant.binding() == &self.action);
        if checkpoint.accepted_consent.is_some() && !grant_matches {
            return Err(SessionError::InvalidInteraction);
        }
        if let Some(report) = &self.report {
            if self.claim_revision.is_none()
                || !matches!(
                    snapshot.state,
                    SessionState::Failed | SessionState::OutcomeUnknown | SessionState::Completed
                ) && !(snapshot.state == SessionState::Dispatching && self.readback.is_some())
                || (snapshot.state == SessionState::Failed && self.after.is_none())
                    != report.no_effect()
            {
                return Err(SessionError::InvalidState);
            }
            report.validate(&self.batch)?;
        }
        if let Some(after) = &self.after {
            if after.binding.phase != SnapshotPhase::After
                || after.binding.capture != *reserved.binding()
                || after
                    .binding
                    .reservation
                    .as_ref()
                    .is_none_or(|r| &r.reservation != reserved.id())
                || after.verified_at_ms == 0
                || after.verified_at_ms >= checkpoint.budget.deadline_ms
                || self.report.as_ref().is_none_or(|r| {
                    r.failure.is_some()
                        || !matches!(r.returned.as_slice(), [call] if !call.partial
                        && call.effect == ConnectorEffect::Acknowledged)
                })
                || !matches!(
                    snapshot.state,
                    SessionState::Completed | SessionState::Failed
                )
            {
                return Err(SessionError::InvalidInteraction);
            }
        }
        let approved_revision = self.action.issued_revision.next()?;
        let valid = match (self.claim_revision, snapshot.state) {
            (None, SessionState::PendingConsent) => {
                snapshot.dispatch_knowledge == DispatchKnowledge::Prepared
                    && matches!(&checkpoint.pending, Some(PendingInteraction::Consent(binding))
                        if binding.as_ref() == &self.action)
            }
            (None, SessionState::Runnable) => {
                snapshot.dispatch_knowledge == DispatchKnowledge::Prepared
                    && grant_matches
                    && snapshot.revision == approved_revision
            }
            (None, SessionState::Cancelled | SessionState::Failed) => {
                snapshot.dispatch_knowledge == DispatchKnowledge::Stopped
            }
            (Some(revision), SessionState::Dispatching) => {
                snapshot.dispatch_knowledge == DispatchKnowledge::Reserved
                    && grant_matches
                    && revision == approved_revision.next()?
                    && dispatch_revision == Some(snapshot.revision)
                    && checkpoint
                        .lease_until_ms
                        .is_some_and(|until| until <= self.action.expires_at_ms)
            }
            (
                Some(revision),
                SessionState::OutcomeUnknown | SessionState::Failed | SessionState::Completed,
            ) => {
                grant_matches
                    && revision == approved_revision.next()?
                    && revision < snapshot.revision
                    && (snapshot.state != SessionState::Failed || self.report.is_some())
                    && (snapshot.state != SessionState::Failed
                        || snapshot.dispatch_knowledge == DispatchKnowledge::Stopped)
                    && (snapshot.state != SessionState::Completed
                        || (self.after.is_some()
                            && snapshot.dispatch_knowledge == DispatchKnowledge::Verified))
            }
            _ => false,
        };
        if !valid {
            return Err(SessionError::InvalidState);
        }
        Ok(())
    }

    fn validate_readback(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<Option<Revision>, SessionError> {
        let Some(readback) = &self.readback else {
            return Ok(self.claim_revision);
        };
        let acknowledged = self
            .claim_revision
            .ok_or(SessionError::InvalidState)?
            .next()?;
        let read_revision = acknowledged.next()?;
        if self.readback_resources.is_zero()
            || self
                .report
                .as_ref()
                .and_then(SessionEffectReport::acknowledgement)
                .is_none()
            || readback.effect_started_at_ms == 0
            || readback.effect_started_at_ms >= self.action.expires_at_ms
            || checkpoint
                .lease_until_ms
                .is_some_and(|until| readback.effect_started_at_ms >= until)
            || readback
                .revision
                .is_some_and(|revision| revision != read_revision)
            || readback.revision.unwrap_or(acknowledged) > checkpoint.snapshot.revision
            || self.after.as_ref().is_some_and(|after| {
                readback.revision.is_none()
                    || after.effect_started_at_seconds
                        != (readback.effect_started_at_ms / 1000) as i64
            })
        {
            return Err(SessionError::InvalidState);
        }
        Ok(Some(readback.revision.unwrap_or(acknowledged)))
    }

    pub(crate) fn validate_transition(
        previous: &SessionCheckpoint,
        next: &SessionCheckpoint,
    ) -> Result<(), SessionError> {
        if previous.effect_claim.is_some()
            && previous.accepted_consent.is_some()
            && previous.accepted_consent != next.accepted_consent
            && next.completed_steps.len() == previous.completed_steps.len()
        {
            return Err(SessionError::InvalidInteraction);
        }
        match (&previous.effect_claim, &next.effect_claim) {
            (None, None) => Ok(()),
            (None, Some(effect))
                if previous.snapshot.state == SessionState::Runnable
                    && next.snapshot.state == SessionState::PendingConsent
                    && effect.claim_revision.is_none()
                    && effect.action.issued_revision == next.snapshot.revision
                    && previous.budget == next.budget =>
            {
                Ok(())
            }
            (Some(previous_claim), Some(next_claim)) if previous_claim == next_claim => Ok(()),
            (Some(previous_claim), None)
                if next.completed_steps.len() == previous.completed_steps.len() + 1
                    && previous.snapshot.state == SessionState::Dispatching
                    && next.snapshot.state == SessionState::Runnable =>
            {
                let completed = next
                    .completed_steps
                    .last()
                    .ok_or(SessionError::InvalidState)?;
                let mut expected = previous_claim.clone();
                expected.after = completed.effect.after.clone();
                if expected != completed.effect
                    || !previous_claim
                        .readback
                        .as_ref()
                        .is_some_and(|read| read.revision.is_some())
                    || previous.prepared_before.as_ref() != Some(&completed.before)
                    || previous.model_proposal.as_ref() != Some(&completed.proposal)
                    || previous
                        .accepted_consent
                        .as_ref()
                        .map(VerifiedConsent::record)
                        != Some(&completed.consent)
                {
                    return Err(SessionError::InvalidInteraction);
                }
                Ok(())
            }
            (Some(previous_claim), Some(next_claim))
                if previous.snapshot.state == SessionState::Dispatching
                    && next.snapshot.state == SessionState::Dispatching
                    && previous.budget == next.budget =>
            {
                let mut expected = previous_claim.clone();
                match (&previous_claim.readback, &next_claim.readback) {
                    (None, Some(readback))
                        if readback.revision.is_none()
                            && previous.lease_until_ms == next.lease_until_ms =>
                    {
                        expected.report = next_claim.report.clone();
                        expected.readback = Some(readback.clone());
                    }
                    (Some(before), Some(after))
                        if before.revision.is_none()
                            && after.revision == Some(next.snapshot.revision) =>
                    {
                        expected.readback.as_mut().unwrap().revision = after.revision;
                    }
                    _ => return Err(SessionError::InvalidState),
                }
                if &expected != next_claim {
                    return Err(SessionError::InvalidState);
                }
                Ok(())
            }
            (Some(previous_claim), Some(next_claim))
                if previous.snapshot.state == SessionState::Dispatching
                    && previous_claim
                        .readback
                        .as_ref()
                        .is_some_and(|r| r.revision.is_some())
                    && previous_claim.after.is_none()
                    && next_claim.after.is_some()
                    && previous.budget == next.budget =>
            {
                let mut expected = previous_claim.clone();
                expected.after = next_claim.after.clone();
                if &expected != next_claim {
                    return Err(SessionError::InvalidState);
                }
                Ok(())
            }
            (Some(previous_claim), Some(next_claim))
                if previous.snapshot.state == SessionState::Dispatching
                    && next.snapshot.state != SessionState::Dispatching
                    && previous_claim.report.is_none()
                    && next_claim.report.is_some()
                    && next_claim.after.is_none()
                    && previous.budget == next.budget =>
            {
                let mut expected = previous_claim.clone();
                expected.report = next_claim.report.clone();
                if &expected != next_claim {
                    return Err(SessionError::InvalidState);
                }
                Ok(())
            }
            (Some(previous_claim), Some(next_claim))
                if previous_claim.claim_revision.is_none()
                    && previous.snapshot.state == SessionState::Runnable
                    && next.snapshot.state == SessionState::Dispatching
                    && next_claim.claim_revision == Some(next.snapshot.revision)
                    && previous.budget.actions.checked_add(1) == Some(next.budget.actions)
                    && previous.budget.retries == next.budget.retries =>
            {
                let mut expected = previous_claim.clone();
                expected.claim_revision = next_claim.claim_revision;
                if &expected != next_claim {
                    return Err(SessionError::InvalidState);
                }
                Ok(())
            }
            _ => Err(SessionError::InvalidState),
        }
    }
}
