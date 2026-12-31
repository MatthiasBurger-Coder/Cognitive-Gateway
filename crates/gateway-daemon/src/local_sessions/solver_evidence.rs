//! Operator-only joins. No new memory store, client write operation or retry grant.
use super::*;
use crate::{
    session_store::solver::{Effect, Ledger, Outcome, Work},
    solver_profiles::patch::Readback,
};
use gateway_application::{
    forensics::{ForensicPort, Gap, Timeline},
    observation::ObservationContext,
};
use gateway_domain::{ContentDigest, context_content_digest};
use std::path::Path;

fn correlate(
    ledger: &Ledger,
    task: &development::Assignment,
    tree: &ContentDigest,
    now: u64,
    timeline: &Timeline,
) -> Result<Value, Gap> {
    let binding = ObservationContext::binding(task, timeline.client).ok_or(Gap::Denied)?;
    if timeline.requests.is_empty()
        || timeline.requests.iter().any(|r| {
            r.context.binding.as_ref() != Some(&binding)
                || u64::from(r.context.attempt) != task.attempt
                || r.incomplete
                || r.conflict
                || r.events.is_empty()
        })
    {
        return Err(Gap::Unresolved);
    }
    let mut attempts = Vec::new();
    for (index, a) in ledger.attempts.iter().enumerate() {
        let t = a.trace.as_ref().ok_or(Gap::Missing)?;
        if t.client != timeline.client
            || &t.worktree != tree
            || now >= t.expires_ms
            || now < a.reserved_at_ms
            || usize::from(a.ordinal) != index + 1
        {
            return Err(Gap::Denied);
        }
        attempts.push(json!({
            "ordinal":a.ordinal,"candidate":a.candidate,"profile":t.profile,
            "decision":t.decision,"binding":t.qualification,"observation":a.observation,
            "outcome":a.outcome
        }));
    }
    if attempts.is_empty() {
        return Err(Gap::Missing);
    }
    Ok(json!({
        "schema":"solver-trace/v1","worktree":tree,"assignment":binding,
        "request":ledger.request,"case":timeline.case_ref,"attempts":attempts
    }))
}

impl LocalApplication {
    /// Trusted operator inputs only. Resolve the current trace twice around the
    /// database read so an expired or replaced authorization cannot leak a join.
    pub fn solver_trace(
        &self,
        task: &development::Assignment,
        step: &PlanStepId,
        trace: &Path,
    ) -> Result<Value, Gap> {
        let host = self.host();
        let owner = host.owner().map_err(|_| Gap::Denied)?;
        if task.owner != owner || task.scope != self.binding.canonical_scope {
            return Err(Gap::Denied);
        }
        host.issuer(&owner, &owner.principal)
            .map_err(|_| Gap::Denied)?;
        let source = forensic::Snapshot(trace);
        let first = source.timeline()?;
        let repo = host
            .access
            .selected_repository(&host.current().map_err(|_| Gap::Denied)?)
            .map_err(|_| Gap::Denied)?;
        let session = repo.load(&owner, &task.session).map_err(|_| Gap::Missing)?;
        if session.checkpoint.snapshot.run != task.run
            || session.checkpoint.snapshot.revision != task.revision
        {
            return Err(Gap::Denied);
        }
        let base = context_content_digest(task.base.as_bytes());
        let work = Work {
            session: &session,
            step,
            base: &base,
        };
        let ledger = repo
            .solver_history(&work)
            .map_err(|_| Gap::Missing)?
            .ok_or(Gap::Missing)?;
        let receipt = repo.development_history(task).ok();
        let tree = context_content_digest(self.repository.as_bytes());
        let timeline = source.timeline()?;
        if first.case_ref != timeline.case_ref {
            return Err(Gap::Denied);
        }
        host.issuer(&owner, &owner.principal)
            .map_err(|_| Gap::Denied)?;
        let mut projection = correlate(
            &ledger,
            task,
            &tree,
            host.now_ms().map_err(|_| Gap::Denied)?,
            &timeline,
        )?;
        projection["verification"] = json!(receipt.as_ref().map(|r| r.key()));
        projection["repair"] = json!(receipt.as_ref().and_then(|r| r.repair()));
        Ok(projection)
    }

