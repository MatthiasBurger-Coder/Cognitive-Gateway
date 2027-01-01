//! PostgreSQL-backed solver selection. The host owns the policy and the adapter.
use super::{Binding, Candidate, Journal, KIND, Limits, Snapshot};
use crate::session_store::{
    PostgresSessionStore,
    solver::{Budget, Outcome, Reservation, Ticket, Work},
};
use gateway_application::{
    cognitive_routing::{RouteAttemptOutcome, RouteAttemptReport, RouteHandoff},
    context_application::{CompiledStep, ContextApplicationError},
    invocation_qualification::solver::{Identity, Observation, Reason, Registry, Runner},
    model_invocation::PreparedModelInvocation,
    model_routing::{
        InvocationRouteRuntime, InvocationRoutingSnapshot,
        solver::{Admission, Denial, ResultView, SafeFailure, Selection, Task},
    },
    sessions::{SessionError, SessionJournalPort},
};
use gateway_domain::{ContentDigest, ReferenceId, cognitive_routing::*, context_content_digest};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
};

/// Implementations must probe the actual runner under the reservation. A failed
/// probe returns a reason. No client-supplied identity is accepted.
pub trait Runtime: InvocationRouteRuntime {
    fn observe(&self, candidate: &RouteCandidate) -> Result<Observation, Reason>;
    fn now_seconds(&self) -> u64;
    fn registered(&self, candidate: &RouteCandidate) -> bool;
    /// Final consent and resource check, including the durable deadline.
    fn authorize(&self, candidate: &RouteCandidate, ticket: &Ticket) -> Result<(), SessionError>;
}

#[derive(Debug)]
pub enum Error {
    Session(SessionError),
    Selection(Denial),
    Profile(super::Denial),
}

/// Only a trusted launcher can supply this plan. A client cannot provide routes,
/// qualification evidence, a worktree, spending limits or a runtime.
pub struct Launch {
    pub step: gateway_domain::PlanStepId,
    pub base: ContentDigest,
    pub worktree: ContentDigest,
    pub trace_expires_ms: u64,
    pub limits: Limits,
    pub registry: Option<Registry>,
    pub runtime: Box<dyn Runtime>,
    pub request: CognitiveRouteRequest,
    pub snapshot: InvocationRoutingSnapshot,
}

pub trait Launcher: Send + Sync {
    /// Resolve a current, admitted snapshot without dispatching or reserving.
    fn plan(
        &self,
        session: &gateway_application::sessions::FencedSession,
    ) -> Result<Launch, SessionError>;
}

impl Launch {
    pub fn run(
        mut self,
        store: &PostgresSessionStore,
        session: &gateway_application::sessions::FencedSession,
        selection: Selection,
    ) -> Result<ResultView, Error> {
        SessionHost {
            worktree: self.worktree,
            trace_expires_ms: self.trace_expires_ms,
            store,
            work: Work {
                session,
                step: &self.step,
                base: &self.base,
            },
            limits: &self.limits,
            registry: self.registry.as_mut(),
            runtime: self.runtime.as_ref(),
        }
        .route(self.request, self.snapshot, selection)?
        .ok_or(Error::Session(SessionError::UnsupportedCapability))
    }
}

pub struct SessionHost<'a> {
    pub worktree: ContentDigest,
    /// Earliest expiry across the project, host and optional trace adapter.
    pub trace_expires_ms: u64,
    pub store: &'a PostgresSessionStore,
    pub work: Work<'a>,
    pub limits: &'a Limits,
    pub registry: Option<&'a mut Registry>,
    pub runtime: &'a dyn Runtime,
}

