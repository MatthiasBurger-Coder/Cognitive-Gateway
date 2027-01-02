//! Compare two advisory candidates for one already compiled step.
use super::*;
use crate::{
    context_application::CompiledStep,
    procedure_promotion::{PromotionAuthority, PromotionStore},
    reflex::{ReflexBudget, ReflexEngine, ReflexFailure, ReflexInputs},
};
use gateway_domain::procedure_promotion::ProcedureVersion;

/// Supplied by the admitting host, never deserialized from model output.
pub struct ReflexNomination<'a, A, S, I> {
    pub engine: &'a ReflexEngine<A, S>,
    pub inputs: &'a mut I,
    pub cohort: &'a ReferenceId,
    pub version: &'a ProcedureVersion,
    pub budget: ReflexBudget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewError {
    Strategy(StrategyDispatchError),
    Reflex(ReflexFailure),
}

/// No execution entry point consumes this comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyComparison {
    pub strategy: StrategyPlan,
    pub procedure: ProcedureVersion,
}

impl StrategySession {
    /// A failed nomination returns only its failure. It cannot authorize fallback.
    pub fn compare_reflex<A: PromotionAuthority, S: PromotionStore, I: ReflexInputs>(
        &self,
        step: &CompiledStep,
        adapter: &dyn ReasoningAdapter,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
        nomination: ReflexNomination<'_, A, S, I>,
    ) -> Result<StrategyComparison, PreviewError> {
        let strategy = self
            .plan_adaptive(adapter, evidence, policy)
            .map_err(PreviewError::Strategy)?;
        let remaining = self
            .contract
            .budget()
            .iterations
            .saturating_sub(self.usage.iterations);
        let mut budget = nomination.budget;
        budget.max_iterations = budget
            .max_iterations
            .min(u32::try_from(remaining).unwrap_or(u32::MAX));
        let procedure = nomination
            .engine
            .preview_for_step(nomination.cohort, budget, nomination.inputs, Some(step))
            .map_err(PreviewError::Reflex)?;
        if procedure != *nomination.version {
            return Err(PreviewError::Reflex(ReflexFailure::BindingMismatch));
        }
        Ok(StrategyComparison {
            strategy,
            procedure,
        })
    }
}
