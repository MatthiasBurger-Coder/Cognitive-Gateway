//! Allowlisted metadata from a validated, owner-scoped checkpoint.
use gateway_application::sessions::{
    SessionCheckpoint, SessionEffectClaim, SessionProposalClaim, SupportedSessionGoal,
};
use serde_json::{Value, json};

pub(super) fn project(checkpoint: &SessionCheckpoint) -> Value {
    let snapshot = &checkpoint.snapshot;
    let current_step = match &checkpoint.goal {
        SupportedSessionGoal::Artifact(goal) => Some(goal.basis().step.as_str()),
        SupportedSessionGoal::Connector(goal) => goal
            .steps()
            .get(checkpoint.completed_steps.len())
            .map(|step| step.as_str()),
    };
    let steps = checkpoint
        .completed_steps
        .iter()
        .map(|step| {
            step_trace(
                Some(step.effect.action.step.as_str()),
                Some(&step.proposal),
                Some(&step.effect),
            )
        })
        .chain(std::iter::once(step_trace(
            current_step,
            checkpoint.model_proposal.as_ref(),
            checkpoint.effect_claim.as_ref(),
        )))
        .collect::<Vec<_>>();
    json!({
        "contract": "cg.session-trace",
        "contract_version": "1.0",
        "task": checkpoint.goal.intent().id(),
        "session": snapshot.session,
        "run": snapshot.run,
        "revision": snapshot.revision,
        "state": snapshot.state,
        "dispatch": snapshot.dispatch,
        "steps": steps,
        "evidence": snapshot.final_evidence,
    })
}

fn step_trace(
    step: Option<&str>,
    proposal: Option<&SessionProposalClaim>,
    effect: Option<&SessionEffectClaim>,
) -> Value {
    let model = proposal.map(|claim| {
        json!({
            "invocation": claim.invocation,
            "revision": claim.revision,
            "result_digest": claim.result.as_ref().map(|record| record.digest()),
        })
    });
    let tool = effect.map(|claim| {
        json!({
            "dispatch": claim.action.dispatch,
            "claim_revision": claim.claim_revision,
            "request_digests": claim.batch.ordered_requests(),
            "readback_digest": claim.after.as_ref().map(|after| &after.snapshot_digest),
        })
    });
    json!({"step": step, "model": model, "tool": tool})
}
