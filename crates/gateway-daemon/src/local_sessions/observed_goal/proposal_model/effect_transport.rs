//! Native MCP effects through the current fenced session and CG-09.
use super::*;
use crate::mcp_client::{
    Error, HostConfig, McpConnectorHost, ProtocolResult,
    credential_file::CredentialFileResolver,
    mapping::{
        CanonicalConnectorMapping, ConnectorResultNormalizer, DiscoveryMapper, MappingRecord,
    },
    normalization::{
        Acquisition, AcquisitionPort, CanonicalResultNormalizer, NormalizationProfile,
    },
    transport::CredentialedStdioFactory,
};
use gateway_application::{
    connector_admission::{ConnectorRegistration, ConnectorRegistry, ConnectorScopeBinding},
    connector_policy::{
        Cg09ConnectorAdmission, ConnectorPolicyEvaluation, ConnectorPolicySnapshot,
        ConnectorPolicySource,
    },
    connector_proposals::{
        BoundConnectorProposal, ConnectorBatchConsent, ConnectorProposalBindingPort,
        ConnectorProposalDispatcher, ConnectorSessionBinding, ProposalBatch, ProposalError,
        bind_connector_proposals, connector_proposal_batch_binding,
    },
    connectors::*,
};
use gateway_policy::Approval;
use std::sync::Arc;

struct NativeEffect {
    claim: Arc<GoalClaim>,
    defs: Arc<ReadonlyDefinitions>,
    allocation: SessionResourceAllocation,
    effect: SessionEffectClaim,
    consent: VerifiedConsent,
    lease_until_ms: u64,
    target: ConnectorTarget,
    task: TaskId,
}
impl NativeEffect {
    fn current(&self) -> Result<(), SessionError> {
        let host = self.claim.current()?;
        self.defs.validate_current_metadata(&host)?;
        self.claim.validate_allocation(&self.allocation)?;
        Ok(())
    }
    fn failure(request: &ConnectorRequest) -> ConnectorFailure {
        ConnectorFailure {
            code: ConnectorFailureCode::PermissionDenied,
            effect: ConnectorEffect::NotDispatched,
            correlation: request.correlation.clone(),
        }
    }
}
struct Policy(Arc<NativeEffect>);
impl Policy {
    fn snapshot(
        &self,
        request: &ConnectorRequest,
        source: Option<&SourceId>,
    ) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        let effect = &self.0;
        let deny = |_| NativeEffect::failure(request);
        effect.current().map_err(deny)?;
        if source.is_some()
            || request.target != effect.target
            || request.task != effect.task
            || request.step != effect.allocation.binding().step
            || request.execution.as_str() != effect.effect.action.dispatch.as_str()
            || request.class != ConnectorOperationClass::Mutate
            || !effect
                .defs
                .runtime
                .effect_inventory
                .contains(&request.capability)
            || !effect
                .effect
                .batch
                .ordered_requests()
                .contains(&connector_request_digest(request).map_err(deny)?)
        {
            return Err(NativeEffect::failure(request));
        }
        let native = &effect.defs.native;
        let mut facts = native.facts.clone();
        facts.consents.clear();
        facts
            .consents
            .insert(request.capability.clone(), Approval::Granted);
        let policy = effect
            .defs
            .command
            .catalog
            .workflow(&effect.defs.command.projection.mapping.workflow)
            .ok_or_else(|| NativeEffect::failure(request))?;
        Ok(ConnectorPolicySnapshot {
            step: native.step.clone(),
            resolved: native.resolved,
            has_prerequisites: native.has_prerequisites,
            constraints: native.constraints.clone(),
            preconditions: native.preconditions.clone(),
            authority: effect.defs.command.authority.clone(),
            facts,
            operating_mode: native.operating_mode,
            execution_profile: native.execution_profile,
            process: native.process,
            consent_required: true,
            administrative_capabilities: BTreeSet::new(),
            policy: policy.policy_id().clone(),
            policy_revision: effect.defs.runtime.policy.digest.clone(),
            consent_receipt: Some(
                NonEmptyText::new(effect.consent.record().0.digest())
                    .map_err(|_| NativeEffect::failure(request))?,
            ),
            budget_reservation: NonEmptyText::new(effect.allocation.reservation_id().as_str())
                .map_err(|_| NativeEffect::failure(request))?,
            deadline: UnixTimestamp::new((effect.lease_until_ms / 1000) as i64),
        })
    }
}
impl ConnectorPolicySource for Policy {
    fn admit_target(&self, target: &ConnectorTarget) -> Result<(), ConnectorFailure> {
        let result = if target == &self.0.target {
            self.0.current()
        } else {
            Err(SessionError::ScopeDenied)
        };
        result.map_err(|_| ConnectorFailure {
            code: ConnectorFailureCode::PermissionDenied,
            effect: ConnectorEffect::NotDispatched,
            correlation: reference_text("connector-effect-target"),
        })
    }
    fn authorize(
        &self,
        request: &ConnectorRequest,
        source: Option<&SourceId>,
    ) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        self.snapshot(request, source)
    }
    fn revalidate(
        &self,
        dispatch: &ConnectorDispatch,
        source: Option<&SourceId>,
    ) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        self.snapshot(&dispatch.request, source)
    }
    fn record_decision(
        &self,
        evaluation: &ConnectorPolicyEvaluation<'_>,
    ) -> Result<(), ConnectorFailure> {
        self.0
            .claim
            .repository()
            .record_connector_policy_decision(
                &self.0.effect.action.owner,
                &self.0.allocation,
                evaluation,
            )
            .map_err(|_| NativeEffect::failure(evaluation.request()))
    }
}
impl InteractionAuthorityPort for NativeEffect {
    fn load_consent(
        &self,
        owner: &OwnerBinding,
        reference: &ConsentRecordRef,
    ) -> Result<ConsentStatus, SessionError> {
        if owner != &self.effect.action.owner || reference != self.consent.record() {
            return Err(SessionError::ScopeDenied);
        }
        self.current()?;
        self.claim.repository().consent(owner, reference)
    }
    fn live_status(&self, consent: &VerifiedConsent) -> Result<ConsentStatus, SessionError> {
        self.load_consent(&self.effect.action.owner, consent.record())
    }
}