fn matches_identity(pin: &Candidate, route: &RouteCandidate, identity: &Identity) -> bool {
    let Some(model) = &route.model else {
        return false;
    };
    let provenance = &identity.provenance;
    if identity.context_tokens < pin.context_tokens
        || model.id != provenance.model.id.as_str()
        || model.version != provenance.model.revision.as_str()
        || model.digest != provenance.model.digest.as_str()
        || model.runtime != provenance.runtime.id.as_str()
        || model.runtime_version != provenance.runtime.revision.as_str()
        || model.quantization != provenance.quantization.as_str()
    {
        return false;
    }
    match (&pin.binding, &identity.runner) {
        (
            Binding::Local {
                family,
                variant,
                quantization,
                runtime,
                artifact_sha256,
                ..
            },
            Runner::Local {
                artifact,
                variant: actual,
            },
        ) => {
            route.privacy == PrivacyBoundary::OnDevice
                && family == provenance.family.as_str()
                && variant == actual.as_str()
                && quantization == &model.quantization
                && runtime == &model.runtime
                && artifact_sha256.as_deref() == Some(artifact.as_str())
        }
        (
            Binding::CodexCli {
                provider,
                model: expected,
                executable_sha256,
                ..
            },
            Runner::Cli {
                executable,
                provider: actual,
                model: observed,
                ..
            },
        ) => {
            route.privacy == PrivacyBoundary::External
                && executable_sha256 == executable.as_str()
                && provider == actual.as_str()
                && expected == observed.as_str()
                && expected == &model.id
        }
        _ => false,
    }
}

impl SessionHost<'_> {
    fn check(&mut self, profile: &Snapshot, route: &RouteCandidate) -> Option<ContentDigest> {
        let id = ReferenceId::new(route.id.clone()).ok()?;
        let registry = self.registry.as_deref_mut()?;
        let observation = self.runtime.observe(route);
        let identity = registry
            .recheck(&id, self.runtime.now_seconds(), observation)
            .ok()?;
        if identity.profile.as_str() != profile.digest
            || &identity.provenance.model.scope != self.store.solver_store().scope()
        {
            return None;
        }
        let valid = self
            .store
            .solver_store()
            .inspect(KIND, |row| -> Result<bool, SessionError> {
                let journal: Journal =
                    serde_json::from_str(row.ok_or(SessionError::Unavailable)?.0)
                        .map_err(|_| SessionError::StorageUnavailable)?;
                Ok(!journal.revoked.contains(&profile.revision)
                    && journal.revisions.last().is_some_and(|p| {
                        p.enabled
                            && p.digest() == profile.digest
                            && p.candidates
                                .iter()
                                .any(|c| c.id == route.id && matches_identity(c, route, identity))
                    }))
            })
            .ok()?;
        valid.then(|| {
            registry
                .status(&id)
                .expect("checked binding")
                .receipt()
                .clone()
        })
    }

    /// Missing or disabled configuration leaves the existing session path unchanged.
    pub fn route(
        mut self,
        request: CognitiveRouteRequest,
        snapshot: InvocationRoutingSnapshot,
        selection: Selection,
    ) -> Result<Option<ResultView>, Error> {
        let cp = &self.work.session.checkpoint;
        let current = self
            .store
            .load(&cp.owner, &cp.snapshot.session)
            .map_err(Error::Session)?;
        if current.fence != self.work.session.fence || current.checkpoint.snapshot != cp.snapshot {
            return Err(Error::Session(SessionError::StaleRevision));
        }
        let Some(profile) = super::read_snapshot(
            self.store.solver_store(),
            self.limits,
            None,
            request.deterministic_sufficient,
        )
        .map_err(|e| Error::Session(e.into()))?
        .map_err(Error::Profile)?
        else {
            return Ok(None);
        };
        let mut allowed = BTreeMap::new();
        let mut handlers = BTreeSet::new();
        for c in &snapshot.routes.candidates {
            if let gateway_application::model_routing::solver::Mode::Manual { candidate_id } =
                &selection.mode
                && c.id != candidate_id.as_str()
            {
                continue;
            }
            if c.model.is_none() {
                if self.runtime.registered(c) {
                    handlers.insert(c.id.clone());
                }
            } else if !request.deterministic_sufficient
                && profile.candidates.contains(&c.id)
                && c.privacy <= request.max_privacy
                && (c.privacy == PrivacyBoundary::OnDevice || self.limits.allow_external)
                && let Some(receipt) = self.check(&profile, c)
            {
                allowed.insert(c.id.clone(), receipt);
            }
        }
        let digest = ContentDigest::new(profile.digest.clone())
            .map_err(|_| Error::Session(SessionError::InvalidInput))?;
        let request_digest = context_content_digest(
            &serde_json::to_vec(&(&request, &snapshot, &selection, &digest, &allowed))
                .map_err(|_| Error::Session(SessionError::InvalidInput))?,
        );
        let admission = Admission {
            profile: digest,
            manual_required: profile.manual_required,
            allowed,
            handlers,
            attempts: profile.attempts,
            timeout_ms: u64::from(profile.timeout_seconds) * 1000,
            cost_unit: "microcredits".into(),
            max_cost: profile.spend_micros,
            external: self.limits.allow_external,
        };
        let task =
            Task::prepare(request, snapshot, selection, admission).map_err(Error::Selection)?;
        let guarded = Fenced {
            host: RefCell::new(self),
            profile,
            request_digest,
            ticket: RefCell::new(None),
            failure: Cell::new(None),
            retry: Cell::new(None),
        };
        let result = task.run(&guarded).map_err(Error::Selection)?;
        if let Some(error) = guarded.failure.get() {
            return Err(Error::Session(error));
        }
        Ok(Some(result))
    }
}

