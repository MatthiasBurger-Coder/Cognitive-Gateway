use gateway_application::reasoning_strategy::{
    ReasoningAdapter, StrategyAttempt, StrategyAttemptFailure, StrategyDecision,
    StrategyDispatchError, StrategyHandoff, select_strategy,
};
use gateway_domain::{
    EvidenceId, ExecutionContextId, ReasoningCapability as Capability,
    ReasoningStrategy as Strategy, ReasoningStrategyContract, ReferenceId, StrategyBudget,
    StrategyError, StrategyFallback, StrategyUsage, SufficiencyAssessment, SufficiencyFinding,
    VerificationExpectation,
};
use std::collections::{BTreeMap, BTreeSet};

struct Available;
impl ReasoningAdapter for Available {
    fn supported_strategies(&self) -> BTreeSet<Strategy> {
        BTreeSet::from([Strategy::Direct, Strategy::MultiPass, Strategy::PlanExecute])
    }
    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::from([Capability::MultiplePasses, Capability::Planning])
    }
    fn attempt(&self, _: StrategyHandoff<'_>) -> Result<StrategyAttempt, StrategyAttemptFailure> {
        panic!("preview must never dispatch")
    }
}

#[test]
fn adaptive_selection_replays_and_only_degrades_to_declared_eligible_fallback() {
    use gateway_application::reasoning_strategy::{
        StrategyEligibility, StrategyPolicy, StrategyRequirements, StrategySession,
    };
    use gateway_domain::cognitive_routing::{PrivacyBoundary, TaskClass};

    let session = StrategySession::new(multi(
        Some(StrategyFallback {
            strategy: Strategy::Direct,
            reason: "single pass allowed".into(),
        }),
        VerificationExpectation::EvidenceBacked,
    ));
    let requirement = StrategyRequirements {
        tasks: BTreeSet::from([TaskClass::Reasoning]),
        privacy: PrivacyBoundary::OnDevice,
        cost: 0,
        latency_ms: 10,
        tokens: 20,
        retrieval_rounds: 0,
    };
    let mut policy = StrategyPolicy {
        revision: ReferenceId::new("policy-1").unwrap(),
        task: TaskClass::Reasoning,
        max_privacy: PrivacyBoundary::OnDevice,
        cost_unit: "microcredits".into(),
        approved: Available
            .supported_strategies()
            .into_iter()
            .map(|s| (s, requirement.clone()))
            .collect(),
    };
    let sufficient = evidence(&[SufficiencyFinding::Sufficient]);
    let plan = |p: &StrategyPolicy| session.plan_adaptive(&Available, &sufficient, p);
    let first = plan(&policy).unwrap();
    assert_eq!(first, plan(&policy).unwrap());
    assert_eq!(first.policy_revision, policy.revision);
    assert_eq!(first.version, "1.0");
    assert_eq!(first.primary, StrategyEligibility::Eligible);
    assert_eq!(first.selection.selected, Strategy::MultiPass);
    let missing = session
        .plan_adaptive(&DirectOnly, &sufficient, &policy)
        .unwrap();
    assert_eq!(missing.primary, StrategyEligibility::Unsupported);
    assert_eq!(missing.selection.selected, Strategy::Direct);
    assert_eq!(
        missing.selection.fallback_reason.as_deref(),
        Some("single pass allowed")
    );
    for (requirements, reason) in [
        (
            StrategyRequirements {
                tasks: BTreeSet::new(),
                ..requirement.clone()
            },
            StrategyEligibility::TaskMismatch,
        ),
        (
            StrategyRequirements {
                privacy: PrivacyBoundary::External,
                ..requirement.clone()
            },
            StrategyEligibility::Privacy,
        ),
        (
            StrategyRequirements {
                latency_ms: 11,
                ..requirement.clone()
            },
            StrategyEligibility::OverBudget,
        ),
        (
            StrategyRequirements {
                cost: 1,
                ..requirement.clone()
            },
            StrategyEligibility::OverBudget,
        ),
        (
            StrategyRequirements {
                tokens: 0,
                ..requirement.clone()
            },
            StrategyEligibility::InvalidEstimate,
        ),
    ] {
        policy.approved.insert(Strategy::MultiPass, requirements);
        let fallback = plan(&policy).unwrap();
        assert_eq!(fallback.primary, reason);
        assert_eq!(fallback.selection.selected, Strategy::Direct);
    }
    policy.approved.remove(&Strategy::MultiPass);
    assert_eq!(
        plan(&policy).unwrap().primary,
        StrategyEligibility::Unapproved
    );
    let conflict = evidence(&[
        SufficiencyFinding::Sufficient,
        SufficiencyFinding::Conflicting,
    ]);
    assert_eq!(
        session.plan_adaptive(&Available, &conflict, &policy),
        Err(StrategyDispatchError::Contract(
            StrategyError::InsufficientEvidence
        ))
    );
    policy.approved.remove(&Strategy::Direct);
    assert_eq!(
        plan(&policy),
        Err(StrategyDispatchError::Contract(
            StrategyError::IncompatibleFallback
        ))
    );
    policy.cost_unit = "unknown".into();
    assert_eq!(
        plan(&policy),
        Err(StrategyDispatchError::Contract(
            StrategyError::InvalidBudget
        ))
    );
    assert_eq!(session.usage(), &StrategyUsage::default());
}