fn reference_text(value: &str) -> NonEmptyText {
    NonEmptyText::new(value).expect("valid static reference")
}
fn acknowledgement(mapping: &MappingRecord) -> Result<NormalizationProfile, SessionError> {
    // The installed initial profile retains an authenticated provider change ID.
    // A distinct read must later corroborate it and prove the complete goal.
    let schema = mapping
        .result_schema
        .as_ref()
        .ok_or(SessionError::InvalidInput)?;
    if schema["properties"]["object"]["type"] != "string"
        || schema["properties"]["change_id"]["type"] != "string"
    {
        return Err(SessionError::UnsupportedCapability);
    }
    let profile = NormalizationProfile {
        source: mapping.source.clone().ok_or(SessionError::InvalidInput)?,
        source_kind: SourceKind::Tool,
        object_field: "object".into(),
        revision_field: Some("change_id".into()),
        digest_field: None,
        fields: BTreeMap::from([(
            "change_id".into(),
            SubjectPath::new(["connector", "acknowledgement", "change_id"])
                .expect("static subject"),
        )]),
    };
    profile.validate().map_err(|_| SessionError::InvalidInput)?;
    Ok(profile)
}
struct Collector(Arc<NativeEffect>);
impl AcquisitionPort for Collector {
    fn collect(&self, _: &ConnectorDispatch) -> Result<Acquisition, Error> {
        self.0
            .current()
            .map_err(|_| Error::SessionDenied(ConnectorFailureCode::PermissionDenied))?;
        let now = UnixTimestamp::new(
            (super::super::claim::now_ms().map_err(|_| Error::Configuration)? / 1000) as i64,
        );
        Ok(Acquisition {
            acquired_at: now,
            observed_at: Some(now),
            evaluated_at: now,
            max_age: FreshnessPolicy::new(1),
            authenticated_source: self.0.defs.runtime.access_profile.clone(),
            sensitivity: SensitivityClass::Internal,
            confidence: Confidence::NotApplicable,
            uncertainty: Uncertainty::None,
            conflict: ConflictStatus::None,
            partial: false,
            basis: ConnectorObservationBasis::ProviderAcknowledgement,
            effect: ConnectorEffect::Acknowledged,
            verifies: None,
            non_authoritative_raw: None,
        })
    }
}
struct EffectResults(Arc<NativeEffect>);
impl ConnectorResultNormalizer for EffectResults {
    fn normalize(
        &self,
        dispatch: &ConnectorDispatch,
        source: Option<&SourceId>,
        mapping: &MappingRecord,
        reply: ProtocolResult,
    ) -> Result<ConnectorObservation, Error> {
        let profile = acknowledgement(mapping).map_err(|_| Error::Configuration)?;
        let normalizer =
            CanonicalResultNormalizer::new(profile, Box::new(Collector(self.0.clone())))?;
        normalizer
            .canonicalize(dispatch, source, mapping, reply)
            .map(|result| result.into_observation())
    }
}

