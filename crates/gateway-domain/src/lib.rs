#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    forbid(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)
)]

#[cfg(test)]
extern crate self as gateway_domain;

#[cfg(test)]
mod qualification_tests;

pub mod agent;
pub mod capability;
pub mod capability_requirements;
pub mod catalog_source;
mod cg06_serialization;
pub mod cognitive_routing;
pub mod comparison;
pub mod constraint;
pub mod declarative_context;
pub mod definition_contract;
pub mod definitions;
pub mod delta;
pub mod evaluation;
pub mod execution_context;
pub mod execution_context_v2;
pub mod execution_profile;
pub mod explainability;
pub mod grounding;
pub mod identifiers;
pub mod intent;
pub mod interpretation;
pub mod invocation_resilience;
pub mod knowledge_graph;
pub mod learning;
pub mod memory;
pub mod normalization;
pub mod observation;
pub mod offline_learning;
pub mod operating_mode;
mod plan_graph;
pub mod planner;
pub mod planning;
pub mod planning_input;
pub mod planning_serialization;
pub mod planning_validation;
pub mod policy;
pub mod procedure_evaluation;
pub mod procedure_promotion;
pub mod quality;
pub mod reasoning_strategy;
pub mod relationships;
pub mod retrieval;
pub mod retrieval_plane;
pub mod semantic_epistemic;
pub mod semantic_output;
pub mod semantic_resolution;
pub mod semantic_task;
pub mod serialization;
pub mod situation;
pub mod skill;
pub mod state;
pub mod task;
pub mod validation;
pub mod version;
pub mod workflow;

pub use agent::AgentDefinition;
pub use capability::{Capability, CapabilityClass, CapabilityContract, CapabilityDefinition};
pub use capability_requirements::{
    CAPABILITY_REQUIREMENTS_VERSION, CapabilityBinding, CapabilityDerivation,
    CapabilityRequirementDerivation, CapabilityRequirementDiagnostic,
    CapabilityRequirementDiagnosticCode, CapabilityRequirementRules,
    derive_capability_requirements,
};
pub use cg06_serialization::DeclarativeContextSituationDocument;
pub use comparison::{
    COMPARISON_SEMANTICS_VERSION, ComparisonOutcome, ComparisonReasonCode, ComparisonResult,
    ComparisonRules, ComparisonSemanticsVersion, ComparisonTarget, ComparisonTrace,
    compare_condition, compare_desired_condition, compare_desired_state,
};
pub use constraint::{Constraint, ConstraintDefinition, ConstraintKind};
pub use declarative_context::{
    CurrentState, DECLARATIVE_CONTEXT_IR_VERSION, DeclarativeContext, DeclarativeContextVersion,
    ObservedState, Situation,
};
pub use definition_contract::{
    AgentDefinitionDocument, DEFINITION_SCHEMA_VERSION, DefinitionKind, SkillDefinitionDocument,
    VersionedAgentDefinition, VersionedSkillDefinition,
};
pub use definitions::DefinitionCatalog;
pub use delta::{
    DELTA_DERIVATION_VERSION, DeltaDerivation, DeltaDerivationRules, derive_delta,
    derive_delta_with_comparison, derive_delta_with_rules,
};
pub use explainability::{
    PLAN_EXPLAINABILITY_VERSION, PlanExplanation, PlanExplanationEntry, explain_plan,
};
pub use intent::{
    AcceptanceCriterion, ComparisonOperator, ConditionExpression, DecimalValue,
    DeclarativeConstraint, DesiredCondition, DesiredState, DesiredSubject, DesiredValue, Intent,
    OriginalInput, SubjectPath, SymbolValue, TypedValue, ValueKind,
};
pub use normalization::{
    NormalizationDiagnostic, NormalizationInput, NormalizationReasonCode, NormalizedClaim,
    NormalizedStateEntry, StateLineage, StateStatus, normalize_current_state,
};
pub use planner::{
    DETERMINISTIC_PLANNER_VERSION, PlannerDecision, PlannerDiagnostic, PlannerDiagnosticCode,
    PlannerResult, PlannerRuleCode, PlannerRules, derive_plan, plan, plan_from_capabilities,
    plan_from_capability_derivation,
};
pub use planning_validation::{
    PLANNING_VALIDATION_VERSION, PlanningValidationDiagnostic, PlanningValidationDiagnosticCode,
    PlanningValidationReport, validate_plan, validate_planner_result,
};
pub use policy::PolicyDefinition;
pub use quality::{
    Confidence, ConflictStatus, FreshnessPolicy, FreshnessStatus, QualityMetadata,
    SensitivityClass, TrustClass, Uncertainty, UnixTimestamp, ValidityInterval, evaluate_freshness,
};
pub use reasoning_strategy::*;
pub use retrieval::{KnowledgeProvenance, KnowledgeQuery, RetrievedKnowledge};
pub use retrieval_plane::*;
pub use serialization::SerializationError;
pub use situation::{
    ASSESSMENT_RULE_VERSION, Assessment, AssessmentBasis, AssessmentConclusion, AssessmentKind,
    AssessmentOrigin, AssessmentReasonCode, AssessmentRuleContract, AssessmentRuleVersion,
    AssessmentStatus, BasisReferences, ExplainabilityItem, ExplainabilityTrace,
    QualitativeLikelihood, ReasonCode, Risk, RiskBasis, RiskCategory, RiskLikelihood, RiskOrigin,
    RiskReasonCode, RiskSeverity, RiskStatus, SituationAssemblyInput, SituationDiagnostic,
    SituationDiagnosticCode, SituationReference, assemble_situation,
};
pub use skill::SkillDefinition;
pub use workflow::WorkflowDefinition;

