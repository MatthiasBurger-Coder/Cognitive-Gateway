//! Exercise owner boundaries through public application APIs.
use super::*;
use gateway_application::{
    connector_results::{ConnectorResult, ResultDiagnostic, ResultError},
    observation::{
        Event, ObservabilityPort, ObservationContext, Operation, OperationTrace, Outcome,
    },
};
use std::{sync::mpsc, time::Instant};

#[allow(dead_code)]
#[path = "complete_scoped_snapshot_fixture.rs"]
mod fixture;

struct Recorder(mpsc::SyncSender<Event>);
impl ObservabilityPort for Recorder {
    fn observe(&self, event: Event) {
        let _ = self.0.try_send(event);
    }
}

fn trace() -> (OperationTrace<Recorder>, mpsc::Receiver<Event>) {
    let (sender, events) = mpsc::sync_channel(16);
    let context = ObservationContext {
        binding: None,
        instance: 1,
        request: 2,
        attempt: 1,
    };
    (
        OperationTrace::admitted(context, Recorder(sender), Instant::now),
        events,
    )
}

#[test]
fn runtime_failure_cannot_create_or_replace_a_required_audit() {
    let (trace, events) = trace();
    let records = Arc::new(Mutex::new(Vec::new()));
    let source = EnvelopeSource {
        current: Arc::new(Mutex::new(snapshot(
            "example.read",
            CapabilityClass::Inspect,
        ))),
        records: records.clone(),
        drift: false,
        fail_audit: true,
    };
    let owner = Cg09ConnectorAdmission::new(source);
    trace.enter(Operation::Tool).finish(Outcome::Failed);
    drop(trace.enter(Operation::Dispatch));
    let outcomes: Vec<_> = events
        .try_iter()
        .filter_map(|event| event.outcome)
        .collect();
    assert_eq!(outcomes, [Outcome::Failed, Outcome::Unknown]);
    assert!(records.lock().unwrap().is_empty());

    let request = request(ConnectorOperationClass::Read, "example.read");
    let guard = trace.enter(Operation::Handle);
    let failure = owner.authorize(&request, None).unwrap_err();
    guard.finish(Outcome::Returned);
    assert_eq!(failure.effect, ConnectorEffect::NotDispatched);
    assert_eq!(failure.code, ConnectorFailureCode::Unavailable);
    let attempted = records.lock().unwrap();
    assert_eq!(attempted.len(), 1);
    assert_eq!(attempted[0].outcome, ConnectorPolicyOutcome::Allowed);
    assert_eq!(
        events.try_iter().last().unwrap().outcome,
        Some(Outcome::Returned)
    );
}

#[test]
fn delivery_and_allowed_audit_cannot_promote_ack_to_observed_state() {
    let (trace, events) = trace();
    let read = fixture::native_read(
        "read-correlation",
        "private-object-canary",
        "private-revision-canary",
        90,
        BTreeMap::new(),
        vec![(
            fixture::subject("record.value"),
            fixture::string("private-body-canary"),
        )],
    );
    let mut effect = read.request.clone();
    effect.class = ConnectorOperationClass::Mutate;
    effect.capability = CapabilityId::new("snapshot.update").unwrap();
    effect.correlation = text("private-effect-canary");
    effect.execution = text("effect-attempt");
    let mut policy = snapshot(effect.capability.as_str(), CapabilityClass::Mutate);
    policy.step = effect.step.clone();
    policy.consent_receipt = Some(text("private-consent-canary"));
    let current = Arc::new(Mutex::new(policy));
    let records = Arc::new(Mutex::new(Vec::new()));
    let owner = Cg09ConnectorAdmission::new(EnvelopeSource {
        current: current.clone(),
        records: records.clone(),
        drift: false,
        fail_audit: false,
    });
    let dispatch = owner.authorize(&effect, None).unwrap();
    let mut ack = read.observation.clone();
    ack.basis = ConnectorObservationBasis::ProviderAcknowledgement;
    ack.correlation = effect.correlation.clone();
    ack.metadata.execution = effect.execution.clone();
    ack.metadata.effect = ConnectorEffect::Acknowledged;
    let delivery = trace.enter(Operation::Delivery);
    let ack = ConnectorResult::new(&dispatch, ack).unwrap();
    delivery.finish(Outcome::Returned);
    assert_eq!(records.lock().unwrap().len(), 1);
    assert_eq!(ack.diagnostics(), [ResultDiagnostic::AcknowledgementOnly]);
    assert_eq!(ack.batch(), Err(ResultError::Basis));
    assert_eq!(ack.fragments(), Err(ResultError::Basis));

    let mut policy = snapshot(read.request.capability.as_str(), CapabilityClass::Inspect);
    policy.step = read.request.step.clone();
    *current.lock().unwrap() = policy;
    let independent = owner.authorize(&read.request, None).unwrap();
    let mut observed = read.observation;
    observed.basis = ConnectorObservationBasis::IndependentPostEffectRead;
    let mut foreign = effect.clone();
    foreign.target.scope = ContextScopeId::new("other-project").unwrap();
    let mut reused = effect.clone();
    reused.correlation = read.request.correlation.clone();
    for wrong in [foreign, reused] {
        observed.metadata.verifies = Some(wrong);
        assert_eq!(
            ConnectorResult::validate(&independent, &observed),
            Err(ResultError::Basis)
        );
    }
    observed.metadata.verifies = Some(effect);
    let result = ConnectorResult::new(&independent, observed).unwrap();
    assert_eq!(result.batch().unwrap(), read.batch);
    let references = result.fragments().unwrap();
    assert_eq!(references.len(), 1);
    assert!(references[0].is_reference());
    assert_eq!(references[0].scope(), &read.request.target.scope);
    let audits = records.lock().unwrap();
    assert_eq!(audits.len(), 2);
    assert!(
        audits
            .iter()
            .all(|audit| audit.outcome == ConnectorPolicyOutcome::Allowed)
    );
    let captured: Vec<_> = events.try_iter().collect();
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[1].outcome, Some(Outcome::Returned));
    assert!(
        !serde_json::to_string(&captured)
            .unwrap()
            .contains("private-")
    );
}
