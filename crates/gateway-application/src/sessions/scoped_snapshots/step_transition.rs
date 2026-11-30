//! Correlate complete data with a host-owned original effect identity.
use super::{CompleteScopedSnapshot, SnapshotError, SnapshotPhase, SnapshotProfileKind};
use crate::{
    closed_loop::{ClosedLoop, LoopRules, VerifiedOutcomeReceipt},
    connectors::{ConnectorObservationBasis, ConnectorOperationClass, ConnectorRequest},
    retained_observations::{RetainedObservationMember, RetainedObservationReadset},
    sessions::SupportedConnectorGoal,
};
use gateway_domain::{ReferenceId, UnixTimestamp, context_content_digest};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedStepSnapshotPair {
    before: CompleteScopedSnapshot,
    after: CompleteScopedSnapshot,
}
impl ScopedStepSnapshotPair {
    /// The caller authenticates the durable effect request and start time.
    /// This checks causal read correlation; goal verification owns satisfaction.
    pub fn validate(
        before: CompleteScopedSnapshot,
        after: CompleteScopedSnapshot,
        effect: &ConnectorRequest,
        started_at: UnixTimestamp,
    ) -> Result<Self, SnapshotError> {
        let first = &before.binding().capture;
        let last = &after.binding().capture;
        if before.binding().phase != SnapshotPhase::Before
            || after.binding().phase != SnapshotPhase::After
            || first.owner != last.owner
            || first.scope != last.scope
            || first.session != last.session
            || first.run != last.run
            || first.step != last.step
            || first.dispatch == last.dispatch
            || first.revision >= last.revision
            || before.universe() != after.universe()
            || before.profile() != after.profile()
            || before.binding().task != after.binding().task
            || effect.task != before.binding().task
            || effect.step != first.step
            || effect.target.scope != first.scope
        {
            return Err(SnapshotError::BindingMismatch);
        }
        if !matches!(
            effect.class,
            ConnectorOperationClass::Mutate | ConnectorOperationClass::Admin
        ) || before
            .acquisitions()
            .iter()
            .any(|read| read.observation.acquired_at > started_at)
            || after.acquisitions().iter().any(|read| {
                let observation = &read.observation;
                observation.basis != ConnectorObservationBasis::IndependentPostEffectRead
                    || observation.metadata.verifies.as_ref() != Some(effect)
                    || observation
                        .metadata
                        .observed_at
                        .is_none_or(|time| time < started_at)
            })
        {
            return Err(SnapshotError::InvalidEvidence);
        }
        Ok(Self { before, after })
    }

    pub fn before(&self) -> &CompleteScopedSnapshot {
        &self.before
    }

    pub fn after(&self) -> &CompleteScopedSnapshot {
        &self.after
    }
}

/// Check retained pairs against the trusted plan's full, canonical step order.
/// A verified history supplies evidence to the goal verifier. It is not a
/// completion receipt.
pub fn validate_step_snapshots(
    goal: &SupportedConnectorGoal,
    pairs: &[ScopedStepSnapshotPair],
) -> Result<(), SnapshotError> {
    if pairs.len() != goal.steps().len() {
        return Err(SnapshotError::BindingMismatch);
    }
    let mut previous = None::<&CompleteScopedSnapshot>;
    let mut dispatches = BTreeSet::new();
    for (step, pair) in goal.steps().iter().zip(pairs) {
        let before = pair.before();
        let after = pair.after();
        let binding = &before.binding().capture;
        if step != &binding.step
            || goal.scope() != &binding.scope
            || !dispatches.insert(&binding.dispatch)
            || !dispatches.insert(&after.binding().capture.dispatch)
        {
            return Err(SnapshotError::BindingMismatch);
        }
        if let Some(prior) = previous {
            let last = &prior.binding().capture;
            if last.owner != binding.owner
                || last.session != binding.session
                || last.run != binding.run
                || last.revision >= binding.revision
            {
                return Err(SnapshotError::BindingMismatch);
            }
            let last_acquired = prior
                .acquisitions()
                .iter()
                .map(|read| read.observation.acquired_at)
                .max();
            let first_observed = before
                .acquisitions()
                .iter()
                .filter_map(|read| read.observation.metadata.observed_at)
                .min();
            if last_acquired
                .zip(first_observed)
                .is_none_or(|(last, first)| last > first)
            {
                return Err(SnapshotError::InvalidEvidence);
            }
        }
        previous = Some(after);
    }
    Ok(())
}

/// Verify the whole goal from the independent final atomic export. The caller
/// authenticates the snapshot and goal definition records before calling.
pub fn verify_atomic_step_goal(
    goal: &SupportedConnectorGoal,
    pairs: &[ScopedStepSnapshotPair],
    now_ms: u64,
    rules: LoopRules,
) -> Result<Option<VerifiedOutcomeReceipt>, SnapshotError> {
    validate_step_snapshots(goal, pairs)?;
    let after = pairs.last().ok_or(SnapshotError::BindingMismatch)?.after();
    super::validation::validate(&after.data, now_ms)?;
    if after.profile().kind != SnapshotProfileKind::AtomicCompleteExport {
        return Err(SnapshotError::ProfileMismatch);
    }
    let [acquisition] = after.acquisitions() else {
        return Err(SnapshotError::ProfileMismatch);
    };
    if goal.observations().iter().any(|mapping| {
        mapping.source() != &acquisition.observation.source
            || mapping.capability() != &acquisition.request.capability
            || mapping.operation_class() != acquisition.request.class
    }) {
        return Err(SnapshotError::BindingMismatch);
    }

    let snapshots = pairs
        .iter()
        .map(|pair| (pair.before().digest(), pair.after().digest()))
        .collect::<Vec<_>>();
    let binding = context_content_digest(
        &serde_json::to_vec(&("cg.scoped-step-goal/1.0", goal.plan(), snapshots))
            .map_err(|_| SnapshotError::InvalidEncoding)?,
    );
    let execution = ReferenceId::new(format!("snapshot-goal-{}", binding.as_str()))
        .map_err(|_| SnapshotError::InvalidEncoding)?;
    let readset = RetainedObservationReadset::new(
        goal.scope().clone(),
        vec![RetainedObservationMember {
            binding,
            version_domain: after.profile().pin.digest.clone(),
            batch: acquisition.batch.clone(),
        }],
    )
    .map_err(|_| SnapshotError::InvalidEvidence)?;
    ClosedLoop::verify_retained(
        execution,
        goal.scope().clone(),
        goal.intent().clone(),
        &readset,
        rules,
    )
    .map_err(|_| SnapshotError::InvalidEvidence)
}
