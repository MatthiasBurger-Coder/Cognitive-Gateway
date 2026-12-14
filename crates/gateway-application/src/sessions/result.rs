//! Read-only task outcome derived from a validated, owner-scoped checkpoint.
use super::{RecordRef, Revision, RunId, SessionCheckpoint, SessionId, SessionState};
use crate::connectors::ConnectorEffect;
use serde::Serialize;

pub const URI_TEMPLATE: &str = "cg://workspaces/{workspace_id}/projects/{project_id}/bindings/{binding_id}/sessions/{session_id}/result/1.0";

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    InProgress,
    Blocked,
    Verified,
    Failed,
    Cancelled,
}

#[derive(Serialize)]
pub struct SessionResult<'a> {
    contract: &'static str,
    contract_version: &'static str,
    session: &'a SessionId,
    run: &'a RunId,
    revision: Revision,
    state: SessionState,
    outcome: Outcome,
    partial: bool,
    acknowledged_effects: usize,
    verified_effect_steps: usize,
    final_evidence: Option<&'a RecordRef>,
}

pub fn project(checkpoint: &SessionCheckpoint) -> SessionResult<'_> {
    let snapshot = &checkpoint.snapshot;
    let effects = checkpoint
        .completed_steps
        .iter()
        .map(|step| &step.effect)
        .chain(checkpoint.effect_claim.iter());
    let verified_effect_steps = effects
        .clone()
        .filter(|effect| effect.after.is_some())
        .count();
    let acknowledged_effects = effects
        .filter_map(|effect| effect.report.as_ref())
        .flat_map(|report| &report.returned)
        .filter(|call| call.effect == ConnectorEffect::Acknowledged)
        .count();
    let outcome = match snapshot.state {
        SessionState::Runnable | SessionState::Dispatching | SessionState::Cancelling => {
            Outcome::InProgress
        }
        SessionState::PendingClarification
        | SessionState::PendingConsent
        | SessionState::OutcomeUnknown => Outcome::Blocked,
        SessionState::Completed => Outcome::Verified,
        SessionState::Failed => Outcome::Failed,
        SessionState::Cancelled => Outcome::Cancelled,
    };
    SessionResult {
        contract: "cg.session-result",
        contract_version: "1.0",
        session: &snapshot.session,
        run: &snapshot.run,
        revision: snapshot.revision,
        state: snapshot.state,
        outcome,
        partial: snapshot.state != SessionState::Completed && verified_effect_steps > 0,
        acknowledged_effects,
        verified_effect_steps,
        final_evidence: snapshot.final_evidence.as_ref(),
    }
}
