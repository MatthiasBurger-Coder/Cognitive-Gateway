//! Host policy for one authorized step. No model selection or authority changes.
use super::*;
use gateway_domain::{
    REASONING_STRATEGY_VERSION,
    cognitive_routing::{PrivacyBoundary, TaskClass},
};
use std::collections::BTreeMap;

/// Conservative requirements supplied by the approved strategy policy.
/// One iteration is charged by StrategySession itself.
#[derive(Debug, Clone)]
pub struct StrategyRequirements {
    pub tasks: BTreeSet<TaskClass>,
    pub privacy: PrivacyBoundary,
    pub cost: u64,
    pub latency_ms: u64,
    pub tokens: u64,
    pub retrieval_rounds: u64,
}

/// The admitting host owns this snapshot. No deserialization from agent replies.
pub struct StrategyPolicy {
    pub revision: ReferenceId,
    pub task: TaskClass,
    pub max_privacy: PrivacyBoundary,
    pub cost_unit: String,
    pub approved: BTreeMap<ReasoningStrategy, StrategyRequirements>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyEligibility {
    Eligible,
    Unapproved,
    Unsupported,
    MissingCapability,
    TaskMismatch,
    Privacy,
    InvalidEstimate,
    OverBudget,
    LowerHistoricalSuccess,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyPlan {
    pub version: &'static str,
    pub policy_revision: ReferenceId,
    pub selection: StrategySelection,
    /// When the contract falls back, this explains why the primary was removed.
    pub primary: StrategyEligibility,
    pub prior_usage: StrategyUsage,
}

impl StrategySession {
    /// Deterministic preview. A preview is never accepted as dispatch input.
    pub fn plan_adaptive(
        &self,
        adapter: &dyn ReasoningAdapter,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
    ) -> Result<StrategyPlan, StrategyDispatchError> {
        self.plan_with_preference(adapter, evidence, policy, |_| false)
    }

    pub(super) fn plan_with_preference(
        &self,
        adapter: &dyn ReasoningAdapter,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
        prefer_fallback: impl FnOnce(ReasoningStrategy) -> bool,
    ) -> Result<StrategyPlan, StrategyDispatchError> {
        if self.terminal {
            return Err(StrategyDispatchError::Terminal);
        }
        let budget = self.contract.budget();
        if policy.cost_unit != budget.cost_unit {
            return Err(StrategyDispatchError::Contract(
                StrategyError::InvalidBudget,
            ));
        }
        // Every admissible mechanism needs an iteration, latency and tokens.
        // Report exhaustion before removing candidates for incompatibility.
        if self.usage.iterations >= budget.iterations
            || self.usage.latency_ms >= budget.latency_ms
            || self.usage.tokens >= budget.tokens
        {
            return Err(StrategyDispatchError::Contract(
                StrategyError::BudgetExceeded,
            ));
        }
        if evidence.state != SufficiencyFinding::Sufficient
            || evidence.findings != BTreeSet::from([SufficiencyFinding::Sufficient])
            || !evidence.missing_evidence.is_empty()
            || !evidence.missing_provenance.is_empty()
            || evidence.missing_evidence_count != 0
        {
            return Err(StrategyDispatchError::Contract(
                StrategyError::InsufficientEvidence,
            ));
        }
        let supported = adapter.supported_strategies();
        let capabilities = adapter.capabilities();
        let requested = self.contract.strategy();
        let eligibility = |strategy: ReasoningStrategy| {
            use StrategyEligibility::*;
            let Some(requirements) = policy.approved.get(&strategy) else {
                return Unapproved;
            };
            if !supported.contains(&strategy) {
                return Unsupported;
            }
            if strategy == requested
                && !self
                    .contract
                    .required_capabilities()
                    .is_subset(&capabilities)
                || strategy
                    .required_capability()
                    .is_some_and(|c| !capabilities.contains(&c))
            {
                return MissingCapability;
            }
            if !requirements.tasks.contains(&policy.task) {
                return TaskMismatch;
            }
            if requirements.privacy > policy.max_privacy {
                return Privacy;
            }
            if requirements.tokens == 0
                || requirements.latency_ms == 0
                || (strategy == ReasoningStrategy::RetrievalAssisted
                    && requirements.retrieval_rounds == 0)
            {
                return InvalidEstimate;
            }
            let estimate = StrategyUsage {
                iterations: 1,
                retrieval_rounds: requirements.retrieval_rounds,
                cost: requirements.cost,
                latency_ms: requirements.latency_ms,
                tokens: requirements.tokens,
            };
            if self.usage.checked_add(&estimate, budget).is_err() {
                return OverBudget;
            }
            Eligible
        };
        let primary = eligibility(requested);
        let mut eligible: BTreeSet<_> = policy
            .approved
            .keys()
            .copied()
            .filter(|s| eligibility(*s) == StrategyEligibility::Eligible)
            .collect();
        // CG-20C alone can choose a fallback and check its retained capabilities.
        let mut selection = select_supported(&self.contract, evidence, &eligible, &capabilities)?;
        let mut primary = primary;
        if eligible.remove(&requested)
            && let Ok(alternative) =
                select_supported(&self.contract, evidence, &eligible, &capabilities)
            && prefer_fallback(alternative.selected)
        {
            selection = alternative;
            primary = StrategyEligibility::LowerHistoricalSuccess;
        }
        Ok(StrategyPlan {
            version: REASONING_STRATEGY_VERSION,
            policy_revision: policy.revision.clone(),
            selection,
            primary,
            prior_usage: self.usage.clone(),
        })
    }

    /// Re-evaluate the current snapshot before the existing charged handoff.
    pub fn attempt_adaptive(
        &mut self,
        adapter: &dyn ReasoningAdapter,
        step: &BudgetedCompiledStep,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
    ) -> Result<(StrategyPlan, StrategyDecision), StrategyDispatchError> {
        let plan = self.plan_adaptive(adapter, evidence, policy)?;
        let decision = self.dispatch(adapter, step, evidence, plan.selection.clone())?;
        Ok((plan, decision))
    }
}