struct Fenced<'a> {
    host: RefCell<SessionHost<'a>>,
    profile: Snapshot,
    request_digest: ContentDigest,
    ticket: RefCell<Option<Ticket>>,
    failure: Cell<Option<SessionError>>,
    retry: Cell<Option<SafeFailure>>,
}

impl Fenced<'_> {
    fn reserve(
        &self,
        r: &CognitiveRouteRequest,
        c: &RouteCandidate,
    ) -> Result<Ticket, SessionError> {
        let mut host = self.host.borrow_mut();
        let profile = super::read_snapshot(
            host.store.solver_store(),
            host.limits,
            Some(&self.profile),
            r.deterministic_sufficient,
        )?
        .map_err(|_| SessionError::AuthorityDenied)?
        .ok_or(SessionError::AuthorityDenied)?;
        let qualification = if c.model.is_some() {
            if !profile.candidates.contains(&c.id) {
                return Err(SessionError::AuthorityDenied);
            }
            Some(
                host.check(&profile, c)
                    .ok_or(SessionError::AuthorityDenied)?,
            )
        } else if host.runtime.registered(c) {
            None
        } else {
            return Err(SessionError::AuthorityDenied);
        };
        use gateway_application::observation::Client;
        let client = match host.limits.origin {
            super::Origin::Pi => Client::Pi,
            super::Origin::Codex => Client::Codex,
        };
        let ticket = host.store.reserve_solver(
            &host.work,
            Reservation {
                trace: Some(crate::session_store::solver::Trace {
                    client,
                    qualification,
                    worktree: host.worktree.clone(),
                    expires_ms: host.trace_expires_ms,
                    profile: ContentDigest::new(profile.digest)
                        .map_err(|_| SessionError::InvalidInput)?,
                    decision: context_content_digest(r.decision_reference.as_str().as_bytes()),
                }),
                request: self.request_digest.clone(),
                budget: Budget {
                    attempts: r.max_attempts as u8,
                    cost: r.max_cost,
                    unit: r.cost_unit.clone(),
                    latency_ms: r.max_latency_ms,
                },
                candidate: &c.id,
                cost: c.cost,
                latency_ms: c.latency_ms,
            },
        )?;
        if let Err(e) = host.runtime.authorize(c, &ticket) {
            host.store.record_solver(
                ticket,
                Outcome::Stopped,
                context_content_digest(e.code().as_bytes()),
            )?;
            return Err(e);
        }
        Ok(ticket)
    }
}
impl InvocationRouteRuntime for Fenced<'_> {
    fn prepare(
        &self,
        r: &CognitiveRouteRequest,
        c: &RouteCandidate,
    ) -> Result<CompiledStep, ContextApplicationError> {
        let compiled = self.host.borrow().runtime.prepare(r, c)?;
        if compiled.output_contract() != &r.output_contract {
            return Err(ContextApplicationError::PolicyMismatch);
        }
        let ticket = self.reserve(r, c).map_err(|e| {
            self.failure.set(Some(e));
            ContextApplicationError::PolicyMismatch
        })?;
        self.ticket.replace(Some(ticket));
        Ok(compiled)
    }
    fn solver_failure(&self, _: &RouteAttemptReport) -> Option<SafeFailure> {
        self.retry.get()
    }
    fn allow_fallback(&self, _: &RouteAttemptReport) -> bool {
        self.failure.get().is_none() && self.retry.get().is_some()
    }
    fn attempt(
        &self,
        h: RouteHandoff<'_>,
        p: Option<&PreparedModelInvocation>,
    ) -> RouteAttemptReport {
        let host = self.host.borrow();
        let ticket = self.ticket.take().expect("CG-26 prepared this attempt");
        let expected = h.candidate;
        let unit = &h.request.cost_unit;
        self.retry.set(None);
        let report = host.runtime.attempt(h, p);
        let outcome = if report.model != expected.model
            || report.cost_unit != *unit
            || report.cost > expected.cost
            || report.latency_ms > expected.latency_ms
        {
            Outcome::Unknown
        } else {
            match report.outcome {
                RouteAttemptOutcome::Success if report.output_reference.is_some() => {
                    Outcome::Proposal
                }
                _ => match host.runtime.solver_failure(&report).filter(|failure| {
                    failure.matches(&report) && host.runtime.allow_fallback(&report)
                }) {
                    Some(reason) => {
                        self.retry.set(Some(reason));
                        match reason {
                            SafeFailure::InvalidProposal => Outcome::RejectedBeforeEffect,
                            SafeFailure::OutOfMemory => Outcome::OutOfMemoryBeforeEffect,
                        }
                    }
                    None => Outcome::Stopped,
                },
            }
        };
        let observation =
            context_content_digest(&serde_json::to_vec(&report).expect("attempt report"));
        if let Err(e) = host.store.record_solver(ticket, outcome, observation) {
            self.failure.set(Some(e))
        }
        report
    }
}

