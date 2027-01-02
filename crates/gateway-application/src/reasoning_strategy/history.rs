//! Advisory comparison of independently attributed, paired CG-21 outcomes.
use super::*;
use crate::{
    experience_patterns::{
        ExperienceIngestionPort, NormalizedExperience, OutcomeClass, PatternError, PatternLimits,
        inspect_patterns,
    },
    memory::{MemoryApplication, MemoryStore},
};
use gateway_domain::{UnixTimestamp, learning::SituationFingerprint};
use std::collections::BTreeMap;

/// Trusted trace owner. Verify the exact strategy and matched case from the
/// independent run record, including contract version, task, policy revision,
/// output, verification and candidate runtime. Never infer them from hints.
pub trait StrategyTraceSource: ExperienceIngestionPort {
    fn attribution(
        &self,
        record: &NormalizedExperience,
        policy: &StrategyPolicy,
        contract: &ReasoningStrategyContract,
    ) -> Result<(ReferenceId, ReasoningStrategy), PatternError>;
}

/// Operator-approved evaluation cohort for one current situation.
pub struct StrategyHistory<'a, S, P> {
    pub memory: &'a MemoryApplication<S>,
    pub source: &'a P,
    pub situation: &'a SituationFingerprint,
    pub runtime: &'a ReferenceId,
    pub at: UnixTimestamp,
    pub minimum_pairs: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryComparison {
    NoAlternative,
    Unavailable,
    Incomplete,
    Paired {
        pairs: usize,
        primary_successes: usize,
        fallback_successes: usize,
    },
}

impl<S: MemoryStore, P: StrategyTraceSource> StrategyHistory<'_, S, P> {
    fn compare(
        &self,
        policy: &StrategyPolicy,
        contract: &ReasoningStrategyContract,
        fallback: ReasoningStrategy,
    ) -> Result<HistoryComparison, PatternError> {
        const MAX: usize = 64;
        if !(1..=MAX / 2).contains(&self.minimum_pairs) {
            return Err(PatternError::InvalidLimits);
        }
        let report = inspect_patterns(
            self.memory,
            self.source,
            self.situation.scope(),
            self.at,
            PatternLimits {
                max_inputs: MAX,
                max_groups: MAX,
                max_per_group: MAX,
                ..PatternLimits::default()
            },
        )?;
        if report.metrics.rejected_count != 0 || report.metrics.sampled_out_count != 0 {
            return Ok(HistoryComparison::Incomplete);
        }
        let Some(group) = report
            .findings
            .iter()
            .find(|f| &f.runtime == self.runtime && &f.fingerprint == self.situation)
        else {
            return Ok(HistoryComparison::Incomplete);
        };
        let mut cases = BTreeMap::new();
        let mut traces = BTreeSet::new();
        let mut digests = BTreeSet::new();
        let mut successes = [0; 2];
        for record in group.successes.iter().chain(&group.failures) {
            let digest = record
                .basis
                .memory()
                .source_digest
                .as_str()
                .to_ascii_lowercase();
            if !traces.insert(&record.trace) || !digests.insert(digest) {
                return Err(PatternError::DuplicateInput);
            }
            let (case, strategy) = self.source.attribution(record, policy, contract)?;
            if strategy != contract.strategy() && strategy != fallback {
                return Err(PatternError::InvalidExecution);
            }
            let index = usize::from(strategy == fallback);
            let pair = cases.entry(case).or_insert([false; 2]);
            if std::mem::replace(&mut pair[index], true) {
                return Err(PatternError::DuplicateInput);
            }
            successes[index] += usize::from(record.outcome == OutcomeClass::Success);
        }
        if cases.len() < self.minimum_pairs || cases.values().any(|pair| pair != &[true, true]) {
            return Ok(HistoryComparison::Incomplete);
        }
        Ok(HistoryComparison::Paired {
            pairs: cases.len(),
            primary_successes: successes[0],
            fallback_successes: successes[1],
        })
    }
}

impl StrategySession {
    /// Read history only when both contract choices are currently eligible.
    pub fn plan_ranked<S: MemoryStore, P: StrategyTraceSource>(
        &self,
        adapter: &dyn ReasoningAdapter,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
        history: &StrategyHistory<'_, S, P>,
    ) -> Result<(StrategyPlan, HistoryComparison), StrategyDispatchError> {
        let mut comparison = HistoryComparison::NoAlternative;
        let plan = self.plan_with_preference(adapter, evidence, policy, |alternative| {
            comparison = history
                .compare(policy, &self.contract, alternative)
                .unwrap_or(HistoryComparison::Unavailable);
            matches!(comparison, HistoryComparison::Paired {
                primary_successes, fallback_successes, ..
            } if fallback_successes > primary_successes)
        })?;
        Ok((plan, comparison))
    }

    /// Recompute on the current scope and charge the same session.
    pub fn attempt_ranked<S: MemoryStore, P: StrategyTraceSource>(
        &mut self,
        adapter: &dyn ReasoningAdapter,
        step: &BudgetedCompiledStep,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
        history: &StrategyHistory<'_, S, P>,
    ) -> Result<(StrategyPlan, HistoryComparison, StrategyDecision), StrategyDispatchError> {
        if &step.step.basis().scope != history.situation.scope() {
            return Err(StrategyDispatchError::Contract(
                StrategyError::ContextIncomplete,
            ));
        }
        let (plan, comparison) = self.plan_ranked(adapter, evidence, policy, history)?;
        let decision = self.dispatch(adapter, step, evidence, plan.selection.clone())?;
        Ok((plan, comparison, decision))
    }
}
