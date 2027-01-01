//! Launcher-owned current admission and v2 mapping. All lifecycle lives in application.
mod artifact_solver;
#[cfg(test)]
#[path = "local_sessions/before_inspection_tests.rs"]
mod before_inspection_tests;
#[cfg(test)]
#[path = "local_sessions/boundary_tests.rs"]
mod boundary_tests;
mod curation;
mod definition_json;
pub(crate) mod development_capture;
pub mod erasure;
mod experience;
pub mod feedback;
mod observed_goal;
mod semantic_artifact;
mod semantics;
mod trace;
use crate::{
    codex_workspace::{LocalCodexHost, LocalWorkspaceResolver},
    cognitive_store::CognitiveStore,
    declarative_cli::host_mapping,
    session_store::PostgresSessionStore,
};
use gateway_application::{
    codex::*, resolution_application::DeclarativeResolutionApplication, sessions::*,
};
use gateway_domain::{
    CapabilityClass, CapabilityDefinition, CapabilityId, Intent, PlanStepId, PolicyDefinition,
    PolicyId,
};
use gateway_policy::{
    Approval, PolicyAuthority, PolicyEngine, ProcessReadiness, StepFacts, StepPolicyInput,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
pub(crate) fn qualification_bin_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("CG_QUALIFICATION_BIN_DIR") {
        return PathBuf::from(path);
    }

    let test_exe = std::env::current_exe().expect("locate the native test executable");
    qualification_profile(&test_exe)
        .filter(|dir| dir.join(format!("cg-local{}", std::env::consts::EXE_SUFFIX)).is_file())
        .unwrap_or_else(|| {
            panic!(
                "cg-local not found for {}; build the gateway-daemon binaries or set CG_QUALIFICATION_BIN_DIR",
                test_exe.display()
            )
        })
        .to_path_buf()
}

// Limit discovery to the active Cargo profile. Never search arbitrary ancestors.
#[cfg(test)]
fn qualification_profile(executable: &std::path::Path) -> Option<&std::path::Path> {
    let dir = executable.parent()?;
    if dir.ends_with("deps") {
        return dir.parent();
    }
    let build = dir.parent()?.parent()?.parent()?;
    (dir.ends_with("out") && build.ends_with("build"))
        .then(|| build.parent())
        .flatten()
}