struct DirectOnly;
impl ReasoningAdapter for DirectOnly {
    fn supported_strategies(&self) -> BTreeSet<Strategy> {
        BTreeSet::from([Strategy::Direct])
    }
    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }
    fn attempt(&self, _: StrategyHandoff<'_>) -> Result<StrategyAttempt, StrategyAttemptFailure> {
        panic!("unsupported strategy must not dispatch")
    }
}

fn evidence(findings: &[SufficiencyFinding]) -> SufficiencyAssessment {
    SufficiencyAssessment {
        state: findings[0],
        findings: findings.iter().copied().collect(),
        accepted: BTreeSet::new(),
        rejected: BTreeSet::new(),
        rejection_reasons: BTreeMap::new(),
        validated_evidence: BTreeSet::new(),
        missing_evidence: BTreeSet::new(),
        missing_provenance: BTreeSet::new(),
        missing_evidence_count: 0,
    }
}

fn multi(
    fallback: Option<StrategyFallback>,
    verification: VerificationExpectation,
) -> ReasoningStrategyContract {
    ReasoningStrategyContract::new(
        Strategy::MultiPass,
        BTreeSet::from([Capability::MultiplePasses]),
        "application/json".into(),
        verification,
        StrategyBudget {
            iterations: 2,
            retrieval_rounds: 0,
            cost: 0,
            cost_unit: "microcredits".into(),
            latency_ms: 10,
            tokens: 20,
        },
        fallback,
        "1.0",
    )
    .unwrap()
}

#[test]
fn direct_only_adapter_requires_explicit_fallback() {
    let sufficient = evidence(&[SufficiencyFinding::Sufficient]);
    assert_eq!(
        select_strategy(
            &DirectOnly,
            &multi(None, VerificationExpectation::None),
            &sufficient
        ),
        Err(StrategyDispatchError::Contract(
            StrategyError::UnsupportedStrategy
        ))
    );
    let contract = multi(
        Some(StrategyFallback {
            strategy: Strategy::Direct,
            reason: "single attempt acceptable".into(),
        }),
        VerificationExpectation::None,
    );
    let selection = select_strategy(&DirectOnly, &contract, &sufficient).unwrap();
    assert_eq!(selection.selected, Strategy::Direct);
    assert_eq!(
        selection.fallback_reason.as_deref(),
        Some("single attempt acceptable")
    );
}

#[test]
fn evidence_failures_stay_visible_even_with_declared_fallback() {
    let contract = multi(
        Some(StrategyFallback {
            strategy: Strategy::Direct,
            reason: "single attempt acceptable".into(),
        }),
        VerificationExpectation::EvidenceBacked,
    );
    for finding in [
        SufficiencyFinding::Insufficient,
        SufficiencyFinding::Conflicting,
        SufficiencyFinding::Stale,
        SufficiencyFinding::Contaminated,
        SufficiencyFinding::BudgetExhausted,
    ] {
        let assessment = evidence(&[SufficiencyFinding::Sufficient, finding]);
        assert_eq!(
            select_strategy(&DirectOnly, &contract, &assessment),
            Err(StrategyDispatchError::Contract(
                StrategyError::InsufficientEvidence
            ))
        );
    }
}

#[test]
fn public_trace_contains_only_decisions_references_and_usage() {
    let contract = multi(
        Some(StrategyFallback {
            strategy: Strategy::Direct,
            reason: "single attempt acceptable".into(),
        }),
        VerificationExpectation::None,
    );
    let selection = select_strategy(
        &DirectOnly,
        &contract,
        &evidence(&[SufficiencyFinding::Sufficient]),
    )
    .unwrap();
    let decision = StrategyDecision {
        selection,
        context_id: ExecutionContextId::new("context-1").unwrap(),
        output_reference: ReferenceId::new("output-1").unwrap(),
        provenance_references: BTreeSet::from([ReferenceId::new("evidence-1").unwrap()]),
        validated_evidence: BTreeSet::from([EvidenceId::new("evidence-1").unwrap()]),
        evidence_findings: BTreeSet::from([SufficiencyFinding::Sufficient]),
        cumulative_usage: StrategyUsage {
            iterations: 1,
            ..StrategyUsage::default()
        },
    };
    let value: serde_json::Value = serde_json::from_str(&decision.to_json().unwrap()).unwrap();
    assert_eq!(value["selected"], "DIRECT");
    assert_eq!(value["context_id"], "context-1");
    assert_eq!(value["validated_evidence"][0], "evidence-1");
    assert_eq!(value["fallback_reason"], "single attempt acceptable");
    assert_eq!(value["provenance_references"][0], "evidence-1");
    assert!(value.get("reasoning").is_none());
}
