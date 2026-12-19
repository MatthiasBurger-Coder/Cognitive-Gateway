//! Installed model proposals from the session owner's retained Before.
mod effect_transport;
use super::{
    ObservedGoalRuntime,
    claim::GoalClaim,
    definitions::{ReadonlyDefinitions, References},
    metadata,
};
use crate::{
    mcp_client::mapping::discovery_schema_digest,
    model_adapters::{AdapterKind, AdapterRenderer, HttpModelAdapter},
};
use gateway_application::{
    closed_loop::LoopDecision,
    codex::RequestContext,
    connector_manifest::InventoryKind,
    invocation_resilience::{InvocationAttemptResult, InvocationRun},
    model_invocation::{PreparedModelInvocation, prepare_model_invocation},
    output_parsing::parse_invocation_output,
    output_verification::{
        ConstraintReport, OutputVerificationPort, ParsedOutput, VerifiedOutput, verify_output,
    },
    prompt_ir::{InvocationAdmissionPort, InvocationIr, admit_invocation_ir, render_invocation_ir},
    prompt_rendering::{PromptRendererPort, TokenCountRequest, TokenizerPort, ToolDefinition},
    sessions::{scoped_snapshots::CompleteScopedSnapshot, *},
};
use gateway_context::*;
use gateway_domain::{
    cognitive_routing::{PrivacyBoundary, TaskClass},
    invocation_resilience::InvocationRunLimits,
    model_invocation::*,
    output_verification::{OutputProposalData, OutputReference, VerificationError},
    prompt_ir::InvocationIrError,
    prompt_rendering::*,
    semantic_output::*,
    *,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
    time::Instant,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::local_sessions) struct ModelAdmission {
    endpoint: String,
    output: OutputContract,
    provider: ModelProvider,
    capability: ModelCapability,
    health: ModelRuntimeStatus,
    generation: GenerationProfile,
    limits: InvocationRunLimits,
    /// Host-attested price ceiling in the immutable session ledger's unit.
    /// Missing pricing contracts can be replayed as data but cannot invoke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_unit: Option<ReferenceId>,
    tools: BTreeMap<CapabilityId, Value>,
}

fn invalid<T, E>(result: Result<T, E>) -> Result<T, SessionError> {
    result.map_err(|_| SessionError::InvalidInput)
}
fn reference(value: &str) -> ReferenceId {
    ReferenceId::new(value).expect("valid static reference")
}
fn bytes(value: &impl Serialize) -> Result<Vec<u8>, SessionError> {
    invalid(serde_json::to_vec(value))
}
fn pin(scope: &ContextScopeId, id: &str, body: &[u8]) -> ResolvedReference<ReferenceId> {
    ResolvedReference {
        id: reference(id),
        scope: scope.clone(),
        contract: reference(id),
        contract_version: SchemaVersion::V1,
        revision: reference("1"),
        digest: context_content_digest(body),
    }
}

fn registration(defs: &ReadonlyDefinitions) -> Result<&ModelAdmission, SessionError> {
    let model = defs
        .runtime
        .proposal_model
        .as_ref()
        .ok_or(SessionError::UnsupportedCapability)?;
    let schema = &model.output.schema;
    if model.provider.data().locality != PrivacyBoundary::OnDevice
        || model.provider.data().identity.scope != defs.runtime.scope
        || model.capability.data().identity.scope != defs.runtime.scope
        || model.capability.data().model.scope != defs.runtime.scope
        || model.generation.data().structured_output_mode != StructuredOutputMode::ToolProposal
        || schema != &defs.task.data().output_contract.schema
        || schema.digest != context_content_digest(&bytes(&model.output.shape)?)
        || defs
            .documents
            .get(&schema.id)
            .is_none_or(|(declared, shape)| {
                declared != schema
                    || serde_json::to_value(&model.output.shape).ok().as_ref() != Some(shape)
            })
        || !matches!(model.output.shape, OutputType::Boolean {})
        || defs
            .task
            .data()
            .verification_contract
            .checks
            .iter()
            .any(|check| {
                !matches!(
                    check,
                    SemanticVerificationCheck::OutputSchemaValid
                        | SemanticVerificationCheck::NoUnresolvedReference
                )
            })
        || model.tools.is_empty()
        || defs.compiled.policy().decision != gateway_policy::PolicyDecision::Allow
    {
        return Err(SessionError::AuthorityDenied);
    }
    Ok(model)
}

