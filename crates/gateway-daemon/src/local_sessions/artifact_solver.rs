//! Explicit opt-in for the existing deterministic context artifact.
//! All effects still pass through the ordinary session coordinator.
use super::*;
use crate::{
    session_store::solver::Ticket,
    solver_profiles::{
        self, Limits, Origin,
        host::{Launch, Launcher, Runtime},
    },
};
use gateway_application::{
    cognitive_routing::{
        RouteAttemptOutcome, RouteAttemptReport, RouteHandoff, RoutingDisposition,
    },
    context_application::{CompiledStep, ContextApplicationError},
    invocation_qualification::solver::{Observation, Reason},
    model_invocation::PreparedModelInvocation,
    model_routing::{InvocationRouteRuntime, InvocationRoutingSnapshot, solver::ResultView},
};
use gateway_domain::{
    ContentDigest, ReferenceId, SchemaVersion, cognitive_routing::*, context_content_digest,
};

const HANDLER: &str = "context-artifact";
const UNIT: &str = "microcredits";
type Coordinator = SessionCoordinator<PostgresSessionStore, LocalSessionHost>;

pub(super) struct ArtifactLauncher(pub(super) Arc<LocalSessionAccess>);

fn limits(origin: Origin) -> Limits {
    Limits {
        origin,
        candidates: Default::default(),
        allow_external: false,
        spend_micros: 0,
        attempts: 1,
        timeout_seconds: 300,
    }
}

fn admission(access: &LocalSessionAccess) -> Result<(Origin, PostgresSessionStore), SessionError> {
    let host = access.current()?;
    let origin = host
        .sessions
        .as_ref()
        .and_then(|s| s.artifact_solver_origin)
        .ok_or(SessionError::UnsupportedCapability)?;
    Ok((origin, access.selected_repository(&host)?))
}

fn artifact_digest(step: &CompiledStep) -> Result<ContentDigest, SessionError> {
    Ok(context_content_digest(&canonical_artifact(step)?))
}

impl ArtifactLauncher {
    pub(super) fn continue_artifact(
        &self,
        coordinator: &Coordinator,
        session: &FencedSession,
        at: &Mutation,
        view: &ResultView,
        expected_origin: Origin,
    ) -> Result<(), SessionError> {
        let run = view.execution.as_ref().ok_or(SessionError::InvalidState)?;
        if run.routing.disposition != RoutingDisposition::Success
            || run.routing.attempts.len() != 1
            || run.routing.attempts[0].model.is_some()
        {
            return Err(SessionError::AuthorityDenied);
        }
        let compiled = coordinator.compile_routed_artifact(session)?;
        let digest = artifact_digest(&compiled)?;
        let proposal = run.routing.attempts[0].output_reference.as_ref();
        if proposal.map(ReferenceId::as_str) != Some(digest.as_str()) {
            return Err(SessionError::StaleRevision);
        }
        let (origin, store) = admission(&self.0)?;
        let snapshot =
            solver_profiles::read_snapshot(store.solver_store(), &limits(origin), None, true)?
                .map_err(|_| SessionError::AuthorityDenied)?
                .ok_or(SessionError::AuthorityDenied)?;
        if origin != expected_origin || snapshot.digest != view.profile.as_str() {
            return Err(SessionError::StaleRevision);
        }
        coordinator.execute(
            &session.checkpoint.owner,
            SessionCommand::Continue { at: at.clone() },
        )?;
        Ok(())
    }
}

