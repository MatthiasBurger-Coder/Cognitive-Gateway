//! Advisory comparison of independently attributed, paired CG-21 outcomes.
use super::*;
use crate::{
    evaluation::{CuratedSnapshot, ExportError, revalidate_snapshot},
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

    /// Only independently verified measurements for this exact execution.
    /// Cost uses the policy unit. Missing observations stay unknown.
    fn measurements(
        &self,
        _record: &NormalizedExperience,
        _policy: &StrategyPolicy,
    ) -> Result<ReplayMeasurements, PatternError> {
        Ok(ReplayMeasurements::default())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplayMeasurements {
    pub cost: Option<u64>,
    pub latency_ms: Option<u64>,
    pub recurrence: Option<bool>,
}

/// Retained by the evaluation owner before running the comparison.
pub struct StrategyReplayPin {
    pub snapshot_digest: String,
    pub runtime: ReferenceId,
    pub situation: SituationFingerprint,
    pub minimum_pairs: usize,
    pub contract: ReasoningStrategyContract,
    pub baseline: StrategyPlan,
    /// Matched case -> [contract primary memory ID, fallback memory ID].
    pub pairs: BTreeMap<ReferenceId, [ReferenceId; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyReplay {
    pub baseline_version: &'static str,
    pub candidate_version: &'static str,
    pub snapshot_digest: String,
    pub source_revision: String,
    pub baseline: StrategyPlan,
    pub candidate: StrategyPlan,
    pub restored: StrategyPlan,
    pub comparison: HistoryComparison,
    /// Memory IDs join to the pinned case map. No raw execution payloads.
    pub observations: BTreeMap<ReferenceId, (OutcomeClass, ReplayMeasurements)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrategyReplayError {
    InvalidPin,
    Snapshot(ExportError),
    Planning(StrategyDispatchError),
    Feedback(PatternError),
    Incomplete,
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

impl HistoryComparison {
    fn prefers_fallback(&self) -> bool {
        matches!(self, Self::Paired {
            primary_successes, fallback_successes, ..
        } if fallback_successes > primary_successes)
    }
}

struct ReplayCheck<'a> {
    snapshot: &'a CuratedSnapshot,
    pin: &'a StrategyReplayPin,
    observations: BTreeMap<ReferenceId, (OutcomeClass, ReplayMeasurements)>,
}

impl<S: MemoryStore, P: StrategyTraceSource> StrategyHistory<'_, S, P> {
    fn compare(
        &self,
        policy: &StrategyPolicy,
        contract: &ReasoningStrategyContract,
        fallback: ReasoningStrategy,
        mut replay: Option<&mut ReplayCheck<'_>>,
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
        if let Some(check) = &replay {
            let mut rows: Vec<_> = group
                .successes
                .iter()
                .chain(&group.failures)
                .map(|r| r.basis.memory())
                .collect();
            rows.sort_by(|a, b| a.id.cmp(&b.id));
            if report.metrics.eligible_count != rows.len()
                || !rows
                    .into_iter()
                    .eq(check.snapshot.items.iter().map(|item| &item.eligibility))
            {
                return Ok(HistoryComparison::Incomplete);
            }
        }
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
            if let Some(check) = &mut replay {
                let id = &record.basis.memory().id;
                if check.pin.pairs.get(&case).map(|ids| &ids[index]) != Some(id) {
                    return Err(PatternError::InvalidExecution);
                }
                let metrics = self.source.measurements(record, policy)?;
                check
                    .observations
                    .insert(id.clone(), (record.outcome, metrics));
            }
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
    /// Offline comparison only. Recompute the static choice on this same
    /// session before and after previewing the candidate. Never dispatch.
    pub fn replay_ranking<S: MemoryStore, P: StrategyTraceSource>(
        &self,
        adapter: &dyn ReasoningAdapter,
        evidence: &SufficiencyAssessment,
        policy: &StrategyPolicy,
        history: &StrategyHistory<'_, S, P>,
        snapshot: &CuratedSnapshot,
        pin: &StrategyReplayPin,
    ) -> Result<StrategyReplay, StrategyReplayError> {
        use StrategyReplayError::*;
        if snapshot.scope != *history.situation.scope()
            || snapshot.generated_at > history.at
            || snapshot.source_revision.trim().is_empty()
            || pin.snapshot_digest != snapshot.digest
            || &pin.runtime != history.runtime
            || &pin.situation != history.situation
            || pin.minimum_pairs != history.minimum_pairs
            || pin.contract != self.contract
            || !(1..=32).contains(&pin.pairs.len())
            || snapshot.items.len() != 2 * pin.pairs.len()
            || snapshot.items.iter().any(|item| item.outcome.is_none())
        {
            return Err(InvalidPin);
        }
        let baseline = self
            .plan_adaptive(adapter, evidence, policy)
            .map_err(Planning)?;
        if baseline != pin.baseline || baseline.primary != StrategyEligibility::Eligible {
            return Err(InvalidPin);
        }
        let mut check = ReplayCheck {
            snapshot,
            pin,
            observations: BTreeMap::new(),
        };
        let mut comparison = Err(Incomplete);
        let candidate = self
            .plan_with_preference(adapter, evidence, policy, |alternative| {
                comparison = revalidate_snapshot(history.memory, snapshot, history.at)
                    .map_err(Snapshot)
                    .and_then(|()| {
                        history
                            .compare(policy, &self.contract, alternative, Some(&mut check))
                            .map_err(Feedback)
                    });
                comparison
                    .as_ref()
                    .is_ok_and(HistoryComparison::prefers_fallback)
            })
            .map_err(Planning)?;
        let comparison = comparison?;
        if !matches!(comparison, HistoryComparison::Paired { .. }) {
            return Err(Incomplete);
        }
        let restored = self
            .plan_adaptive(adapter, evidence, policy)
            .map_err(Planning)?;
        if restored != baseline {
            return Err(InvalidPin);
        }
        revalidate_snapshot(history.memory, snapshot, history.at).map_err(Snapshot)?;
        Ok(StrategyReplay {
            baseline_version: "static/v1",
            candidate_version: "paired-success/v1",
            snapshot_digest: snapshot.digest.clone(),
            source_revision: snapshot.source_revision.clone(),
            baseline,
            candidate,
            restored,
            comparison,
            observations: check.observations,
        })
    }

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
                .compare(policy, &self.contract, alternative, None)
                .unwrap_or(HistoryComparison::Unavailable);
            comparison.prefers_fallback()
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