fn admitted_tools(
    defs: &ReadonlyDefinitions,
    model: &ModelAdmission,
    before: &CompleteScopedSnapshot,
) -> Result<BTreeMap<CapabilityId, ToolDefinition>, SessionError> {
    let [acquisition] = before.acquisitions() else {
        return Err(SessionError::UnsupportedCapability);
    };
    let request = &acquisition.request;
    model
        .tools
        .iter()
        .map(|(id, entry)| {
            let mapping = defs
                .mapping
                .records()
                .iter()
                .find(|m| m.capability == *id && m.kind == InventoryKind::Tool)
                .ok_or(SessionError::AuthorityDenied)?;
            let discovery_digest = discovery_schema_digest(InventoryKind::Tool, entry);
            if !defs.native.capabilities.contains_key(id)
                || entry["name"].as_str() != Some(mapping.name.as_str())
                || !defs.manifest.definition().inventory.iter().any(|declared| {
                    declared.kind == InventoryKind::Tool
                        && declared.name == mapping.name
                        && declared.schema_digest == discovery_digest.as_str()
                        && declared.capability_mapping_ref.as_deref()
                            == Some(mapping.reference.as_str())
                })
            {
                return Err(SessionError::AuthorityDenied);
            }
            let schema = &entry["inputSchema"];
            let mut binding = defs.runtime.mapping.clone();
            binding.digest = context_content_digest(&bytes(mapping)?);
            let binding = ResolvedReference {
                id: id.clone(),
                scope: binding.scope,
                contract: binding.contract,
                contract_version: binding.contract_version,
                revision: binding.revision,
                digest: binding.digest,
            };
            let definition = invalid(ToolDefinition::from_connector_schema(
                binding,
                invalid(NonEmptyText::new(&mapping.name))?,
                request.target.clone(),
                request.inventory_revision.clone(),
                context_content_digest(&bytes(schema)?),
                schema,
            ))?;
            Ok((id.clone(), definition))
        })
        .collect()
}