impl Launcher for ArtifactLauncher {
    fn plan(&self, session: &FencedSession) -> Result<Launch, SessionError> {
        let (origin, store) = admission(&self.0)?;
        let host = LocalSessionHost {
            access: self.0.clone(),
            goal_runtime: observed_goal::ObservedGoalRuntime::new(self.0.clone()),
            semantic_enabled: false,
        };
        let coordinator = SessionCoordinator::new(store, host);
        let cp = &session.checkpoint;
        let basis = cp.goal.artifact_basis()?;
        let compiled = coordinator.compile_routed_artifact(session)?;
        let base = artifact_digest(&compiled)?;
        let reference = ReferenceId::new(base.as_str()).map_err(invalid_input)?;
        let output = compiled.output_contract().clone();
        let request = CognitiveRouteRequest {
            version: COGNITIVE_ROUTING_VERSION.into(),
            decision_reference: reference,
            task: TaskClass::Resolution,
            novelty: CognitiveLevel::Low,
            reasoning_depth: CognitiveLevel::Low,
            uncertainty: CognitiveLevel::Low,
            evidence_completeness: CognitiveLevel::High,
            input_contract: "cg.context-projection".into(),
            output_contract: output.clone(),
            deterministic_sufficient: true,
            reflex_applicable: false,
            max_privacy: PrivacyBoundary::OnDevice,
            hardware: [HardwareRequirement::Cpu].into(),
            cost_unit: UNIT.into(),
            max_cost: 0,
            max_latency_ms: 300_000,
            max_attempts: 1,
        };
        let candidate = RouteCandidate {
            id: HANDLER.into(),
            contract_version: COGNITIVE_ROUTING_VERSION.into(),
            kind: CognitiveRoute::Deterministic,
            model: None,
            procedure: None,
            qualified: true,
            available: true,
            tasks: [request.task].into(),
            max_novelty: request.novelty,
            max_reasoning_depth: request.reasoning_depth,
            max_uncertainty: request.uncertainty,
            min_evidence: request.evidence_completeness,
            input_contracts: [request.input_contract.clone()].into(),
            output_contracts: vec![output],
            privacy: request.max_privacy,
            hardware: HardwareRequirement::Cpu,
            cost: 0,
            latency_ms: 1000,
        };
        let snapshot = InvocationRoutingSnapshot {
            schema_version: SchemaVersion::V1,
            routes: ModelCapabilitySnapshot {
                version: COGNITIVE_ROUTING_VERSION.into(),
                configuration_digest: base.as_str().into(),
                cost_unit: UNIT.into(),
                candidates: vec![candidate],
            },
            bindings: Default::default(),
        };
        Ok(Launch {
            step: basis.step.clone(),
            worktree: context_content_digest(self.0.repository.as_bytes()),
            trace_expires_ms: cp.budget.deadline_ms,
            base: base.clone(),
            limits: limits(origin),
            registry: None,
            runtime: Box::new(ArtifactRuntime {
                coordinator,
                session: session.clone(),
                origin,
                base,
            }),
            request,
            snapshot,
        })
    }
}

struct ArtifactRuntime {
    coordinator: Coordinator,
    session: FencedSession,
    origin: Origin,
    base: ContentDigest,
}

impl Runtime for ArtifactRuntime {
    fn observe(&self, _: &RouteCandidate) -> Result<Observation, Reason> {
        Err(Reason::WrongRole)
    }

    fn now_seconds(&self) -> u64 {
        self.coordinator.host.now_ms().unwrap_or(u64::MAX) / 1000
    }

    fn registered(&self, candidate: &RouteCandidate) -> bool {
        candidate.id == HANDLER
            && candidate.kind == CognitiveRoute::Deterministic
            && candidate.model.is_none()
    }

    fn authorize(&self, candidate: &RouteCandidate, ticket: &Ticket) -> Result<(), SessionError> {
        let (origin, _) = admission(&self.coordinator.host.access)?;
        if !self.registered(candidate) || origin != self.origin || ticket.ordinal() != 1 {
            return Err(SessionError::AuthorityDenied);
        }
        if self.coordinator.host.now_ms()? >= ticket.deadline_ms {
            return Err(SessionError::LimitExceeded);
        }
        Ok(())
    }
}

impl InvocationRouteRuntime for ArtifactRuntime {
    fn prepare(
        &self,
        _: &CognitiveRouteRequest,
        candidate: &RouteCandidate,
    ) -> Result<CompiledStep, ContextApplicationError> {
        let compiled = self
            .coordinator
            .compile_routed_artifact(&self.session)
            .map_err(|_| ContextApplicationError::PolicyMismatch)?;
        if !self.registered(candidate) || artifact_digest(&compiled).as_ref() != Ok(&self.base) {
            return Err(ContextApplicationError::PolicyMismatch);
        }
        Ok(compiled)
    }

    fn attempt(
        &self,
        handoff: RouteHandoff<'_>,
        model: Option<&PreparedModelInvocation>,
    ) -> RouteAttemptReport {
        let started = std::time::Instant::now();
        let output_reference = artifact_digest(handoff.step)
            .ok()
            .filter(|digest| {
                model.is_none() && self.registered(handoff.candidate) && digest == &self.base
            })
            .and_then(|digest| ReferenceId::new(digest.as_str()).ok());
        RouteAttemptReport {
            model: None,
            outcome: if output_reference.is_some() {
                RouteAttemptOutcome::Success
            } else {
                RouteAttemptOutcome::Unavailable
            },
            output_reference,
            cost_unit: UNIT.into(),
            cost: 0,
            latency_ms: started.elapsed().as_millis().try_into().unwrap_or_default(),
        }
    }
}