fn connector_host(effect: &Arc<NativeEffect>) -> Result<McpConnectorHost, SessionError> {
    let defs = &effect.defs;
    let factory = CredentialedStdioFactory::new(
        defs.runtime.stdio.build()?,
        Arc::new(
            CredentialFileResolver::new(defs.runtime.credential_store.clone())
                .map_err(|_| SessionError::AuthorityDenied)?,
        ),
        CredentialProfileRef::new(defs.runtime.access_profile.clone()),
        defs.runtime.connector.as_str(),
        defs.manifest.definition().server_id.clone(),
    );
    let binding = ConnectorScopeBinding {
        scope: effect.target.scope.clone(),
        project: invalid(NonEmptyText::new(
            effect.effect.action.owner.project.as_str(),
        ))?,
        session: Some(invalid(NonEmptyText::new(
            effect.effect.action.session.as_str(),
        ))?),
        request: Some(invalid(NonEmptyText::new(
            effect.effect.action.run.as_str(),
        ))?),
    };
    let admission = ConnectorRegistry::rebuild(
        vec![ConnectorRegistration {
            binding: binding.clone(),
            manifest: defs.manifest.clone(),
            enabled: true,
        }],
        &defs.runtime.compatibility.build(),
    )
    .and_then(|registry| {
        registry.bind(
            &binding,
            &effect.target,
            Arc::new(Cg09ConnectorAdmission::new(Policy(effect.clone()))),
        )
    })
    .map_err(|_| SessionError::AuthorityDenied)?;
    let mapping = CanonicalConnectorMapping::new(
        invalid(DiscoveryMapper::new(
            effect.target.clone(),
            defs.manifest.clone(),
            defs.mapping.clone(),
        ))?,
        Box::new(EffectResults(effect.clone())),
    );
    invalid(McpConnectorHost::new(
        HostConfig {
            target: effect.target.clone(),
            manifest: defs.manifest.clone(),
            profile: defs.runtime.compatibility.build(),
            limits: defs.runtime.limits.build()?,
        },
        Box::new(factory),
        admission,
        Box::new(mapping),
        Arc::new(()),
    ))
}