fn handoff(
    defs: &ReadonlyDefinitions,
    model: &ModelAdmission,
    before: &CompleteScopedSnapshot,
) -> Result<PlannedContextHandoff, SessionError> {
    let scope = &defs.runtime.scope;
    let sensitivity = before
        .acquisitions()
        .iter()
        .flat_map(|a| {
            a.batch
                .quality_metadata()
                .values()
                .flatten()
                .map(|q| q.sensitivity())
                .chain(std::iter::once(
                    a.observation.metadata.quality.sensitivity(),
                ))
        })
        .max()
        .ok_or(SessionError::InvalidInput)?;
    if sensitivity > SensitivityClass::Internal {
        return Err(SessionError::AuthorityDenied);
    }
    let acquisitions = before.acquisitions().iter().map(|acquisition| {
        let records: Value = invalid(serde_json::from_str(&invalid(acquisition.observation.records.to_json())?))?;
        Ok::<_, SessionError>(json!({
            "acquisition": acquisition.reference().map_err(|_| SessionError::InvalidInput)?,
            "source": acquisition.observation.source,
            "source_revision": acquisition.observation.source_revision.as_ref().map(SourceTimestamp::as_str),
            "observations": records["observations"],
        }))
    }).collect::<Result<Vec<_>, _>>()?;
    let versions = before
        .object_versions()
        .iter()
        .map(|member| {
            json!({
                "object": member.object,
                "source": member.source,
                "version": member.version.as_str(),
            })
        })
        .collect::<Vec<_>>();
    let content = json!({
        "snapshot_digest": before.digest(),
        "universe": before.universe().pin,
        "profile": before.profile().pin,
        "versions": versions,
        "acquisitions": acquisitions,
    })
    .to_string();
    let token_limit = content.len() as u64 + 256;
    let mut source = pin(scope, "complete-before", content.as_bytes());
    source.revision = invalid(ReferenceId::new(before.digest().as_str()))?;
    let quality = QualityMetadata::new(
        TrustClass::ObservedEvidence,
        sensitivity,
        Confidence::NotApplicable,
        FreshnessStatus::Fresh,
        Uncertainty::None,
    );
    let fragment = invalid(ContextFragment::external(
        source.id.clone(),
        FragmentKind::Evidence,
        content,
        FragmentMetadata {
            provenance: invalid(KnowledgeProvenance::new(
                "complete-before",
                Some(source.revision.as_str()),
            ))?,
            evidence: BTreeSet::new(),
            quality,
            rationale: invalid(NonEmptyText::new(
                "Authenticated scoped Before observations",
            ))?,
            validation: None,
        },
        scope.clone(),
        before.binding().capture.step.clone(),
    ))?;
    let compiled = invalid(CompiledContext::assemble(
        defs.compiled.context().execution_context().clone(),
        scope.clone(),
        before.binding().capture.step.clone(),
        &[fragment],
        &BTreeSet::from([source.id.clone()]),
    ))?;
    let task = ResolvedReference {
        id: defs.task.data().id.clone(),
        scope: scope.clone(),
        contract: reference("semantic-task-ir"),
        contract_version: SchemaVersion::V1,
        revision: defs.runtime.task.revision.clone(),
        digest: invalid(defs.task.content_digest())?,
    };
    let requirement = ContextRequirement {
        id: source.id.clone(),
        class: ContextClass::Evidence,
        purpose: invalid(NonEmptyText::new("Complete current scoped observations"))?,
        necessity: ContextNecessity::Mandatory,
        permitted_sources: vec![ContextSourceClass::Repository],
        information: RequiredInformation {
            description: invalid(NonEmptyText::new("Verified PostgreSQL Before record"))?,
            requirements: invalid(InformationRequirements::new(
                FreshnessRequirement::Fresh,
                None,
                vec![],
                vec![],
            ))?,
            accepted_trust: BTreeSet::from([TrustClass::ObservedEvidence]),
            maximum_sensitivity: SensitivityClass::Internal,
        },
        budget: RetrievalBudget {
            results: ResultBudget(NonZeroU64::MIN),
            rounds: RoundBudget(NonZeroU64::MIN),
            latency: LatencyBudget(NonZeroU64::MIN),
            cost: CostBudget {
                maximum: 0,
                unit: invalid(NonEmptyText::new("microunits"))?,
            },
            tokens: TokenBudget(token_limit),
            context: invalid(ContextBudget::new(
                TokenBudget(token_limit),
                BTreeMap::from([(ContextBudgetClass::Evidence, TokenBudget(token_limit))]),
            ))?,
        },
        stop: StopCondition::BudgetExhausted,
        priority: 0,
    };
    let requirements = invalid(ContextRequirementsIR::new(
        SchemaVersion::V1,
        reference("1"),
        ContextPlanningBasis {
            task,
            situation: None,
            plan: None,
        },
        vec![requirement],
        TokenBudget(token_limit),
    ))?;
    let source_meta = ContextSourceMetadata {
        pin: source.clone(),
        payload_digest: Some(source.digest.clone()),
        class: ContextSourceClass::Repository,
        covers: BTreeSet::from([source.id.clone()]),
        quality,
        evidence: BTreeSet::new(),
        provenances: BTreeSet::new(),
        tokens: token_limit,
        available: true,
        present: Some(ContextSatisfaction::Fragment(source.id)),
    };
    let plan = invalid(
        gateway_application::context_planning::select_context_sources(
            &requirements,
            reference("1"),
            &[source_meta],
        ),
    )?;
    let verification = VerificationContract {
        schema_version: SchemaVersion::V1,
        rules: defs
            .task
            .data()
            .verification_contract
            .checks
            .iter()
            .map(|check| VerificationRule {
                check: *check,
                rule: defs.runtime.verifier.clone(),
                verifier: defs.runtime.verifier.clone(),
            })
            .collect(),
    };
    let context_json: Value = invalid(serde_json::from_str(&invalid(compiled.to_json())?))?;
    let context_pin = pin(scope, "compiled-context", &bytes(&context_json)?);
    invalid(ContextCompiler::handoff_planned_context(
        defs.task.clone(),
        requirements,
        plan,
        compiled,
        context_pin,
        &[],
        ContextHandoffContracts {
            output: model.output.clone(),
            verification,
            verification_revision: reference("1"),
        },
    ))
}

