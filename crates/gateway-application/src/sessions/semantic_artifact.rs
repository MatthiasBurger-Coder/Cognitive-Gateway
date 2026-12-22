//! V1 projection of a complete inspection into the existing artifact goal.
use super::*;
use crate::{
    PlanningCapabilitySnapshot,
    resolution::ResolutionOutcome,
    resolution_application::{DeclarativeResolutionApplication, ResolvedPlan},
    resolution_composition::CompositionRules,
    resolution_snapshot::ResolutionSnapshotInput,
    semantic_planning::*,
};
use gateway_domain::*;
use sha2::{Digest, Sha256};

/// Trusted inputs only. The caller must freshly authenticate the interpretation
/// capture and original text and compare the resulting Intent to registration.
pub struct SemanticArtifactV1<'a> {
    pub task: &'a SemanticTaskIR,
    pub text: &'a str,
    pub capture: &'a ContentDigest,
    pub revision: &'a ContentDigest,
    pub basis: &'a ArtifactGoalBasis,
    pub execution: RequestedExecution,
    pub consent_required: bool,
}

impl SemanticArtifactV1<'_> {
    /// Only this version's exact identity format requires reprojection.
    pub fn recognizes(intent: &Intent) -> bool {
        intent
            .id()
            .as_str()
            .strip_prefix("semantic-v1-")
            .is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    }

    pub fn project(
        &self,
        host: &impl SemanticPlanningHost,
        snapshot: &ResolutionSnapshotInput,
        planning: &SemanticPlanningRules,
        rules: &CompositionRules,
    ) -> Result<(Intent, ResolvedPlan), SessionError> {
        let data = self.task.data();
        let target = &data.target.reference;
        let projection = &self.basis.projection;
        let unsupported = SessionError::UnsupportedCapability;
        if snapshot.scope != self.basis.scope
            || target.scope != self.basis.scope
            || self.execution.mode != snapshot.operating_mode
            || self.execution.profile != snapshot.execution_profile
        {
            return Err(SessionError::ScopeDenied);
        }
        if !matches!(
            data.task_type,
            SemanticTaskType::Inspect | SemanticTaskType::Analyze
        ) || data.target.kind != TargetKind::Artifact
            || target.contract_version != SchemaVersion::V1
            || data.output_contract.schema.contract_version != SchemaVersion::V1
            || target.contract.as_str() != "cg.context-projection"
            || target.id.as_str() != projection.id().as_str()
            || target.revision.as_str() != projection.revision().as_str()
            || Some(target.digest.as_str()) != projection.digest().strip_prefix("sha256:")
            || data.output_contract.schema.id.as_str() != "ExecutionContextIR"
            || data.output_contract.schema.contract.as_str() != "cg.output-schema"
            || data.verification_contract.checks
                != [
                    SemanticVerificationCheck::OutputSchemaValid,
                    SemanticVerificationCheck::NoUnresolvedReference,
                ]
            || data.context_refs.len() != 1
            || !data.inputs.is_empty()
            || !data.observations.is_empty()
            || !data.history.is_empty()
            || !data.constraints.is_empty()
            || !data.policy_refs.is_empty()
            || !data.evidence_refs.is_empty()
            || !data.assumptions.is_empty()
            || data.process.is_some()
            || !data.capability_requirements.is_empty()
        {
            return Err(unsupported);
        }
        let desired = data.desired_state.clone().ok_or(unsupported)?;
        let capabilities = PlanningCapabilitySnapshot::new(
            snapshot.index.clone(),
            self.basis.plan.digest(),
            PlanningIrVersion::V1,
        )
        .map_err(|_| SessionError::InvalidInput)?;
        let handoff = plan_semantic_task(
            self.task,
            &snapshot.situation,
            host,
            snapshot.delta.id().clone(),
            &capabilities,
            planning,
        )
        .map_err(|_| SessionError::StaleRevision)?;
        let resolved = handoff
            .resolve(host, snapshot, rules)
            .map_err(|_| SessionError::StaleRevision)?;
        if resolved.report.outcome != ResolutionOutcome::Resolved
            || !handoff
                .plan()
                .steps()
                .iter()
                .any(|s| s.id() == &self.basis.step)
        {
            return Err(unsupported);
        }
        let app = DeclarativeResolutionApplication;
        let inspection = app
            .inspect_resolution(&resolved)
            .map_err(|_| SessionError::InvalidInput)?;
        if inspection.policy_inputs.is_empty()
            || inspection
                .policy_inputs
                .iter()
                .flat_map(|p| p.required_capabilities.values())
                .any(|cap| cap.class() != CapabilityClass::Inspect)
        {
            return Err(SessionError::AuthorityDenied);
        }
        // Persist the exact semantic and resolution binding in the ordinary
        // Intent identity. Reprojection on resume detects drift without a new store.
        let resolution = app
            .serialize_resolution(&resolved, Default::default())
            .map_err(|_| SessionError::InvalidInput)?;
        let bytes = serde_json::to_vec(&(
            "semantic-artifact/1.0",
            self.capture,
            self.revision,
            self.task,
            self.basis,
            self.execution,
            self.consent_required,
            resolution,
        ))
        .map_err(|_| SessionError::InvalidInput)?;
        let id = IntentId::new(format!("semantic-v1-{:x}", Sha256::digest(bytes)))
            .map_err(|_| SessionError::InvalidInput)?;
        let intent = Intent::new(id, desired).with_original_input(
            OriginalInput::inline(self.text).map_err(|_| SessionError::InvalidInput)?,
        );
        SupportedArtifactGoal::validate(intent.clone(), self.basis.clone())?;
        Ok((intent, resolved))
    }
}
