//! A coordinator-owned model attempt over an immutable, current Before record.
use super::{scoped_snapshots::CompleteScopedSnapshot, *};
use crate::output_verification::{VerifiedOutput, parse_output};
use gateway_domain::{
    ContentDigest, ReferenceId, invocation_resilience::InvocationRunLimits,
    output_verification::OutputProposalData,
};
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Pure host admission pins the model producer and its full single-attempt budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionProposalAdmission {
    pub profile_digest: ContentDigest,
    pub limits: InvocationRunLimits,
    /// Host-attested price ceiling in the immutable session ledger's unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_unit: Option<ReferenceId>,
}
impl SessionProposalAdmission {
    pub fn resource_amounts(&self) -> SessionResourceAmounts {
        let limits = &self.limits;
        SessionResourceAmounts {
            model_attempts: u64::from(limits.max_attempts),
            input_tokens: limits.run_input_tokens.min(limits.invocation_input_tokens),
            output_tokens: limits
                .run_output_tokens
                .min(limits.invocation_output_tokens),
            cost_microunits: limits.cost_microunits,
            output_bytes: limits.output_bytes,
            ..SessionResourceAmounts::default()
        }
    }

    pub(crate) fn validate(&self) -> Result<(), SessionError> {
        self.limits
            .validate()
            .map_err(|_| SessionError::InvalidInput)?;
        if self.limits.max_attempts != 1 || self.limits.output_bytes > 500_000 {
            return Err(SessionError::LimitExceeded);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionProposalClaim {
    pub invocation: ReferenceId,
    pub revision: Revision,
    pub before: RecordRef,
    pub admission: SessionProposalAdmission,
    pub result: Option<RecordRef>,
}
impl SessionProposalClaim {
    pub(crate) fn new(
        checkpoint: &SessionCheckpoint,
        admission: SessionProposalAdmission,
    ) -> Result<Self, SessionError> {
        admission.validate()?;
        let before = checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let revision = checkpoint.snapshot.revision.next()?;
        Ok(Self {
            invocation: invocation_identity(before, revision, &admission)?,
            revision,
            before: before.record.clone(),
            admission,
            result: None,
        })
    }

    pub(crate) fn reservation_dispatch(&self) -> Result<DispatchId, SessionError> {
        DispatchId::new(self.invocation.as_str().to_owned())
    }

    pub(crate) fn validate_reservation(
        &self,
        checkpoint: &SessionCheckpoint,
        step: &gateway_domain::PlanStepId,
    ) -> Result<(), SessionError> {
        self.admission.validate()?;
        let ledger = checkpoint
            .resource_ledger
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        // Legacy histories were admitted with no model allowance. They remain
        // inspectable and their existing effects remain fenced by the journal.
        if ledger.limits().amounts.model_attempts == 0 {
            return Ok(());
        }
        let dispatch = self.reservation_dispatch()?;
        if self.admission.cost_unit.as_ref() != Some(&ledger.limits().cost_unit)
            || !ledger.reservations().iter().any(|r| {
                let b = r.binding();
                b.dispatch == dispatch
                    && b.revision == self.revision
                    && &b.step == step
                    && r.amounts() == &self.admission.resource_amounts()
            })
        {
            return Err(SessionError::InvalidState);
        }
        Ok(())
    }

    pub(crate) fn validate(&self, checkpoint: &SessionCheckpoint) -> Result<(), SessionError> {
        self.admission.validate()?;
        let before = checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        self.validate_reservation(checkpoint, &before.binding.capture.step)?;
        if self.before != before.record
            || self.revision <= before.committed_revision
            || self.revision > checkpoint.snapshot.revision
            || self.invocation != invocation_identity(before, self.revision, &self.admission)?
            || (self.result.is_some() && self.revision == checkpoint.snapshot.revision)
            || !if checkpoint.effect_claim.is_some() {
                self.result.is_some()
            } else {
                match checkpoint.snapshot.state {
                    SessionState::Dispatching => {
                        self.result.is_none() && self.revision == checkpoint.snapshot.revision
                    }
                    SessionState::Runnable => self.result.is_some(),
                    SessionState::Failed | SessionState::Cancelled => true,
                    _ => false,
                }
            }
        {
            return Err(SessionError::InvalidState);
        }
        Ok(())
    }
}

fn invocation_identity(
    before: &PreparedBeforeRef,
    revision: Revision,
    admission: &SessionProposalAdmission,
) -> Result<ReferenceId, SessionError> {
    let bytes = serde_json::to_vec(&("cg.session-model-proposal/1.0", before, revision, admission))
        .map_err(|_| SessionError::InvalidInput)?;
    ReferenceId::new(format!(
        "proposal-{}",
        gateway_domain::context_content_digest(&bytes).as_str()
    ))
    .map_err(|_| SessionError::InvalidInput)
}

/// Host facet for one bounded model call. The owner, Before, revision, budget
/// and fence come from the coordinator's committed claim. Implementations must
/// validate the claim and definition pins immediately before transport and
/// independently verify the returned model output.
pub trait SessionProposalRuntimePort {
    fn admission(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<SessionProposalAdmission, SessionError>;
    fn generate(
        &self,
        claim: &FencedSession,
        before: &CompleteScopedSnapshot,
        deadline: Instant,
    ) -> Result<VerifiedOutput, SessionError>;
    /// Reconstruct and verify the retained output against current admission
    /// without invoking the model provider again.
    fn verify_retained(
        &self,
        claim: &FencedSession,
        before: &CompleteScopedSnapshot,
        output: &OutputProposalData,
    ) -> Result<(), SessionError>;

    /// Bind the verified data to a fresh installed native effect plan.
    /// Implementations must perform no effect or model call during preparation.
    fn prepare_effect(
        &self,
        current: &FencedSession,
        before: &CompleteScopedSnapshot,
        output: &OutputProposalData,
    ) -> Result<PreparedConnectorEffect, SessionError> {
        self.verify_retained(current, before, output)?;
        Err(SessionError::UnsupportedCapability)
    }

    /// Release the fenced claim through current connector admission.
    /// An error after the claim is conservatively treated as an unknown effect.
    fn release_effect(
        &self,
        _claim: &FencedSession,
        _before: &CompleteScopedSnapshot,
        _output: &OutputProposalData,
        _resources: &mut SessionPhaseResources,
    ) -> Result<crate::connector_proposals::ProposalBatch, SessionError> {
        Err(SessionError::UnsupportedCapability)
    }

    /// Reconstruct the exact acknowledged request from current authority and
    /// execute only its separately authorized, independently observed readback.
    fn capture_effect_after(
        &self,
        _claim: &FencedSession,
        _before: &CompleteScopedSnapshot,
        _output: &OutputProposalData,
        _resources: &mut SessionPhaseResources,
    ) -> Result<Option<(crate::connectors::ConnectorRequest, CompleteScopedSnapshot)>, SessionError>
    {
        Ok(None)
    }

    fn effect_goal_rules(
        &self,
        _checkpoint: &SessionCheckpoint,
    ) -> Result<crate::closed_loop::LoopRules, SessionError> {
        Err(SessionError::UnsupportedCapability)
    }
}

pub(crate) fn proposal_record(
    claim: &SessionProposalClaim,
    output: &VerifiedOutput,
) -> Result<RecordWrite, SessionError> {
    let data = output.output().data();
    if data.invocation.invocation_id != claim.invocation {
        return Err(SessionError::InvalidInteraction);
    }
    let bytes = serde_json::to_vec(data).map_err(|_| SessionError::InvalidInput)?;
    let record = content_reference(claim.invocation.as_str(), &bytes)?;
    let mut bound = claim.clone();
    bound.result = Some(record.clone());
    decode_session_proposal(&bound, &bytes)?;
    Ok(RecordWrite {
        reference: record,
        kind: RecordKind::ModelProposal,
        bytes,
    })
}

/// The stored payload remains proposal data. Consumers must reconstruct its
/// exact admitted IR and revalidate live authority before creating an effect.
pub fn decode_session_proposal(
    claim: &SessionProposalClaim,
    bytes: &[u8],
) -> Result<OutputProposalData, SessionError> {
    if bytes.len() as u64 > claim.admission.limits.output_bytes
        || claim.result.as_ref() != Some(&content_reference(claim.invocation.as_str(), bytes)?)
    {
        return Err(SessionError::InvalidInteraction);
    }
    let data = parse_output(bytes).map_err(|_| SessionError::InvalidInteraction)?;
    if data.data().invocation.invocation_id != claim.invocation {
        return Err(SessionError::InvalidInteraction);
    }
    Ok(data.data().clone())
}

pub fn load_session_proposal(
    repository: &impl SessionRepositoryPort,
    checkpoint: &SessionCheckpoint,
) -> Result<OutputProposalData, SessionError> {
    let claim = checkpoint
        .model_proposal
        .as_ref()
        .ok_or(SessionError::InvalidState)?;
    claim.validate(checkpoint)?;
    let record = claim.result.as_ref().ok_or(SessionError::InvalidState)?;
    if repository.record_kind(&checkpoint.owner, record)? != RecordKind::ModelProposal {
        return Err(SessionError::InvalidInteraction);
    }
    decode_session_proposal(claim, &repository.load_artifact(&checkpoint.owner, record)?)
}