#[test]
fn qualification_profiles_support_both_cargo_layouts_and_reject_unrelated_paths() {
    use std::path::Path;
    let profile = Path::new("target/debug");
    for relative in ["deps/test", "build/gateway-daemon/hash/out/test"] {
        assert_eq!(
            qualification_profile(&profile.join(relative)),
            Some(profile)
        );
    }
    for relative in [
        "unknown/test",
        "tmp/gateway-daemon/hash/out/test",
        "build/pkg/hash/tmp/test",
    ] {
        assert!(qualification_profile(&profile.join(relative)).is_none());
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionAdmission {
    #[serde(default)]
    artifact_solver_origin: Option<crate::solver_profiles::Origin>,
    pub store_file: PathBuf,
    pub intent: Intent,
    #[serde(default)]
    pub basis: Option<ArtifactGoalBasis>,
    #[serde(default)]
    pub connector_goal: Option<ConnectorGoalAdmission>,
    #[serde(default)]
    pub resource_limits: Option<SessionResourceLimits>,
    #[serde(default)]
    semantic_clarification: Option<semantics::SemanticAdmission>,
    #[serde(default)]
    experience_review: Option<curation::Policy>,
    #[serde(default)]
    handoff: Option<crate::session_store::handoff::Plan>,
    experience_retention_seconds: Option<u32>,
    #[serde(default)]
    observed_goal_runtime: Option<observed_goal::definitions::ReadonlyRuntimeAdmission>,
    #[serde(default)]
    connector_step_runtimes:
        std::collections::BTreeMap<String, observed_goal::definitions::ReadonlyRuntimeAdmission>,
    pub execution: RequestedExecution,
    pub max_actions: u32,
    pub max_retries: u32,
    pub ttl_ms: u64,
    pub consent_required: bool,
    pub enabled: bool,
    pub issuers: Vec<PrincipalId>,
}

impl SessionAdmission {
    fn connector_runtime_for_step(
        &self,
        step: &str,
    ) -> Option<&observed_goal::definitions::ReadonlyRuntimeAdmission> {
        self.observed_goal_runtime
            .as_ref()
            .filter(|runtime| runtime.step == step)
            .or_else(|| {
                self.connector_step_runtimes
                    .get(step)
                    .filter(|runtime| runtime.step == step)
            })
    }
    fn connector_runtime(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<&observed_goal::definitions::ReadonlyRuntimeAdmission, SessionError> {
        let step = checkpoint
            .goal
            .as_connector()
            .ok_or(SessionError::UnsupportedCapability)?
            .steps()
            .get(checkpoint.completed_steps.len())
            .ok_or(SessionError::InvalidState)?;
        self.connector_runtime_for_step(step.as_str())
            .ok_or(SessionError::UnsupportedCapability)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConnectorGoalAdmission {
    plan: RecordRef,
    steps: Vec<String>,
    observations: Vec<ConnectorObservationAdmission>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectorObservationAdmission {
    condition: String,
    source: String,
    capability: String,
    operation_class: String,
}

fn registered_connector_goal(
    config: &SessionAdmission,
    scope: &gateway_domain::ContextScopeId,
) -> Result<SupportedConnectorGoal, SessionError> {
    let goal = config
        .connector_goal
        .as_ref()
        .ok_or(SessionError::UnsupportedCapability)?;
    let steps = goal
        .steps
        .iter()
        .map(|step| PlanStepId::new(step).map_err(invalid_input))
        .collect::<Result<Vec<_>, _>>()?;
    let observations = goal
        .observations
        .iter()
        .map(|mapping| {
            let class = match mapping.operation_class.as_str() {
                "read" => gateway_application::connectors::ConnectorOperationClass::Read,
                "search" => gateway_application::connectors::ConnectorOperationClass::Search,
                "inspect" => gateway_application::connectors::ConnectorOperationClass::Inspect,
                _ => return Err(SessionError::UnsupportedCapability),
            };
            ConditionObservationMapping::new(
                gateway_domain::ConditionId::new(&mapping.condition).map_err(invalid_input)?,
                gateway_domain::SourceId::new(&mapping.source).map_err(invalid_input)?,
                CapabilityId::new(&mapping.capability).map_err(invalid_input)?,
                class,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    SupportedConnectorGoal::from_host_registration(
        config.intent.clone(),
        scope.clone(),
        goal.plan.clone(),
        steps,
        observations,
    )
}
fn read(path: &str, limit: u64) -> Result<String, SessionError> {
    let file = crate::trusted_file::open(path.as_ref(), crate::trusted_file::Policy::Private)
        .map_err(|_| SessionError::Unavailable)?;
    let mut text = String::new();
    file.take(limit + 1)
        .read_to_string(&mut text)
        .map_err(invalid_input)?;
    if text.len() as u64 > limit {
        return Err(SessionError::LimitExceeded);
    }
    Ok(text)
}
// Do not forward parser or adapter details through the session boundary.
fn invalid_input<E>(_: E) -> SessionError {
    SessionError::InvalidInput
}
fn invalid_interaction<E>(_: E) -> SessionError {
    SessionError::InvalidInteraction
}

fn denied<E>(_: E) -> SessionError {
    SessionError::AuthorityDenied
}
fn error(e: FacadeError) -> SessionError {
    match e {
        FacadeError::ScopeDenied => SessionError::ScopeDenied,
        FacadeError::StaleRevision => SessionError::StaleRevision,
        FacadeError::UnsupportedCapability => SessionError::UnsupportedCapability,
        FacadeError::PolicyDenied | FacadeError::SensitivityDenied => SessionError::AuthorityDenied,
        _ => SessionError::InvalidInput,
    }
}
pub struct LocalApplication {
    facade: CodexFacade<LocalCodexHost>,
    binding: ScopeBinding,
    admission: String,
    cwd: String,
    repository: String,
    enabled: bool,
    text: Option<crate::natural_language::Admission>,
    solver: Option<Arc<dyn crate::solver_profiles::host::Launcher>>,
}
impl LocalApplication {
    pub(crate) fn new(
        facade: CodexFacade<LocalCodexHost>,
        binding: ScopeBinding,
        admission: &str,
        cwd: &str,
        repository: &str,
        enabled: bool,
        text: Option<crate::natural_language::Admission>,
    ) -> Self {
        Self {
            facade,
            binding,
            admission: admission.into(),
            cwd: cwd.into(),
            repository: repository.into(),
            enabled,
            text,
            solver: None,
        }
    }

    pub fn with_solver(
        mut self,
        launcher: Arc<dyn crate::solver_profiles::host::Launcher>,
    ) -> Self {
        self.solver = Some(launcher);
        self
    }

    fn current_text(&self, context: &RequestContext) -> Result<(), FacadeError> {
        context.check()?;
        let (binding, app) = crate::codex_workspace::admit_local(
            &self.admission,
            &self.cwd,
            &self.repository,
            &self.binding.session.session_id,
            &self.binding.session.principal,
            &self.binding.scope,
        )?;
        if binding.canonical_scope != self.binding.canonical_scope
            || binding.mapping_revision != self.binding.mapping_revision
            || app.text.as_ref() != self.text.as_ref()
        {
            return Err(FacadeError::ScopeDenied);
        }
        context.check()
    }

    /// One-shot Codex advisory only. No caller-supplied operation or start flag.
    pub fn prompt_interpretation(&self, text: &str, context: &RequestContext) -> Option<Value> {
        self.text.as_ref()?.describe(
            text,
            &self.binding,
            context,
            || self.current_text(context),
            |request| {
                self.execute_with_context(crate::natural_language::OPERATION, request, context)
            },
        )
    }

    /// Reproduce the advisory envelope without contacting the model service.
    pub fn verify_prompt_delivery(
        &self,
        text: &str,
        envelope: &Value,
        context: &RequestContext,
    ) -> bool {
        self.current_text(context).is_ok()
            && self.text.as_ref().is_some_and(|admission| {
                admission
                    .verify_delivery(text, envelope, &self.binding)
                    .is_some()
            })
            && self.current_text(context).is_ok()
    }

    fn host(&self) -> LocalSessionHost {
        let access = Arc::new(LocalSessionAccess {
            binding: self.binding.clone(),
            admission: self.admission.clone(),
            cwd: self.cwd.clone(),
            repository: self.repository.clone(),
            selected_store: Mutex::new(None),
        });
        LocalSessionHost {
            goal_runtime: observed_goal::ObservedGoalRuntime::new(Arc::clone(&access)),
            access,
            semantic_enabled: false,
        }
    }
    fn execute_v2(&self, operation: &str, request: &Value) -> Result<Value, &'static str> {
        let decoded = boundary::decode(operation, request)?;
        if request["scope"] != self.binding.scope {
            return Err("CG_SCOPE_DENIED");
        }
        if !self.enabled {
            return Err("CG_UNSUPPORTED_CAPABILITY");
        }
        let mut host = self.host();
        let admitted = host.current().map_err(SessionError::code)?;
        host.semantic_enabled = admitted
            .sessions
            .as_ref()
            .is_some_and(|session| session.semantic_clarification.is_some());
        let owner = host.owner().map_err(SessionError::code)?;
        let store = host
            .access
            .selected_repository(&admitted)
            .map_err(SessionError::code)?;
        let coordinator = SessionCoordinator::new(store.clone(), host);
        let snapshot = match decoded {
            boundary::Decoded::Solver(at, selection) => {
                let checkpoint = coordinator
                    .details(&owner, &at.session)
                    .map_err(SessionError::code)?;
                if checkpoint.execution != boundary::execution(request)? {
                    return Err("CG_INVALID_INPUT");
                }
                let session = store
                    .load(&owner, &at.session)
                    .map_err(SessionError::code)?;
                if session.checkpoint.snapshot != checkpoint.snapshot
                    || checkpoint.snapshot.revision != at.expected_revision
                {
                    return Err(SessionError::StaleRevision.code());
                }
                if checkpoint.snapshot.state != SessionState::Runnable {
                    return Err(SessionError::AuthorityDenied.code());
                }
                match store.command_outcome(&CommandKey {
                    owner: owner.clone(),
                    command: at.command.clone(),
                }) {
                    Ok(_) => return Err(SessionError::Duplicate.code()),
                    Err(SessionError::Unavailable) => {}
                    Err(error) => return Err(error.code()),
                }
                use crate::solver_profiles::host::Launcher;
                let local = artifact_solver::ArtifactLauncher(coordinator.host.access.clone());
                let launcher: &dyn Launcher = self.solver.as_deref().unwrap_or(&local);
                let plan = launcher.plan(&session).map_err(SessionError::code)?;
                let origin = plan.limits.origin;
                let view = plan
                    .run(&store, &session, selection)
                    .map_err(solver_error_code)?;
                if self.solver.is_none() && !view.selection.preview {
                    local
                        .continue_artifact(&coordinator, &session, &at, &view, origin)
                        .map_err(SessionError::code)?;
                }
                let current = coordinator
                    .details(&owner, &at.session)
                    .map_err(SessionError::code)?;
                return Ok(boundary::response_with_solver(
                    request,
                    current.snapshot.clone(),
                    &current,
                    Some(&view),
                ));
            }
            boundary::Decoded::Command(command) => {
                if let Some(at) = command.mutation() {
                    let existing = coordinator
                        .details(&owner, &at.session)
                        .map_err(SessionError::code)?;
                    if existing.execution != boundary::execution(request)? {
                        return Err("CG_INVALID_INPUT");
                    }
                }
                coordinator
                    .execute(&owner, command)
                    .map_err(SessionError::code)?
            }
            boundary::Decoded::Inspect(query) => {
                let snapshot = coordinator
                    .inspect(&owner, query)
                    .map_err(SessionError::code)?;
                if coordinator
                    .details(&owner, &snapshot.session)
                    .map_err(SessionError::code)?
                    .execution
                    != boundary::execution(request)?
                {
                    return Err("CG_INVALID_INPUT");
                }
                snapshot
            }
        };
        let checkpoint = coordinator
            .details(&owner, &snapshot.session)
            .map_err(SessionError::code)?;
        let mut current = checkpoint.snapshot.clone();
        current.command_outcome = snapshot.command_outcome;
        Ok(boundary::response(request, current, &checkpoint))
    }
    pub fn operator(
        &self,
        session: &SessionId,
        issuer: &PrincipalId,
        decision: &str,
        expected: Option<&PendingRef>,
    ) -> Result<Value, SessionError> {
        let mut host = self.host();
        let admitted = host.current()?;
        host.semantic_enabled = admitted
            .sessions
            .as_ref()
            .is_some_and(|session| session.semantic_clarification.is_some());
        let owner = host.owner()?;
        host.issuer(&owner, issuer)?;
        let repository = host.access.selected_repository(&admitted)?;
        if matches!(
            decision,
            "checkpoint-development" | "resume-development" | "forget-development"
        ) {
            if expected.is_some() || issuer != &owner.principal {
                return Err(SessionError::AuthorityDenied);
            }
            let plan = admitted
                .sessions
                .and_then(|s| s.handoff)
                .ok_or(SessionError::AuthorityDenied)?;
            let result =
                repository.handoff(&owner, session, decision, &host.access.repository, &plan)?;
            host.issuer(&owner, issuer)?;
            let current = host.current()?;
            host.access.selected_repository(&current)?;
            if current.sessions.and_then(|s| s.handoff).as_ref() != Some(&plan)
                || !security::credential_free(&result)
            {
                return Err(SessionError::AuthorityDenied);
            }
            return Ok(result);
        }
        if matches!(
            decision,
            "inspect-before"
                | "inspect-model-proposal"
                | "inspect-connector-effect"
                | "inspect-trace"
        ) {
            let current = repository.load(&owner, session)?;
            let checkpoint = &current.checkpoint;
            let result = if decision == "inspect-trace" {
                trace::project(checkpoint)
            } else if decision == "inspect-connector-effect" {
                let effect = checkpoint
                    .effect_claim
                    .as_ref()
                    .ok_or(SessionError::Unavailable)?;
                json!({"contract":"cg.session-connector-effect-inspection","contract_version":"1.0",
                    "historical":true,"state":checkpoint.snapshot.state,"effect":effect})
            } else if decision == "inspect-model-proposal" {
                let output = load_session_proposal(&repository, checkpoint)?;
                json!({"contract":"cg.session-model-proposal-inspection","contract_version":"1.0",
                    "historical":true,"proposal":checkpoint.model_proposal,"output":output})
            } else {
                let reference = checkpoint
                    .prepared_before
                    .as_ref()
                    .ok_or(SessionError::Unavailable)?;
                let historical = load_prepared_before_historical(&repository, checkpoint)?;
                let snapshot: Value =
                    serde_json::from_slice(&historical.encode().map_err(invalid_input)?)
                        .map_err(invalid_input)?;
                json!({"contract":"cg.complete-before-inspection","contract_version":"1.0",
                    "historical":true,"before":reference,"snapshot":snapshot})
            };
            let frame = json!({"schema_version":"2.0","status":"ok","result":&result});
            if !security::credential_free(&frame) {
                return Err(SessionError::AuthorityDenied);
            }
            if serde_json::to_vec(&frame).map_err(invalid_input)?.len()
                >= crate::local_mcp::MAX_FRAME_BYTES
            {
                return Err(SessionError::LimitExceeded);
            }
            host.issuer(&owner, issuer)?;
            host.access.selected_repository(&host.current()?)?;
            return Ok(result);
        }
        if decision == "recover" {
            let c = SessionCoordinator::new(repository, host);
            return Ok(json!({"session":c.recover(&owner,session)?}));
        }
        if matches!(
            decision,
            "inspect-experience" | "list-experience" | "curate-experience"
        ) {
            if expected.is_some() {
                return Err(SessionError::InvalidInteraction);
            }
            let result = curation::operate(&host, &repository, &owner, session, decision)?;
            host.issuer(&owner, issuer)?;
            if !security::credential_free(&result) {
                return Err(SessionError::AuthorityDenied);
            }
            if serde_json::to_vec(&result).map_err(invalid_input)?.len()
                >= crate::local_mcp::MAX_FRAME_BYTES
            {
                return Err(SessionError::LimitExceeded);
            }
            return Ok(result);
        }
        if decision == "record-experience" {
            if expected.is_some() {
                return Err(SessionError::InvalidInteraction);
            }
            return experience::record(&host, &repository, &owner, session, issuer, false)
                .map(|result| result.0);
        }
        let reference =
            repository.issue(&owner, session, issuer, decision, host.now_ms()?, expected)?;
        Ok(json!({"reference":reference}))
    }
}
impl CodexApplicationPort for LocalApplication {
    fn text_enabled(&self) -> bool {
        self.text.is_some()
    }
    fn session_v2_enabled(&self) -> bool {
        self.enabled
    }
    fn execute(&self, operation: &str, request: &Value) -> Value {
        if operation == crate::natural_language::OPERATION {
            return contracts::failure("CG_INVALID_INPUT");
        }
        if request["schema_version"] == "2.0" {
            self.execute_v2(operation, request)
                .unwrap_or_else(boundary::failure)
        } else {
            self.facade.execute(operation, request)
        }
    }
    fn execute_with_context(
        &self,
        operation: &str,
        request: &Value,
        context: &RequestContext,
    ) -> Value {
        if operation == crate::natural_language::OPERATION {
            let Some(profile) = &self.text else {
                return contracts::failure("CG_UNSUPPORTED_CAPABILITY");
            };
            let current = || self.current_text(context);
            return profile
                .submit(
                    request,
                    &self.binding,
                    context,
                    |text, task, revision, command| {
                        self.start_artifact(text, task, revision, command, context)
                            .map_err(|e| e.0)
                    },
                    current,
                )
                .unwrap_or_else(|e| contracts::failure(e.code()));
        }
        if request["schema_version"] != "2.0" {
            return self
                .facade
                .execute_with_context(operation, request, context);
        }
        if let Err(e) = context.check() {
            return boundary::failure(e.code());
        }
        // A transport timeout/EOF stops waiting; it never issues SessionCommand::Cancel.
        self.execute(operation, request)
    }
    fn read_session_result(
        &self,
        uri: &str,
        context: Option<&RequestContext>,
    ) -> Result<Value, FacadeError> {
        if let Some(context) = context {
            context.check()?;
        }
        let parts: Vec<_> = uri.splitn(13, '/').collect();
        let [
            "cg:",
            "",
            "workspaces",
            workspace,
            "projects",
            project,
            "bindings",
            binding,
            "sessions",
            id,
            "result",
            "1.0",
        ] = parts.as_slice()
        else {
            return Err(FacadeError::ScopeDenied);
        };
        let scope = &self.binding.scope;
        if !self.enabled
            || scope["workspace_id"] != *workspace
            || scope["project_id"] != *project
            || scope["binding_id"] != *binding
        {
            return Err(FacadeError::ScopeDenied);
        }
        let id = SessionId::new(*id).map_err(|_| FacadeError::ScopeDenied)?;
        let host = self.host();
        let admitted = host.current().map_err(|_| FacadeError::ScopeDenied)?;
        let owner = host.owner().map_err(|_| FacadeError::ScopeDenied)?;
        let repository = host
            .access
            .selected_repository(&admitted)
            .map_err(|_| FacadeError::ScopeDenied)?;
        let checkpoint = SessionCoordinator::new(repository, host)
            .details(&owner, &id)
            .map_err(|_| FacadeError::ScopeDenied)?;
        let document = serde_json::to_value(result::project(&checkpoint))
            .map_err(|_| FacadeError::Internal)?;
        security::credential_free(&document)
            .then_some(document)
            .ok_or(FacadeError::SensitivityDenied)
    }
    fn read_resource(
        &self,
        scope: &Value,
        id: &str,
        revision: &str,
        digest: &str,
    ) -> Result<Value, FacadeError> {
        if let Ok(resource) = self.facade.read_resource(scope, id, revision, digest) {
            return Ok(resource);
        }
        if !self.enabled || scope != &self.binding.scope {
            return Err(FacadeError::ScopeDenied);
        }
        let host = self.host();
        let admitted = host.current().map_err(|_| FacadeError::ScopeDenied)?;
        let owner = host.owner().map_err(|_| FacadeError::ScopeDenied)?;
        let reference = evidence_reference(id, revision, digest)?;
        let repository = host
            .access
            .selected_repository(&admitted)
            .map_err(reference_unavailable)?;
        if repository
            .record_kind(&owner, &reference)
            .map_err(reference_unavailable)?
            != RecordKind::Evidence
        {
            return Err(FacadeError::SensitivityDenied);
        }
        let bytes = repository
            .load_artifact(&owner, &reference)
            .map_err(reference_unavailable)?;
        let document: Value = serde_json::from_slice(&bytes).map_err(|_| FacadeError::Internal)?;
        let resource = json!({"schema_version":"2.0","scope":scope,"reference":reference,"contract":"cg.evidence","contract_version":"2.0","document":document});
        if !security::credential_free(&resource)
            || !contracts::valid(
                &resource,
                &boundary::artifact("resource.schema.json").unwrap(),
                &boundary::artifact("common.schema.json").unwrap(),
            )
        {
            return Err(FacadeError::SensitivityDenied);
        }
        Ok(resource)
    }
    fn read_with_context(
        &self,
        scope: &Value,
        id: &str,
        revision: &str,
        digest: &str,
        context: &RequestContext,
    ) -> Result<Value, FacadeError> {
        context.check()?;
        self.read_resource(scope, id, revision, digest)
    }
}
struct LocalSessionHost {
    semantic_enabled: bool,
    access: Arc<LocalSessionAccess>,
    goal_runtime: observed_goal::ObservedGoalRuntime,
}
impl LocalSessionHost {
    fn current(&self) -> Result<LocalCodexHost, SessionError> {
        self.access.current()
    }
    fn owner(&self) -> Result<OwnerBinding, SessionError> {
        self.access.owner()
    }
}
/// One shared definition of current launcher identity for the session host and
/// its connector adapters. Each access resolves fresh admission.
struct LocalSessionAccess {
    binding: ScopeBinding,
    admission: String,
    cwd: String,
    repository: String,
    selected_store: Mutex<Option<SelectedSessionStore>>,
}
struct SelectedSessionStore {
    path: PathBuf,
    connection: String,
    scope: gateway_domain::ContextScopeId,
    repository: PostgresSessionStore,
}
impl LocalSessionAccess {
    /// Pin the selected database for this command. The shared repository checks
    /// the current committed row for every read. A selector change fails closed.
    fn selected_repository(
        &self,
        host: &LocalCodexHost,
    ) -> Result<PostgresSessionStore, SessionError> {
        let config = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        if !config.store_file.is_absolute() {
            return Err(SessionError::InvalidInput);
        }
        if host.binding.canonical_scope != self.binding.canonical_scope {
            return Err(SessionError::ScopeDenied);
        }
        let connection = read(
            config
                .store_file
                .to_str()
                .ok_or(SessionError::InvalidInput)?,
            4096,
        )?;
        let connection = connection.trim();
        if connection.is_empty() {
            return Err(SessionError::StorageUnavailable);
        }
        let mut slot = self
            .selected_store
            .lock()
            .map_err(|_| SessionError::StorageUnavailable)?;
        if let Some(selected) = slot.as_ref() {
            if selected.path != config.store_file
                || selected.connection != connection
                || selected.scope != host.binding.canonical_scope
            {
                return Err(SessionError::StaleRevision);
            }
            return Ok(selected.repository.clone());
        }
        let repository = PostgresSessionStore::new(CognitiveStore::connect(
            connection,
            host.binding.canonical_scope.clone(),
        )?)?;
        *slot = Some(SelectedSessionStore {
            path: config.store_file.clone(),
            connection: connection.to_owned(),
            scope: host.binding.canonical_scope.clone(),
            repository: repository.clone(),
        });
        Ok(repository)
    }
    fn current(&self) -> Result<LocalCodexHost, SessionError> {
        let definition = read(&self.admission, 1_048_575)?;
        definition_json::parse(&definition)?;
        let resolver = LocalWorkspaceResolver::from_json(&definition).map_err(error)?;
        let binding = resolver
            .resolve(&WorkspaceReference {
                working_directory: self.cwd.clone(),
                repository: self.repository.clone(),
            })
            .map_err(error)?;
        if binding.scope != self.binding.scope
            || binding.canonical_scope != self.binding.canonical_scope
            || binding.session.principal != self.binding.session.principal
            || binding.session.session_id != self.binding.session.session_id
        {
            return Err(SessionError::ScopeDenied);
        }
        let host = resolver.host(&binding).map_err(error)?;
        if !host.sessions.as_ref().is_some_and(|s| s.enabled) {
            return Err(SessionError::AuthorityDenied);
        }
        Ok(host)
    }
    fn owner(&self) -> Result<OwnerBinding, SessionError> {
        binding_owner(&self.binding)
    }
}
fn binding_owner(binding: &ScopeBinding) -> Result<OwnerBinding, SessionError> {
    let scope = &binding.scope;
    let token = |k: &str| scope[k].as_str().ok_or(SessionError::ScopeDenied);
    Ok(OwnerBinding {
        principal: PrincipalId::new(&binding.session.principal)?,
        workspace: WorkspaceId::new(token("workspace_id")?)?,
        project: ProjectId::new(token("project_id")?)?,
        binding: BindingId::new(token("binding_id")?)?,
        client_owner: ClientOwnerId::new(&binding.session.session_id)?,
    })
}
impl InteractionAuthorityPort for LocalSessionHost {
    fn load_consent(
        &self,
        owner: &OwnerBinding,
        reference: &ConsentRecordRef,
    ) -> Result<ConsentStatus, SessionError> {
        if owner != &self.owner()? {
            return Err(SessionError::ScopeDenied);
        }
        let host = self.current()?;
        let status = self
            .access
            .selected_repository(&host)?
            .consent(owner, reference)?;
        if let ConsentStatus::Granted(grant) = &status {
            self.issuer(owner, grant.issuer())?;
        }
        Ok(status)
    }
    fn live_status(&self, grant: &VerifiedConsent) -> Result<ConsentStatus, SessionError> {
        self.load_consent(&grant.binding().owner, grant.record())
    }
}
impl StructuredSessionHost for LocalSessionHost {
    fn goal_observation_runtime(&self) -> Option<&dyn ReadonlyGoalObservationRuntimePort> {
        Some(&self.goal_runtime)
    }
    fn proposal_runtime(&self) -> Option<&dyn SessionProposalRuntimePort> {
        Some(&self.goal_runtime)
    }
    fn semantic_runtime(&self) -> Option<&dyn SemanticClarificationPort> {
        self.semantic_enabled.then_some(self)
    }
    fn register_goal(
        &self,
        owner: &OwnerBinding,
        intent: Intent,
        execution: RequestedExecution,
    ) -> Result<(SupportedSessionGoal, SessionBudget), SessionError> {
        self.disclose(owner, &SessionId::new("start")?)?;
        let host = self.current()?;
        let config = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        match (
            &config.basis,
            &config.connector_goal,
            &config.observed_goal_runtime,
        ) {
            (Some(_), None, None) => self
                .register(owner, intent, execution)
                .map(|(goal, budget)| (goal.into(), budget)),
            (None, Some(_), Some(runtime)) => {
                if SemanticArtifactV1::recognizes(&intent)
                    || config.intent != intent
                    || config.execution != execution
                {
                    return Err(SessionError::UnsupportedCapability);
                }
                if config.ttl_ms == 0 || config.ttl_ms > 86_400_000 {
                    return Err(SessionError::LimitExceeded);
                }
                config
                    .resource_limits
                    .as_ref()
                    .ok_or(SessionError::UnsupportedCapability)?
                    .validate()?;
                let goal = registered_connector_goal(config, &host.binding.canonical_scope)?;
                if goal
                    .steps()
                    .first()
                    .is_none_or(|step| step.as_str() != runtime.step)
                {
                    return Err(SessionError::InvalidInput);
                }
                runtime.capture(&host, &goal, execution)?;
                if !runtime.effect_inventory.is_empty() {
                    if config.connector_step_runtimes.len() + 1 != goal.steps().len()
                        || (goal.steps().len() > 1 && !runtime.effect_after)
                    {
                        return Err(SessionError::UnsupportedCapability);
                    }
                    for step in &goal.steps()[1..] {
                        let subsequent = config
                            .connector_runtime_for_step(step.as_str())
                            .ok_or(SessionError::UnsupportedCapability)?;
                        if subsequent.effect_inventory.is_empty() || !subsequent.effect_after {
                            return Err(SessionError::UnsupportedCapability);
                        }
                        subsequent.capture(&host, &goal, execution)?;
                    }
                }
                let budget = SessionBudget {
                    actions: 0,
                    retries: 0,
                    max_actions: config.max_actions,
                    max_retries: config.max_retries,
                    deadline_ms: self
                        .now_ms()?
                        .checked_add(config.ttl_ms)
                        .ok_or(SessionError::LimitExceeded)?,
                };
                budget.validate()?;
                Ok((SupportedSessionGoal::connector(goal), budget))
            }
            _ => Err(SessionError::InvalidInput),
        }
    }
    fn now_ms(&self) -> Result<u64, SessionError> {
        u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| SessionError::Unavailable)?
                .as_millis(),
        )
        .map_err(|_| SessionError::LimitExceeded)
    }
    fn disclose(&self, owner: &OwnerBinding, _: &SessionId) -> Result<(), SessionError> {
        if owner != &self.owner()? {
            return Err(SessionError::ScopeDenied);
        }
        self.current()?;
        Ok(())
    }
    fn issuer(&self, owner: &OwnerBinding, issuer: &PrincipalId) -> Result<(), SessionError> {
        self.disclose(owner, &SessionId::new("operator")?)?;
        if issuer != &owner.principal {
            return Err(SessionError::AuthorityDenied);
        }
        let host = self.current()?;
        if host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?
            .issuers
            .contains(issuer)
        {
            Ok(())
        } else {
            Err(SessionError::AuthorityDenied)
        }
    }
    fn register(
        &self,
        owner: &OwnerBinding,
        intent: Intent,
        execution: RequestedExecution,
    ) -> Result<(SupportedArtifactGoal, SessionBudget), SessionError> {
        self.disclose(owner, &SessionId::new("start")?)?;
        let host = self.current()?;
        let config = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        if intent != config.intent || execution != config.execution {
            return Err(SessionError::UnsupportedCapability);
        }
        if config.ttl_ms == 0 || config.ttl_ms > 86_400_000 {
            return Err(SessionError::LimitExceeded);
        }
        let goal = SupportedArtifactGoal::validate(
            intent,
            config
                .basis
                .clone()
                .ok_or(SessionError::UnsupportedCapability)?,
        )?;
        let budget = SessionBudget {
            actions: 0,
            retries: 0,
            max_actions: config.max_actions,
            max_retries: config.max_retries,
            deadline_ms: self
                .now_ms()?
                .checked_add(config.ttl_ms)
                .ok_or(SessionError::LimitExceeded)?,
        };
        budget.validate()?;
        Ok((goal, budget))
    }
    fn prepare(&self, checkpoint: &SessionCheckpoint) -> Result<PreparedTask, SessionError> {
        self.disclose(&checkpoint.owner, &checkpoint.snapshot.session)?;
        let host = self.current()?;
        let config = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        let basis = config
            .basis
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        if basis != checkpoint.goal.artifact_basis()?
            || config.intent != *checkpoint.goal.intent()
            || config.execution != checkpoint.execution
        {
            return Err(SessionError::StaleRevision);
        }
        let canonical = host
            .canonical
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        let record = |reference: &RecordRef, contract: &str| -> Result<&Value, SessionError> {
            host.resources
                .iter()
                .find(|r| {
                    r["reference"]["id"] == reference.id().as_str()
                        && r["reference"]["revision"] == reference.revision().as_str()
                        && r["reference"]["digest"] == reference.digest()
                        && r["reference"]["contract"] == contract
                        && r["reference"]["contract_version"] == "1.0"
                })
                .filter(|r| {
                    !r["provenance"]
                        .as_array()
                        .is_none_or(|p| p.iter().any(|p| p["sensitivity"] == "SECRET"))
                })
                .map(|r| &r["document"])
                .ok_or(SessionError::Unavailable)
        };
        if canonical.plan["id"] != basis.plan.id().as_str()
            || canonical.plan["revision"] != basis.plan.revision().as_str()
            || canonical.plan["digest"] != basis.plan.digest()
        {
            return Err(SessionError::StaleRevision);
        }
        let (snapshot, rules) = host_mapping::capture(
            &canonical.catalog,
            &canonical.documents(&host.resources).map_err(error)?,
        )
        .map_err(error)?;
        if snapshot.scope != basis.scope
            || snapshot.scope != host.binding.canonical_scope
            || snapshot.operating_mode != checkpoint.execution.mode
            || snapshot.execution_profile != checkpoint.execution.profile
        {
            return Err(SessionError::ScopeDenied);
        }
        let resolved = if SemanticArtifactV1::recognizes(&config.intent) {
            let Some(gateway_domain::OriginalInput::Inline(text)) = config.intent.original_input()
            else {
                return Err(SessionError::InvalidInput);
            };
            host.project_artifact(text.as_str(), None, &snapshot, &rules)?
                .1
        } else {
            DeclarativeResolutionApplication
                .resolve_plan(&snapshot, &rules)
                .map_err(invalid_input)?
        };
        let mut projection = record(&basis.projection, "cg.context-projection")?.clone();
        let mut fragments = Vec::new();
        for source in &basis.sources {
            let fragment = record(source, "cg.context-fragment")?.clone();
            if fragment["id"] != source.id().as_str() {
                return Err(SessionError::InvalidInput);
            }
            fragments.push(fragment);
        }
        if !basis.sources.is_empty() {
            projection["fragments"] = json!(fragments);
            projection["selected"] = json!(
                checkpoint
                    .selected_source
                    .as_ref()
                    .map(|s| vec![s.id().as_str()])
                    .unwrap_or_default()
            );
        }
        let input =
            host_mapping::compile(resolved, canonical.policy.clone(), projection).map_err(error)?;
        if input.projection.mapping.step != basis.step {
            return Err(SessionError::StaleRevision);
        }
        let id = CapabilityId::new("context.artifact.persist").map_err(invalid_input)?;
        let capability = CapabilityDefinition::new(
            id.clone(),
            if config.consent_required {
                CapabilityClass::Mutate
            } else {
                CapabilityClass::Inspect
            },
        );
        let authority = PolicyAuthority {
            policies: vec![
                PolicyDefinition::new(
                    PolicyId::new("local-artifact-policy").map_err(invalid_input)?,
                    "Trusted artifact persistence policy",
                    [id.clone()],
                )
                .map_err(invalid_input)?,
            ],
            capabilities: [(id.clone(), capability.clone())].into(),
            ..Default::default()
        };
        let facts = StepFacts {
            authorizations: [(id.clone(), Approval::Granted)].into(),
            prerequisites_satisfied: true,
            ..Default::default()
        };
        let empty = std::collections::BTreeSet::new();
        let capabilities = [(id, capability)].into();
        let step = PlanStepId::new("artifact-persist").map_err(invalid_input)?;
        let action_policy = PolicyEngine::evaluate(
            &authority,
            &StepPolicyInput {
                step: &step,
                capabilities: &capabilities,
                operating_mode: checkpoint.execution.mode,
                execution_profile: checkpoint.execution.profile,
                process: ProcessReadiness::NotApplicable,
                resolved: true,
                has_prerequisites: false,
                constraints: &empty,
                preconditions: &empty,
                facts: &facts,
            },
        );
        let authority_bytes=serde_json::to_vec(&json!({"policy":canonical.policy,"resolution":DeclarativeResolutionApplication.serialize_resolution(&input.resolved,Default::default()).map_err(|_|SessionError::InvalidInput)?,"artifact_policy":action_policy})).map_err(|_|SessionError::InvalidInput)?;
        Ok(PreparedTask {
            input,
            authority: content_reference("current-authority", &authority_bytes)?,
            action_policy,
        })
    }
}

fn reference_unavailable<E>(_: E) -> FacadeError {
    FacadeError::ReferenceUnavailable
}

fn evidence_reference(id: &str, revision: &str, digest: &str) -> Result<RecordRef, FacadeError> {
    RecordRef::new(
        RecordId::new(id).map_err(reference_unavailable)?,
        RecordId::new(revision).map_err(reference_unavailable)?,
        digest.into(),
    )
    .map_err(reference_unavailable)
}

#[test]
fn malformed_evidence_coordinates_never_disclose_which_component_failed() {
    let digest = format!("sha256:{}", "a".repeat(64));
    let valid = evidence_reference("record", "revision", &digest).unwrap();
    assert_eq!(valid.digest(), digest);
    for (id, revision, hash) in [
        ("", "revision", digest.as_str()),
        ("record", "", digest.as_str()),
        ("record", "revision", "sha256:incomplete"),
    ] {
        assert!(matches!(
            evidence_reference(id, revision, hash),
            Err(FacadeError::ReferenceUnavailable)
        ));
    }
}
fn solver_error_code(error: crate::solver_profiles::host::Error) -> &'static str {
    use crate::solver_profiles::host::Error;
    use gateway_application::model_routing::solver::Denial;
    match error {
        Error::Session(e) => e.code(),
        Error::Selection(Denial::PinConflict) => "CG_SOLVER_PIN_CONFLICT",
        Error::Selection(Denial::ManualRequired) => "CG_SOLVER_MANUAL_REQUIRED",
        Error::Selection(Denial::NoEligibleRoute | Denial::NoHandler) => {
            "CG_SOLVER_NO_ELIGIBLE_ROUTE"
        }
        Error::Selection(Denial::InvalidSelection) => "CG_INVALID_INPUT",
        Error::Selection(_) => "CG_UNSUPPORTED_CAPABILITY",
        Error::Profile(_) => SessionError::AuthorityDenied.code(),
    }
}

#[test]
fn solver_denials_preserve_recovery_codes_without_exposing_profile_details() {
    use crate::solver_profiles::{Denial as Profile, host::Error};
    use gateway_application::model_routing::solver::Denial;
    for (reason, code) in [
        (Denial::PinConflict, "CG_SOLVER_PIN_CONFLICT"),
        (Denial::ManualRequired, "CG_SOLVER_MANUAL_REQUIRED"),
        (Denial::NoEligibleRoute, "CG_SOLVER_NO_ELIGIBLE_ROUTE"),
        (Denial::NoHandler, "CG_SOLVER_NO_ELIGIBLE_ROUTE"),
        (Denial::InvalidSelection, "CG_INVALID_INPUT"),
        (Denial::InvalidConfiguration, "CG_UNSUPPORTED_CAPABILITY"),
    ] {
        assert_eq!(solver_error_code(Error::Selection(reason)), code);
    }
    assert_eq!(
        solver_error_code(Error::Session(SessionError::StaleRevision)),
        SessionError::StaleRevision.code()
    );
    for denial in [
        Profile::Budget,
        Profile::Origin,
        Profile::Revoked,
        Profile::Candidate,
        Profile::Superseded,
    ] {
        assert_eq!(
            solver_error_code(Error::Profile(denial)),
            SessionError::AuthorityDenied.code()
        );
    }
}

pub mod forensic;
#[cfg(target_os = "linux")]
mod solver_evidence;