#[cfg(test)]
#[path = "../../tests/support/solver_fixture.rs"]
pub(crate) mod observations;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../tests/fixtures/model-routing-v1/support.rs"]
pub(crate) mod routes;

#[test]
fn solver_cli_identity_requires_external_route_and_matching_runtime_and_executable() {
    let mut route = routes::candidate("cloud", CognitiveRoute::StrongLlm);
    let mut identity = observations::identity();
    identity.candidate = ReferenceId::new("cloud").unwrap();
    identity.provenance.model = routes::contracts::pin("model");
    identity.provenance.runtime = routes::contracts::pin("adapter");
    identity.provenance.quantization = gateway_domain::NonEmptyText::new("q4").unwrap();
    let executable = context_content_digest(b"observed executable");
    let pin = Candidate {
        id: route.id.clone(),
        context_tokens: identity.context_tokens,
        binding: Binding::CodexCli {
            provider: "openai".into(),
            model: "model".into(),
            executable_sha256: executable.as_str().into(),
            secret_ref: 1,
        },
    };
    assert!(!matches_identity(&pin, &route, &identity));
    identity.runner = Runner::Cli {
        executable,
        version: ReferenceId::new("v1").unwrap(),
        provider: ReferenceId::new("openai").unwrap(),
        model: ReferenceId::new("model").unwrap(),
        authenticated_identity: context_content_digest(b"synthetic identity"),
    };
    assert!(matches_identity(&pin, &route, &identity));
    route.privacy = PrivacyBoundary::OnDevice;
    assert!(!matches_identity(&pin, &route, &identity));
    route.privacy = PrivacyBoundary::External;
    let mut other = identity.clone();
    if let Runner::Cli { executable, .. } = &mut other.runner {
        *executable = context_content_digest(b"changed executable");
    }
    assert!(!matches_identity(&pin, &route, &other));
    route.model.as_mut().unwrap().runtime_version = "drift".into();
    assert!(!matches_identity(&pin, &route, &identity));
    route.model = None;
    assert!(!matches_identity(&pin, &route, &identity));
}
