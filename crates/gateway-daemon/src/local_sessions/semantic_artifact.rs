//! The text route may start only an exact registered artifact session.
use super::*;
use gateway_application::{
    resolution_application::ResolvedPlan, resolution_composition::CompositionRules,
    resolution_snapshot::ResolutionSnapshotInput,
};
use gateway_domain::{ContentDigest, ReferenceId, SemanticTaskIR};

impl LocalCodexHost {
    pub(super) fn current_artifact_intent(
        &self,
        text: &str,
        validated: Option<(&SemanticTaskIR, &ContentDigest)>,
    ) -> Result<Intent, SessionError> {
        let canonical = self
            .canonical
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        let (snapshot, rules) = host_mapping::capture(
            &canonical.catalog,
            &canonical.documents(&self.resources).map_err(error)?,
        )
        .map_err(error)?;
        self.project_artifact(text, validated, &snapshot, &rules)
            .map(|pair| pair.0)
    }

    pub(super) fn project_artifact(
        &self,
        text: &str,
        validated: Option<(&SemanticTaskIR, &ContentDigest)>,
        snapshot: &ResolutionSnapshotInput,
        rules: &CompositionRules,
    ) -> Result<(Intent, ResolvedPlan), SessionError> {
        let unsupported = SessionError::UnsupportedCapability;
        let config = self.sessions.as_ref().ok_or(unsupported)?;
        let basis = config.basis.as_ref().ok_or(unsupported)?;
        let profile = self.text.as_ref().ok_or(unsupported)?;
        let canonical = self.canonical.as_ref().ok_or(unsupported)?;
        if config.connector_goal.is_some()
            || basis.scope != self.binding.canonical_scope
            || canonical.plan["id"] != basis.plan.id().as_str()
            || canonical.plan["revision"] != basis.plan.revision().as_str()
            || canonical.plan["digest"] != basis.plan.digest()
        {
            return Err(unsupported);
        }
        let (task, revision, capture) = profile.artifact_input(text, &basis.plan).map_err(error)?;
        if validated.is_some_and(|pair| pair != (&task, &revision))
            || config
                .semantic_clarification
                .as_ref()
                .is_some_and(|s| s.target != task.data().target)
        {
            return Err(SessionError::StaleRevision);
        }
        let documents = canonical.documents(&self.resources).map_err(error)?;
        let planning = host_mapping::planning_rules(documents[1].clone()).map_err(error)?;
        let mapping = SemanticArtifactV1 {
            task: &task,
            text,
            capture: &capture,
            revision: &revision,
            basis,
            execution: config.execution,
            consent_required: config.consent_required,
        };
        let (intent, resolved) = mapping.project(profile, snapshot, &planning, rules)?;
        if intent != config.intent
            || canonical.pinned_basis.as_ref() != Some(&resolved.report.basis)
        {
            return Err(SessionError::StaleRevision);
        }
        Ok((intent, resolved))
    }
}

pub(crate) struct StartFailure(pub &'static str);

impl From<SessionError> for StartFailure {
    fn from(error: SessionError) -> Self {
        Self(error.code())
    }
}

impl LocalApplication {
    pub(super) fn start_artifact(
        &self,
        text: &str,
        task: &SemanticTaskIR,
        revision: &ContentDigest,
        command: &ReferenceId,
        ctx: &RequestContext,
    ) -> Result<Value, StartFailure> {
        if !self.enabled {
            return Err(SessionError::UnsupportedCapability.into());
        }
        let mut host = self.host();
        let admitted = host.current()?;
        if admitted.text != self.text
            || admitted.binding.mapping_revision != self.binding.mapping_revision
        {
            return Err(SessionError::StaleRevision.into());
        }
        let config = admitted
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        let intent = admitted.current_artifact_intent(text, Some((task, revision)))?;
        let command = SessionCommand::Start {
            command: CommandId::new(command.as_str())?,
            intent,
            execution: config.execution,
        };
        host.semantic_enabled = config.semantic_clarification.is_some();
        let owner = host.owner()?;
        let coordinator =
            SessionCoordinator::new(host.access.selected_repository(&admitted)?, host);
        ctx.check().map_err(|e| StartFailure(e.code()))?;
        let result = coordinator.execute(&owner, command)?;
        Ok(json!({"id":result.session,"revision":result.revision,"state":result.state}))
    }
}