struct CurrentBinder<'a> {
    run: &'a ModelRun<'a>,
    requests: Vec<BoundConnectorProposal>,
}
impl ConnectorProposalBindingPort for CurrentBinder<'_> {
    fn validate_current(&self, ir: &InvocationIr) -> Result<(), ProposalError> {
        self.run
            .validate_current(ir)
            .map_err(|_| ProposalError::StaleInvocation)
    }
    fn bind(
        &self,
        ir: &InvocationIr,
        _: &gateway_domain::output_verification::ToolCallProposal,
        ordinal: usize,
    ) -> Result<BoundConnectorProposal, ProposalError> {
        self.validate_current(ir)?;
        self.requests
            .get(ordinal)
            .cloned()
            .ok_or(ProposalError::InvalidProposal)
    }
    fn validate_bound_current(
        &self,
        ir: &InvocationIr,
        bound: &BoundConnectorProposal,
    ) -> Result<(), ProposalError> {
        self.validate_current(ir)?;
        if !self
            .requests
            .iter()
            .any(|request| request.request == bound.request)
        {
            return Err(ProposalError::StaleInvocation);
        }
        Ok(())
    }
}

pub(super) fn binding(
    checkpoint: &SessionCheckpoint,
    defs: &ReadonlyDefinitions,
) -> Result<ConnectorSessionBinding, SessionError> {
    Ok(ConnectorSessionBinding {
        target: ConnectorTarget {
            connector: defs.runtime.connector.clone(),
            scope: defs.runtime.scope.clone(),
        },
        step: defs.native.step.clone(),
        execution: invalid(NonEmptyText::new(
            SessionEffectClaim::dispatch_id(checkpoint)?.as_str(),
        ))?,
    })
}

pub(super) fn prepare(
    checkpoint: &SessionCheckpoint,
    defs: &ReadonlyDefinitions,
    ir: &InvocationIr,
    output: &VerifiedOutput,
) -> Result<PreparedConnectorEffect, SessionError> {
    prepare_with_requests(checkpoint, defs, ir, output).map(|(prepared, _)| prepared)
}

pub(super) fn prepare_with_requests(
    checkpoint: &SessionCheckpoint,
    defs: &ReadonlyDefinitions,
    ir: &InvocationIr,
    output: &VerifiedOutput,
) -> Result<(PreparedConnectorEffect, Vec<BoundConnectorProposal>), SessionError> {
    if defs.runtime.effect_after && output.output().data().tools.len() != 1 {
        return Err(SessionError::UnsupportedCapability);
    }
    let binding = binding(checkpoint, defs)?;
    let mut operations = defs.quotes.discovery;
    if operations.connector_calls != 1 {
        return Err(SessionError::UnsupportedCapability);
    }
    let mut capabilities = BTreeMap::new();
    let mut inventory_revision = None;
    for proposal in &output.output().data().tools {
        if !defs
            .runtime
            .effect_inventory
            .contains(&proposal.capability.id)
        {
            return Err(SessionError::AuthorityDenied);
        }
        let definition = ir
            .prompt()
            .tools()
            .get(&proposal.capability.id)
            .and_then(|tool| tool.connector_inventory.as_ref())
            .ok_or(SessionError::InvalidInteraction)?;
        if inventory_revision
            .replace(definition.revision.clone())
            .is_some_and(|prior| prior != definition.revision)
        {
            return Err(SessionError::StaleRevision);
        }
        let mapping = defs
            .mapping
            .records()
            .iter()
            .find(|r| r.capability == proposal.capability.id)
            .ok_or(SessionError::InvalidInput)?;
        acknowledgement(mapping)?;
        let quote = defs
            .quotes
            .operations
            .iter()
            .find(|quote| quote.mapping_reference == mapping.reference)
            .ok_or(SessionError::InvalidInput)?;
        if quote.amounts.connector_calls != 1 {
            return Err(SessionError::UnsupportedCapability);
        }
        operations = operations.checked_add(&quote.amounts)?;
        capabilities.insert(
            mapping.capability.clone(),
            ConnectorCapability {
                capability: mapping.capability.clone(),
                class: ConnectorOperationClass::Mutate,
                argument_schema_digest: definition.argument_schema_digest.clone(),
                result_schema_digest: context_content_digest(&bytes(&mapping.result_schema)?),
            },
        );
    }
    let inventory = ConnectorInventory {
        target: binding.target.clone(),
        revision: inventory_revision.ok_or(SessionError::InvalidInteraction)?,
        capabilities: capabilities.into_values().collect(),
        resources: Vec::new(),
    };
    let requests = bind_connector_proposals(ir, output, &binding, &inventory)
        .map_err(|_| SessionError::InvalidInteraction)?;
    if requests.iter().any(|bound| {
        defs.runtime.effect_arguments.get(&bound.request.capability)
            != Some(&bound.request.arguments)
    }) {
        return Err(SessionError::ScopeDenied);
    }
    let batch = connector_proposal_batch_binding(ir, &requests)
        .map_err(|_| SessionError::InvalidInteraction)?;
    let readback_resources = super::super::target::effect_after_budget(defs)?;
    let authority = content_reference(
        "native-connector-effect-authority",
        &bytes(&(
            defs.runtime.reference()?,
            defs.runtime.policy.clone(),
            defs.runtime.projection.clone(),
            checkpoint
                .prepared_before
                .as_ref()
                .ok_or(SessionError::InvalidState)?
                .native_context_digest
                .clone(),
        ))?,
    )?;
    Ok((
        PreparedConnectorEffect {
            batch,
            authority,
            resources: operations.checked_add(&readback_resources)?,
            readback_resources,
        },
        requests,
    ))
}