    /// Ask the existing signed curation and Git verification owners on every
    /// read. Missing evidence is a gap and cannot contribute positive advice.
    pub fn solver_lesson(
        &self,
        task: &development::Assignment,
        step: &PlanStepId,
        trace: &Path,
        readback: &Readback,
        verifier: &crate::development::IndependentVerifier,
    ) -> Result<Value, SessionError> {
        let denied = SessionError::AuthorityDenied;
        let evidence = self.solver_trace(task, step, trace).map_err(|_| denied)?;
        let host = self.host();
        let owner = host.owner()?;
        let repo = host.access.selected_repository(&host.current()?)?;
        let session = repo.load(&owner, &task.session)?;
        let base = context_content_digest(task.base.as_bytes());
        let work = Work {
            session: &session,
            step,
            base: &base,
        };
        let ledger = repo.solver_history(&work)?.ok_or(denied)?;
        let last = ledger.attempts.last().ok_or(denied)?;
        let expected = context_content_digest(
            &serde_json::to_vec(&(&readback.proposal, &readback.paths)).map_err(invalid_input)?,
        );
        if ledger.effect
            != Some(Effect::ReadBack(
                readback.proposal.clone(),
                expected.clone(),
            ))
            || readback.observation != expected
            || last.outcome != Outcome::Proposal
            || last.observation.is_none()
            || last
                .trace
                .as_ref()
                .and_then(|t| t.qualification.as_ref())
                .is_none()
        {
            return Err(denied);
        }
        let receipt = repo.development_history(task)?;
        readback.verify(&work, &verifier.workspace, &receipt, verifier)?;
        let c = curation::operate(&host, &repo, &owner, &task.session, "inspect-experience")?;
        if c["eligible"] != true
            || c["lesson_reference"].is_null()
            || c["lesson"].is_null()
            || evidence != self.solver_trace(task, step, trace).map_err(|_| denied)?
        {
            return Err(denied);
        }
        Ok(
            json!({"lesson":c["lesson"],"reference":c["lesson_reference"],
            "ordinal":last.ordinal,"observation":last.observation,"case":evidence["case"]}),
        )
    }
}

#[test]
fn solver_trace_is_scoped_redacted_and_expires() {
    use crate::{
        development::tests::assignment,
        session_store::solver::{Attempt, Budget, Trace},
    };
    use gateway_application::{
        forensics::project,
        observation::{Client, Event, Operation, Outcome as End},
    };
    use sha2::{Digest, Sha256};
    let task = assignment();
    let client = Client::Pi;
    let context = ObservationContext {
        binding: ObservationContext::binding(&task, client),
        instance: 7,
        request: 1,
        attempt: 2,
    };
    let bytes = [None, Some(End::Returned)]
        .into_iter()
        .enumerate()
        .map(|(i, outcome)| {
            serde_json::to_string(&Event {
                context: context.clone(),
                sequence: i as u64 + 1,
                span: 1,
                parent: None,
                operation: Operation::Delivery,
                elapsed_us: outcome.map(|_| 10),
                outcome,
            })
            .unwrap()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut timeline = project(
        &task,
        client,
        &format!("{:x}", Sha256::digest(bytes.as_bytes())),
        bytes.as_bytes(),
    )
    .unwrap();
    let hash = context_content_digest(b"private-sentinel");
    let ledger = Ledger {
        request: hash.clone(),
        deadline_ms: 1010,
        effect: None,
        budget: Budget {
            attempts: 1,
            cost: 0,
            unit: "microcredits".into(),
            latency_ms: 1000,
        },
        attempts: vec![Attempt {
            candidate: hash.clone(),
            ordinal: 1,
            cost: 0,
            latency_ms: 100,
            reserved_at_ms: 10,
            outcome: Outcome::RejectedBeforeEffect,
            observation: Some(hash.clone()),
            trace: Some(Trace {
                client,
                worktree: hash.clone(),
                profile: hash.clone(),
                decision: hash.clone(),
                qualification: Some(hash.clone()),
                expires_ms: 1010,
            }),
        }],
    };
    let result = correlate(&ledger, &task, &hash, 1009, &timeline).unwrap();
    assert!(!result.to_string().contains("private-sentinel"));
    assert_eq!(result["attempts"][0]["outcome"], "rejected_before_effect");
    assert_eq!(
        correlate(&ledger, &task, &hash, 1010, &timeline),
        Err(Gap::Denied)
    );
    assert_eq!(
        correlate(
            &ledger,
            &task,
            &context_content_digest(b"other"),
            13,
            &timeline
        ),
        Err(Gap::Denied)
    );
    let mut foreign = task.clone();
    foreign.issue += 1;
    assert!(correlate(&ledger, &foreign, &hash, 15, &timeline).is_err());
    timeline.requests[0].incomplete = true;
    assert_eq!(
        correlate(&ledger, &task, &hash, 11, &timeline),
        Err(Gap::Unresolved)
    );
}