struct ModelRun<'a> {
    claim: &'a GoalClaim,
    defs: &'a ReadonlyDefinitions,
    handoff: PlannedContextHandoff,
    prepared: PreparedModelInvocation,
    tools: BTreeMap<CapabilityId, ToolDefinition>,
}
impl<'a> ModelRun<'a> {
    fn new(
        claim: &'a GoalClaim,
        defs: &'a ReadonlyDefinitions,
        model: &ModelAdmission,
        model_invocation_id: &ReferenceId,
        before: &CompleteScopedSnapshot,
    ) -> Result<Self, SessionError> {
        let tools = admitted_tools(defs, model, before)?;
        let handoff = handoff(defs, model, before)?;
        let value = handoff.to_value();
        let task = invalid(serde_json::from_value(value["bindings"]["task"].clone()))?;
        let compiled_context =
            invalid(serde_json::from_value(value["bindings"]["context"].clone()))?;
        let permitted_capabilities = tools
            .iter()
            .map(|(id, definition)| (id.clone(), definition.binding.clone()))
            .collect();
        let authority = pin(
            &defs.runtime.scope,
            "session-model-proposal",
            model_invocation_id.as_str().as_bytes(),
        );
        let provenance = pin(
            &defs.runtime.scope,
            "complete-before",
            before.digest().as_str().as_bytes(),
        );
        let data = ModelInvocationData {
            schema_version: SchemaVersion::V1,
            invocation_id: model_invocation_id.clone(),
            task,
            compiled_context,
            capability: model.capability.data().identity.clone(),
            task_class: TaskClass::Reasoning,
            input_contract: reference("prompt-ir-v1"),
            output: model.output.clone(),
            strategy: reference("bounded"),
            permitted_capabilities,
            generation: model.generation.clone(),
            input_tokens: 1,
            timeout_ms: model.limits.timeout_ms,
            max_attempts: 1,
            sensitivity: SensitivityClass::Internal,
            permitted_localities: BTreeSet::from([PrivacyBoundary::OnDevice]),
            authority,
            provenance,
        };
        let invocation = invalid(ModelInvocation::new(
            data.clone(),
            ModelInvocationBasis {
                task: &defs.task,
                output: &data.output,
                compiled_context: &data.compiled_context,
                permitted_capabilities: &data.permitted_capabilities,
                sensitivity: data.sensitivity,
                permitted_localities: &data.permitted_localities,
                authority: &data.authority,
            },
        ))?;
        let prepared = invalid(prepare_model_invocation(
            invocation,
            model.capability.clone(),
            model.provider.clone(),
            &model.health,
        ))?;
        Ok(Self {
            claim,
            defs,
            handoff,
            prepared,
            tools,
        })
    }

    fn admit(&self) -> Result<InvocationIr, SessionError> {
        admit_invocation_ir(
            SchemaVersion::V1,
            self.handoff.clone(),
            self.prepared.clone(),
            self.tools.clone(),
            self,
        )
        .map_err(|_| SessionError::InvalidInteraction)
    }
}
impl SemanticReferenceValidator for ModelRun<'_> {
    fn validate(
        &self,
        task: &SemanticTaskData,
        binding: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        References {
            scope: &self.defs.runtime.scope,
            documents: &self.defs.documents,
        }
        .validate(task, binding)
    }
}
impl InvocationAdmissionPort for ModelRun<'_> {
    fn validate_current(&self, ir: &InvocationIr) -> Result<(), InvocationIrError> {
        let host = self
            .claim
            .current()
            .map_err(|_| InvocationIrError::StaleInput)?;
        self.defs
            .validate_current_metadata(&host)
            .map_err(|_| InvocationIrError::StaleInput)?;
        if ir.prompt().handoff().to_value() != self.handoff.to_value()
            || serde_json::to_value(ir.prepared()).ok() != serde_json::to_value(&self.prepared).ok()
            || ir.prompt().tools() != &self.tools
        {
            return Err(InvocationIrError::InvalidBinding);
        }
        Ok(())
    }
}
impl OutputVerificationPort for ModelRun<'_> {
    fn resolve_reference(
        &self,
        _: &InvocationIr,
        _: &OutputReference,
    ) -> Result<(), VerificationError> {
        Err(VerificationError::UnsupportedReference)
    }
    fn evaluate(
        &self,
        ir: &InvocationIr,
        output: &ParsedOutput,
    ) -> Result<ConstraintReport, VerificationError> {
        self.validate_current(ir)
            .map_err(|_| VerificationError::StaleContext)?;
        let outcome = if output.data().result == Value::Bool(false) {
            CheckOutcome::Passed
        } else {
            CheckOutcome::Failed
        };
        Ok(ConstraintReport {
            binding: output.binding(),
            policy: CheckOutcome::Passed,
            process: CheckOutcome::Passed,
            task_completeness: outcome,
            semantic_output: outcome,
            checks: self
                .defs
                .task
                .data()
                .verification_contract
                .checks
                .iter()
                .filter(|check| **check != SemanticVerificationCheck::OutputSchemaValid)
                .map(|check| (*check, outcome))
                .collect(),
        })
    }
}
impl TokenizerPort for ModelRun<'_> {
    fn count(&self, request: &TokenCountRequest<'_>) -> Result<TokenCountResult, RenderDiagnostic> {
        Ok(TokenCountResult {
            profile: request.profile.clone(),
            payload_digest: request.payload_digest.clone(),
            mode: CountMode::Estimated,
            provenance: pin(
                &self.defs.runtime.scope,
                "utf8-wire-byte-upper-bound",
                b"UTF8 byte fallback plus 256 chat framing tokens/v1",
            ),
            usage: TokenUsage {
                instruction_tokens: 0,
                task_tokens: 0,
                context_tokens: 0,
                evidence_tokens: 0,
                tool_schema_tokens: 0,
                framing_tokens: request.payload.len() as u64 + 256,
            },
        })
    }
}