pub(super) fn release(
    checkpoint: &SessionCheckpoint,
    guard: Arc<GoalClaim>,
    definitions: Arc<ReadonlyDefinitions>,
    run: &ModelRun<'_>,
    ir: &InvocationIr,
    verified: &VerifiedOutput,
    resources: &mut SessionPhaseResources,
) -> Result<ProposalBatch, SessionError> {
    let effect = checkpoint
        .effect_claim
        .as_ref()
        .ok_or(SessionError::InvalidState)?;
    effect.check_prepared(prepare(checkpoint, &definitions, ir, verified)?)?;
    let binding = binding(checkpoint, &definitions)?;
    let effect_amounts = effect.resources.checked_sub(&effect.readback_resources)?;
    let evidence = checkpoint
        .accepted_consent
        .as_ref()
        .ok_or(SessionError::ConsentRequired)?;
    let consent = evidence.require_live(
        guard
            .repository()
            .consent(&checkpoint.owner, evidence.record())?,
    )?;
    let authority = Arc::new(NativeEffect {
        claim: guard,
        defs: definitions,
        allocation: resources.allocate(effect_amounts)?,
        effect: effect.clone(),
        consent,
        lease_until_ms: checkpoint
            .lease_until_ms
            .ok_or(SessionError::InvalidState)?,
        target: binding.target.clone(),
        task: ir.prepared().invocation().data().task.id.clone(),
    });
    authority.current()?;
    let connector = connector_host(&authority)?;
    connector
        .lifecycle(&binding.target, ConnectorLifecycleCommand::Connect)
        .map_err(|_| SessionError::Unavailable)?;
    let inventory = connector
        .discover(&binding.target)
        .map_err(|_| SessionError::Unavailable)?;
    let requests = bind_connector_proposals(ir, verified, &binding, &inventory)
        .map_err(|_| SessionError::StaleRevision)?;
    for bound in &requests {
        connector
            .recovery_support(&bound.request, None)
            .map_err(|_| SessionError::InvalidInteraction)?;
    }
    let consent = ConnectorBatchConsent {
        binding: &effect.action,
        grant: &authority.consent,
        accepted_revision: effect.action.issued_revision.next()?,
        authority: authority.as_ref(),
        now_ms: &super::super::claim::now_ms,
    };
    ConnectorProposalDispatcher::new(CurrentBinder { run, requests }, connector)
        .dispatch_approved(ir, verified, &effect.batch, &consent)
        .map_err(|_| SessionError::AuthorityDenied)
}
