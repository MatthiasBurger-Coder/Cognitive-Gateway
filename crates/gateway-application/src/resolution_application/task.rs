//! One task step, one current resolver snapshot, no dispatch or authority.
use super::*;
use crate::resolution_candidates::CandidateOutcome;
use gateway_domain::{
    AgentId, CapabilityRequirementId, ExecutionContextId, RequirementCardinality, SkillId, TaskId,
};
use gateway_process::EvidenceTypeId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskCompositionGap {
    StaleBasis,
    StaleRules,
    MissingOutputContract,
    Requirement(CapabilityRequirementId, CandidateOutcome),
    Resolution(ResolutionOutcome),
    Projection(ProjectionProblem),
    OptionalWork,
    ExcessApprovals,
}

/// References to the selected closure only. This is not an execution context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskComposition {
    pub task: TaskId,
    pub agent: AgentId,
    pub skills: Vec<SkillId>,
    pub capabilities: BTreeSet<CapabilityId>,
    pub context: ExecutionContextId,
    pub output: BTreeSet<EvidenceTypeId>,
    pub policy: PolicyId,
    pub decision: ReferenceId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCompositionInspection {
    pub basis: ResolutionBasis,
    pub rule_fingerprint: String,
    pub step: PlanStepId,
    pub composition: Result<TaskComposition, Vec<TaskCompositionGap>>,
}

impl DeclarativeResolutionApplication {
    /// The owner supplies the independent pin, required Process outputs in
    /// rules and current CG-09/CG-10 evidence. Never retry with weaker rules.
    pub fn inspect_task_composition(
        &self,
        port: &impl ResolutionSnapshotPort,
        pinned: &ResolutionInspection,
        rules: &CompositionRules,
        input: ProjectionInputs<'_>,
    ) -> Result<TaskCompositionInspection, ResolutionApplicationError> {
        let resolved = self.resolve_plan(port, rules)?;
        let inspection = self.inspect_resolution(&resolved)?;
        let step = input.step;
        let context = input.context;
        let policy = input.policy;
        let projection = Self::check_projection(&resolved, &inspection, input)?;
        let mut gaps = Vec::new();
        if pinned.basis != inspection.basis {
            gaps.push(TaskCompositionGap::StaleBasis);
        }
        if pinned.rule_fingerprint != inspection.rule_fingerprint {
            gaps.push(TaskCompositionGap::StaleRules);
        }
        let output = rules.processes.output_evidence.get(step);
        if output.is_none_or(BTreeSet::is_empty) {
            gaps.push(TaskCompositionGap::MissingOutputContract);
        }
        let report = &inspection.report;
        if report.outcome != ResolutionOutcome::Resolved
            || projection.status == ProjectionStatus::NoWork
        {
            gaps.push(TaskCompositionGap::Resolution(report.outcome));
            for set in &report.discovery.sets {
                if &set.step == step
                    && set.cardinality == RequirementCardinality::Mandatory
                    && set.outcome != CandidateOutcome::Compatible
                {
                    gaps.push(TaskCompositionGap::Requirement(
                        set.requirement.clone(),
                        set.outcome,
                    ));
                }
            }
        }
        gaps.extend(
            projection
                .problems
                .into_iter()
                .map(TaskCompositionGap::Projection),
        );
        let composition = if gaps.is_empty() {
            let context = context.expect("compatible projection has context");
            let policy = policy.expect("compatible projection has policy");
            let selected = report.alternatives[0]
                .iter()
                .find(|a| &a.step == step)
                .expect("complete plan");
            let contracts = &inspection
                .policy_inputs
                .iter()
                .find(|p| &p.alternative == selected)
                .expect("inspected binding")
                .required_capabilities;
            if policy.approved_capabilities.len() != contracts.len() {
                gaps.push(TaskCompositionGap::ExcessApprovals);
            }
            if report.discovery.sets.iter().any(|set| {
                &set.step == step
                    && selected.chosen.contains_key(&set.requirement)
                    && resolved
                        .snapshot
                        .request()
                        .alternatives()
                        .iter()
                        .find(|group| {
                            &group.step == step && group.members.contains(&set.requirement)
                        })
                        .map_or(set.cardinality, |group| group.cardinality)
                        == RequirementCardinality::Optional
            }) || selected.skills.as_ref().is_some_and(|s| {
                s.rules.roots.iter().any(|(id, cardinality)| {
                    *cardinality == RequirementCardinality::Optional && s.skills.contains(id)
                })
            }) {
                gaps.push(TaskCompositionGap::OptionalWork);
            }
            if gaps.is_empty() {
                Ok(TaskComposition {
                    task: context.task().id().clone(),
                    agent: context.primary_agent_id().clone(),
                    skills: context.skill_ids().to_vec(),
                    capabilities: contracts.keys().cloned().collect(),
                    context: context.id().clone(),
                    output: output.expect("required output").clone(),
                    policy: policy.policy.clone(),
                    decision: policy.decision_reference.clone(),
                })
            } else {
                Err(gaps)
            }
        } else {
            Err(gaps)
        };
        Ok(TaskCompositionInspection {
            basis: inspection.basis,
            rule_fingerprint: inspection.rule_fingerprint,
            step: step.clone(),
            composition,
        })
    }
}
