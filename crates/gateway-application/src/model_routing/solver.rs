//! One-task policy overlay for CG-26. Ranking and fallback remain in CG-26.
use super::*;

use gateway_domain::ReferenceId;
use serde::Deserialize;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "WireSelection")]
pub struct Selection {
    pub schema: Schema,
    #[serde(flatten)]
    pub mode: Mode,
    pub preview: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Schema {
    #[serde(rename = "solver-selection/v1")]
    V1,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mode {
    Auto,
    Manual { candidate_id: ReferenceId },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Denial {
    InvalidSelection,
    PinConflict,
    ManualRequired,
    NoHandler,
    NoEligibleRoute,
    InvalidConfiguration,
    Routing(RoutingError),
}

impl From<RoutingError> for Denial {
    fn from(value: RoutingError) -> Self {
        Self::Routing(value)
    }
}

/// Collected by the trusted host after current policy and identity checks.
pub struct Admission {
    pub profile: ContentDigest,
    pub manual_required: bool,
    pub allowed: BTreeMap<String, ContentDigest>,
    pub handlers: BTreeSet<String>,
    pub attempts: u8,
    pub timeout_ms: u64,
    pub cost_unit: String,
    pub max_cost: u64,
    pub external: bool,
}

pub struct Task {
    request: CognitiveRouteRequest,
    snapshot: InvocationRoutingSnapshot,
    selection: Selection,
    profile: ContentDigest,
}

pub struct ResultView {
    pub decision: InvocationRouteResolution,
    pub execution: Option<InvocationRoutingTelemetry>,
    pub profile: ContentDigest,
    pub selection: Selection,
}

/// Explicitly distinguish an observed runner from the routing proposal.
impl ResultView {
    pub fn projection(&self) -> serde_json::Value {
        let d = &self.decision.decision;
        let attempts = self
            .execution
            .iter()
            .flat_map(|run| {
                run.routing.attempts.iter().enumerate().map(|(i, a)| {
                    serde_json::json!({
                        "ordinal":i+1, "candidate":run.routing.execution_provenance[i].candidate_id,
                        "observed":a.model,"outcome":a.outcome
                    })
                })
            })
            .collect::<Vec<_>>();
        let rejected = d
            .alternatives
            .iter()
            .map(|a| {
                serde_json::json!({
                    "candidate":a.candidate.id,"reasons":a.reasons
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "decision":d.request.decision_reference,"profile":self.profile,"selection":self.selection,
            "selected":d.selected.as_ref().map(|c|&c.id),"attempts":attempts,"alternatives":rejected,
            "routing":self.execution.as_ref().map(|run|run.routing.disposition)
        })
    }
}

impl Task {
    pub fn prepare(
        mut request: CognitiveRouteRequest,
        mut snapshot: InvocationRoutingSnapshot,
        selection: Selection,
        admission: Admission,
    ) -> Result<Self, Denial> {
        if admission.cost_unit != request.cost_unit
            || !(1..=2).contains(&admission.attempts)
            || !(1..=300000).contains(&admission.timeout_ms)
        {
            return Err(Denial::InvalidConfiguration);
        }
        let pin = match &selection.mode {
            Mode::Auto if admission.manual_required => return Err(Denial::ManualRequired),
            Mode::Auto => None,
            Mode::Manual { candidate_id } => {
                if request.deterministic_sufficient {
                    return Err(Denial::PinConflict);
                }
                if !snapshot
                    .routes
                    .candidates
                    .iter()
                    .any(|c| c.id == candidate_id.as_str() && c.model.is_some())
                {
                    return Err(Denial::InvalidSelection);
                }
                Some(candidate_id.as_str())
            }
        };
        request.max_attempts =
            request
                .max_attempts
                .min(if pin.is_some() || request.deterministic_sufficient {
                    1
                } else {
                    u32::from(admission.attempts)
                });
        request.max_latency_ms = request.max_latency_ms.min(admission.timeout_ms);
        request.max_cost = request.max_cost.min(admission.max_cost);
        if !admission.external {
            request.max_privacy = PrivacyBoundary::OnDevice
        }
        for c in &mut snapshot.routes.candidates {
            let permitted = if c.model.is_some() {
                admission.allowed.contains_key(&c.id) && pin.is_none_or(|id| id == c.id)
            } else {
                pin.is_none()
                    && admission.handlers.contains(&c.id)
                    && (!request.deterministic_sufficient
                        || c.kind == CognitiveRoute::Deterministic)
            };
            c.qualified &= permitted;
        }
        snapshot.routes.configuration_digest = context_content_digest(
            &serde_json::to_vec(&(
                &snapshot.routes.configuration_digest,
                &admission.profile,
                &admission.allowed,
                &admission.handlers,
                &selection.mode,
            ))
            .expect("frozen profile"),
        )
        .as_str()
        .to_owned();
        Ok(Self {
            request,
            snapshot,
            selection,
            profile: admission.profile,
        })
    }

    /// Consuming the task prevents a manual override from becoming a session default.
    pub fn run(self, host: &dyn InvocationRouteRuntime) -> Result<ResultView, Denial> {
        let decision = resolve_invocation_route(&self.request, &self.snapshot)?;
        if decision.decision.selected.is_none() {
            return Err(if self.request.deterministic_sufficient {
                Denial::NoHandler
            } else {
                Denial::NoEligibleRoute
            });
        }
        let execution = if self.selection.preview {
            None
        } else {
            Some(route_invocations_and_execute(
                &self.request,
                &self.snapshot,
                &Guarded(host),
            )?)
        };
        Ok(ResultView {
            decision,
            execution,
            profile: self.profile,
            selection: self.selection,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafeFailure {
    InvalidProposal,
    OutOfMemory,
}

impl SafeFailure {
    pub fn matches(self, report: &RouteAttemptReport) -> bool {
        report.model.is_some()
            && report.output_reference.is_none()
            && matches!(
                (self, report.outcome),
                (Self::InvalidProposal, RouteAttemptOutcome::InvalidOutput)
                    | (Self::OutOfMemory, RouteAttemptOutcome::ModelFailure)
            )
    }
}

struct Guarded<'a>(&'a dyn InvocationRouteRuntime);
impl InvocationRouteRuntime for Guarded<'_> {
    fn allow_fallback(&self, report: &RouteAttemptReport) -> bool {
        self.0
            .solver_failure(report)
            .is_some_and(|failure| failure.matches(report))
            && self.0.allow_fallback(report)
    }
    fn prepare(
        &self,
        r: &CognitiveRouteRequest,
        c: &RouteCandidate,
    ) -> Result<CompiledStep, ContextApplicationError> {
        self.0.prepare(r, c)
    }
    fn attempt(
        &self,
        h: RouteHandoff<'_>,
        p: Option<&PreparedModelInvocation>,
    ) -> RouteAttemptReport {
        self.0.attempt(h, p)
    }
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum WireSelection {
    Auto {
        schema: Schema,
        preview: bool,
    },
    Manual {
        schema: Schema,
        preview: bool,
        candidate_id: ReferenceId,
    },
}
impl From<WireSelection> for Selection {
    fn from(value: WireSelection) -> Self {
        match value {
            WireSelection::Auto { schema, preview } => Self {
                schema,
                preview,
                mode: Mode::Auto,
            },
            WireSelection::Manual {
                schema,
                preview,
                candidate_id,
            } => Self {
                schema,
                preview,
                mode: Mode::Manual { candidate_id },
            },
        }
    }
}