impl SessionProposalRuntimePort for ObservedGoalRuntime {
    fn admission(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<SessionProposalAdmission, SessionError> {
        let host = self.access.current()?;
        let settings = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?
            .connector_runtime(checkpoint)?
            .proposal_model
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        let digest = context_content_digest(&bytes(settings)?);
        let (host, defs) = metadata(&self.access, checkpoint)?;
        let model = registration(&defs)?;
        let captured = checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let consent = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?
            .consent_required;
        if digest != context_content_digest(&bytes(model)?)
            || defs.runtime.reference()? != captured.runtime
            || super::context_digest(&defs, consent)? != captured.native_context_digest
        {
            return Err(SessionError::StaleRevision);
        }
        Ok(SessionProposalAdmission {
            profile_digest: digest,
            limits: model.limits.clone(),
            cost_unit: model.cost_unit.clone(),
        })
    }
    fn generate(
        &self,
        fenced: &FencedSession,
        before: &CompleteScopedSnapshot,
        deadline: Instant,
    ) -> Result<VerifiedOutput, SessionError> {
        let checkpoint = &fenced.checkpoint;
        let model_claim = checkpoint
            .model_proposal
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        if self.admission(checkpoint)? != model_claim.admission {
            return Err(SessionError::StaleRevision);
        }
        let guard = std::sync::Arc::new(GoalClaim::capture(self.access.clone(), checkpoint)?);
        guard.validate_fence(fenced.fence)?;
        let (host, defs) = metadata(&self.access, checkpoint)?;
        self.validate_procedure_before(&host, checkpoint, &defs, before)?;
        let model = registration(&defs)?;
        let ledger = checkpoint
            .resource_ledger
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        if ledger.limits().amounts.model_attempts == 0 {
            return Err(SessionError::UnsupportedCapability);
        }
        let runtime = ModelRun::new(&guard, &defs, model, &model_claim.invocation, before)?;
        let ir = runtime.admit()?;
        let kind = AdapterKind::ChatCompletionsV1;
        let renderer = invalid(AdapterRenderer::new(kind, runtime.prepared.clone()))?;
        let (renderer_id, template_version) = renderer.identity();
        let profile = TokenizerProfile {
            schema_version: SchemaVersion::V1,
            model: model.capability.data().model.clone(),
            generation_profile: model.generation.content_digest(),
            tokenizer: reference("utf8-wire-byte-upper-bound"),
            tokenizer_version: reference("1"),
            renderer: renderer_id,
            template_version,
        };
        let rendered = invalid(render_invocation_ir(
            &ir, &runtime, profile, &renderer, &runtime,
        ))?;
        let transport = invalid(HttpModelAdapter::new(kind, model.endpoint.clone(), None))?;
        let cancellation_claim = guard.clone();
        let next_poll = std::sync::Mutex::new(Instant::now());
        let context = RequestContext::new(model_claim.invocation.as_str().into(), deadline)
            .with_guard(move || {
                let now = Instant::now();
                let mut next = next_poll.lock().expect("session model guard");
                if now >= *next {
                    cancellation_claim
                        .validate_durable()
                        .map_err(|_| gateway_application::codex::FacadeError::Cancelled)?;
                    *next = now + std::time::Duration::from_millis(100);
                }
                Ok(())
            });
        let mut run = invalid(InvocationRun::new(
            ir.clone(),
            model.limits.clone(),
            context,
        ))?;
        let attempt = run
            .dispatch(
                &ir,
                &rendered,
                LoopDecision::Continue,
                model.limits.cost_microunits,
                &runtime,
                &transport,
            )
            .map_err(|_| SessionError::Unavailable)?;
        let InvocationAttemptResult::Parsed(output) = attempt else {
            return Err(SessionError::InvalidInteraction);
        };
        verify_output(&ir, *output, &runtime, vec![]).map_err(|_| SessionError::InvalidInteraction)
    }
    fn verify_retained(
        &self,
        fenced: &FencedSession,
        before: &CompleteScopedSnapshot,
        retained: &OutputProposalData,
    ) -> Result<(), SessionError> {
        let (guard, definitions) = self.retained_context(fenced, retained, false)?;
        replay(fenced, before, retained, &guard, &definitions)?;
        guard.validate_durable()
    }

    fn prepare_effect(
        &self,
        fenced: &FencedSession,
        before: &CompleteScopedSnapshot,
        retained: &OutputProposalData,
    ) -> Result<PreparedConnectorEffect, SessionError> {
        let host = self.access.current()?;
        let config = host
            .sessions
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        if config
            .connector_runtime(&fenced.checkpoint)?
            .effect_inventory
            .is_empty()
        {
            self.verify_retained(fenced, before, retained)?;
            return Err(SessionError::UnsupportedCapability);
        }
        let (guard, definitions) = self.retained_context(fenced, retained, false)?;
        self.validate_procedure_before(
            &guard.current()?,
            &fenced.checkpoint,
            &definitions,
            before,
        )?;
        let (_, ir, verified) = replay(fenced, before, retained, &guard, &definitions)?;
        guard.validate_durable()?;
        effect_transport::prepare(&fenced.checkpoint, &definitions, &ir, &verified)
    }
    fn release_effect(
        &self,
        fenced: &FencedSession,
        before: &CompleteScopedSnapshot,
        retained: &OutputProposalData,
        resources: &mut SessionPhaseResources,
    ) -> Result<gateway_application::connector_proposals::ProposalBatch, SessionError> {
        let (guard, definitions) = self.retained_context(fenced, retained, true)?;
        self.validate_procedure_before(
            &guard.current()?,
            &fenced.checkpoint,
            &definitions,
            before,
        )?;
        let (run, ir, verified) = replay(fenced, before, retained, &guard, &definitions)?;
        effect_transport::release(
            &fenced.checkpoint,
            guard.clone(),
            definitions.clone(),
            &run,
            &ir,
            &verified,
            resources,
        )
    }

    fn capture_effect_after(
        &self,
        fenced: &FencedSession,
        before: &CompleteScopedSnapshot,
        retained: &OutputProposalData,
        resources: &mut SessionPhaseResources,
    ) -> Result<
        Option<(
            gateway_application::connectors::ConnectorRequest,
            CompleteScopedSnapshot,
        )>,
        SessionError,
    > {
        let checkpoint = &fenced.checkpoint;
        let effect = checkpoint
            .effect_claim
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let ack = effect
            .report
            .as_ref()
            .and_then(SessionEffectReport::acknowledgement)
            .ok_or(SessionError::InvalidInteraction)?;
        let change_id = ack
            .source_revision
            .clone()
            .ok_or(SessionError::InvalidInteraction)?;
        let (guard, definitions) = self.retained_context(fenced, retained, true)?;
        let (_, ir, verified) = replay(fenced, before, retained, &guard, &definitions)?;
        let (prepared, requests) =
            effect_transport::prepare_with_requests(checkpoint, &definitions, &ir, &verified)?;
        effect.check_prepared(prepared)?;
        let [bound] = requests.as_slice() else {
            return Err(SessionError::InvalidInteraction);
        };
        let request = &bound.request;
        if connector_request_digest(request)? != ack.request {
            return Err(SessionError::StaleRevision);
        }
        guard.validate_durable()?;
        let after = super::target::capture_after(
            self.access.clone(),
            checkpoint,
            resources,
            super::source::EffectReadback {
                request: request.clone(),
                change_id,
            },
        )?;
        if checkpoint.procedure.is_some() {
            let host = guard.current()?;
            let config = host.sessions.as_ref().ok_or(SessionError::StaleRevision)?;
            if let Some(procedure) = super::super::procedure::selected(config, checkpoint, false)? {
                super::super::procedure::validate_evidence(
                    config,
                    guard.repository(),
                    checkpoint,
                    &procedure,
                    &after,
                )?;
            }
        }
        Ok(Some((request.clone(), after)))
    }

    fn effect_goal_rules(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<gateway_application::closed_loop::LoopRules, SessionError> {
        let (_, definitions) = metadata(&self.access, checkpoint)?;
        super::target::rules(&definitions)
    }
}

impl ObservedGoalRuntime {
    fn validate_procedure_before(
        &self,
        host: &super::LocalCodexHost,
        checkpoint: &SessionCheckpoint,
        definitions: &ReadonlyDefinitions,
        before: &CompleteScopedSnapshot,
    ) -> Result<(), SessionError> {
        if checkpoint.procedure.is_some() {
            let config = host.sessions.as_ref().ok_or(SessionError::StaleRevision)?;
            if let Some(procedure) = super::super::procedure::selected(config, checkpoint, true)? {
                let repository = self.access.selected_repository(host)?;
                super::super::procedure::validate_step(&procedure, definitions)?;
                super::super::procedure::validate_evidence(
                    config,
                    &repository,
                    checkpoint,
                    &procedure,
                    before,
                )?;
            }
        }
        Ok(())
    }

    fn retained_context(
        &self,
        fenced: &FencedSession,
        retained: &OutputProposalData,
        effect_claim: bool,
    ) -> Result<
        (
            std::sync::Arc<GoalClaim>,
            std::sync::Arc<ReadonlyDefinitions>,
        ),
        SessionError,
    > {
        let checkpoint = &fenced.checkpoint;
        let proposal = checkpoint
            .model_proposal
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        if self.admission(checkpoint)? != proposal.admission {
            return Err(SessionError::StaleRevision);
        }
        let guard = if effect_claim {
            GoalClaim::capture(self.access.clone(), checkpoint)?
        } else {
            GoalClaim::proposal_replay(self.access.clone(), checkpoint)?
        };
        guard.validate_fence(fenced.fence)?;
        if load_session_proposal(guard.repository(), checkpoint)? != *retained {
            return Err(SessionError::InvalidInteraction);
        }
        let (_, definitions) = metadata(&self.access, checkpoint)?;
        let before_runtime = &checkpoint
            .prepared_before
            .as_ref()
            .ok_or(SessionError::InvalidState)?
            .runtime;
        if &definitions.runtime.reference()? != before_runtime {
            return Err(SessionError::StaleRevision);
        }
        Ok((std::sync::Arc::new(guard), std::sync::Arc::new(definitions)))
    }
}

fn replay<'a>(
    fenced: &FencedSession,
    before: &CompleteScopedSnapshot,
    retained: &OutputProposalData,
    guard: &'a GoalClaim,
    definitions: &'a ReadonlyDefinitions,
) -> Result<(ModelRun<'a>, InvocationIr, VerifiedOutput), SessionError> {
    let model = registration(definitions)?;
    let proposal = fenced
        .checkpoint
        .model_proposal
        .as_ref()
        .ok_or(SessionError::InvalidState)?;
    let runtime = ModelRun::new(guard, definitions, model, &proposal.invocation, before)?;
    let ir = runtime.admit()?;
    let output = parse_invocation_output(&ir, &bytes(retained)?)
        .map_err(|_| SessionError::InvalidInteraction)?;
    let verified = verify_output(&ir, output, &runtime, vec![])
        .map_err(|_| SessionError::InvalidInteraction)?;
    Ok((runtime, ir, verified))
}