pub use execution_context::{ExecutionContext, ExecutionContextIR, ExecutionContextIr};
pub use execution_context_v2::{
    ExecutionContextIRV2, ExecutionProjectionIssue, ExecutionProjectionStatus,
};
pub use execution_profile::ExecutionProfile;
pub use identifiers::{
    AcceptanceCriterionId, AgentId, AssessmentId, AssessmentRuleId, CapabilityConstraint,
    CapabilityDomain, CapabilityId, CapabilityInputKind, CapabilityOutputKind,
    CapabilityPrecondition, CapabilityRequirementId, CapabilityTag, ConditionId, ConstraintId,
    ContextCacheEntryId, ContextScopeId, CurrentStateId, DeclarativeContextId, DeltaId,
    DeltaItemId, DesiredStateId, EvidenceId, ExecutionContextId, ExecutionRuntimeId, FactId,
    IntentId, ObservationId, ObservedStateId, PlanId, PlanStepId, PlanningInputId, PolicyId,
    ProvenanceId, ReferenceId, RiskId, RuntimeId, SituationId, SkillId, SourceId, TaskId,
    WorkflowId,
};
pub use observation::{
    AssertionPolarity, ContentDigest, Evidence, EvidenceContent, EvidenceKind, EvidenceLink,
    EvidenceRelation, Fact, Observation, ObservationEvidenceSet, Provenance, SourceKind,
    SourceTimestamp,
};
pub use operating_mode::OperatingMode;
pub use planning::{
    CapabilityRequirement, DECLARATIVE_PLANNING_IR_VERSION, Delta, DeltaBasis, DeltaItem,
    DeltaKind, DeltaReasonCode, LifecycleRequirement, LifecycleRequirementKind, Plan,
    PlanCondition, PlanStep, PlanStepKind, PlanningIrVersion, RequiredOutcome, RequiredOutcomeKind,
    RequirementCardinality,
};
pub use planning_input::{
    FreshnessRequirement, InformationRequirements, PLANNING_INPUT_VERSION, PlanningInput,
    PlanningInputCompletion, PlanningInputKind, PlanningInputRules, PlanningInputVerification,
    derive_planning_input, derive_planning_inputs,
};
pub use state::{
    BlockerState, ExecutionState, GateState, WorkflowState, validate_mode_and_profile,
};
pub use task::{TaskClassification, TaskConfidence, TaskDescriptor};
pub use validation::{NonEmptyText, ValidationError};
pub use version::SchemaVersion;

pub mod worker_fabric;

pub use semantic_task::{
    ResolvedReference, SEMANTIC_TASK_IR_VERSION, SemanticAssumption, SemanticGoal,
    SemanticInputValue, SemanticOutputContract, SemanticReferenceBinding,
    SemanticReferenceValidator, SemanticTarget, SemanticTaskData, SemanticTaskIR,
    SemanticTaskInput, SemanticTaskType, SemanticVerificationCheck, SemanticVerificationContract,
    TargetKind,
};

pub use semantic_resolution::{
    KnowledgeGap, KnowledgeGapSubject, KnowledgeResolutionClass, ResolutionCandidate,
    ResolutionCandidates, ResolutionFailure, SemanticFieldRequirement, SemanticGapReason,
    SemanticResolution, SemanticResolutionState,
};

pub mod context_planning;
pub use context_planning::*;

pub mod example_selection;
pub use example_selection::*;

pub mod model_invocation;

pub mod prompt_rendering;

pub mod prompt_ir;

pub mod output_parsing;
pub mod output_verification;

pub mod invocation_qualification;
