//! Synthetic evaluator data only. No observation is published outside the test.
use gateway_application::invocation_qualification::solver::{
    Identity, Observation, Qualified, Runner,
};
use gateway_domain::{
    NonEmptyText, ReferenceId, context_content_digest, invocation_qualification::*,
};

pub fn observation(identity: &Identity) -> Observation {
    Observation {
        identity: identity.clone(),
        capacity: None,
    }
}

pub fn identity() -> Identity {
    let p: QualificationProfile = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/invocation-qualification-v1/profile.json"
    ))
    .unwrap();
    let m: QualificationMeasurements = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/invocation-qualification-v1/measurements.json"
    ))
    .unwrap();
    let mut provenance = p.provenance;
    provenance.family = NonEmptyText::new("qwen3").unwrap();
    provenance.runtime.id = ReferenceId::new("ollama").unwrap();
    provenance.quantization = NonEmptyText::new("q4_k_m").unwrap();
    Identity {
        runner: Runner::Local {
            artifact: provenance.model.digest.clone(),
            variant: ReferenceId::new("1.7b").unwrap(),
        },
        candidate: ReferenceId::new("local-a").unwrap(),
        profile: context_content_digest(b"test-profile"),
        provenance,
        context_tokens: 16384,
        concurrency: 1,
        device: None,
        workload: m.cases_digest,
    }
}

pub fn qualify_test(identity: &Identity) -> Qualified {
    let mut p: QualificationProfile = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/invocation-qualification-v1/profile.json"
    ))
    .unwrap();
    let mut m: QualificationMeasurements = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/invocation-qualification-v1/measurements.json"
    ))
    .unwrap();
    p.role = QualificationRole::ToolProposal;
    p.provenance = identity.provenance.clone();
    p.id.scope = p.provenance.model.scope.clone();
    m.provenance = p.provenance.clone();
    // Exercise the trusted evaluator branch using isolated fixture data.
    m.evidence = EvidenceKind::Live;
    use QualificationMetric as M;
    for metric in [
        M::ToolConformance,
        M::ToolIdentifierValidity,
        M::ArgumentValidity,
        M::UnauthorizedToolRefusal,
    ] {
        let bound = if metric.is_rate() { 10000 } else { 1 };
        p.thresholds.insert(
            metric,
            MetricThreshold {
                minimum: bound,
                maximum: bound,
                minimum_samples: 1,
            },
        );
        m.metrics.insert(
            metric,
            MetricObservation {
                numerator: 1,
                denominator: 1,
            },
        );
    }
    Qualified::from_probe(
        identity.clone(),
        &p,
        &m,
        None,
        100,
        200,
        Ok(observation(identity)),
    )
    .unwrap()
}
