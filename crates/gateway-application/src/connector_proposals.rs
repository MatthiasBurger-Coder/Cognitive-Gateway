//! Verified EPIC-06 tool proposals bridged to policy-gated EPIC-07 calls.
//!
//! Proposals stay data until verified. A trusted binder resolves each proposal
//! against the current task/session and emits only a typed connector request;
//! `ConnectorApplicationPort` performs current CG-09 admission and dispatch.
//! A returned observation is not a goal-completion claim.

use crate::prompt_rendering::ToolDefinition;
use crate::{
    connector_results::ConnectorResult,
    connectors::{
        ConnectorApplicationPort, ConnectorFailure, ConnectorInventory, ConnectorObservation,
        ConnectorRequest, ConnectorTarget,
    },
    output_verification::VerifiedOutput,
    prompt_ir::{InvocationAdmissionPort, InvocationIr},
    sessions::{
        ActionBinding, ConsentStatus, InteractionAuthorityPort, RecordRef, Revision, SessionError,
        VerifiedConsent, content_reference,
    },
};
use gateway_domain::{
    ContentDigest, NonEmptyText, PlanStepId, ResolvedReference, TaskId, TypedValue,
    output_verification::ToolCallProposal, prompt_ir::InvocationIrIdentity,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Trusted current-session binding. The implementation must revalidate the
/// invocation and bind step/execution identity to current admitted session
/// state. Model-selected capability and arguments are proposals only.
pub trait ConnectorProposalBindingPort {
    fn validate_current(&self, invocation: &InvocationIr) -> Result<(), ProposalError>;
    /// Final current-session check after binding/discovery callbacks. Custom
    /// binders must prove the exact bound coordinates, not merely task scope.
    fn validate_bound_current(
        &self,
        invocation: &InvocationIr,
        bound: &BoundConnectorProposal,
    ) -> Result<(), ProposalError>;
    fn bind(
        &self,
        invocation: &InvocationIr,
        proposal: &ToolCallProposal,
        ordinal: usize,
    ) -> Result<BoundConnectorProposal, ProposalError>;
}

/// Current host-owned session coordinates for one admitted model invocation.
pub struct ConnectorSessionBinding {
    pub target: ConnectorTarget,
    pub step: PlanStepId,
    pub execution: NonEmptyText,
}

/// Host boundary for deriving task/step/execution authority from current
/// session state. The model never supplies these values.
pub trait ConnectorSessionBindingPort {
    fn current_binding(
        &self,
        invocation: &InvocationIr,
    ) -> Result<ConnectorSessionBinding, ProposalError>;
}

/// Reusable trusted binder over the current InvocationIR admission, session
/// identity, and canonical connector inventory. Discovery only supplies a
/// capability mapping; the subsequent invoke still performs current CG-09
/// authorization and immediate pre-effect revalidation.
pub struct CanonicalConnectorProposalBinder<A, S, C> {
    admission: A,
    session: S,
    connectors: C,
}

impl<A, S, C> CanonicalConnectorProposalBinder<A, S, C> {
    pub fn new(admission: A, session: S, connectors: C) -> Self {
        Self {
            admission,
            session,
            connectors,
        }
    }
}

impl<A, S, C> ConnectorProposalBindingPort for CanonicalConnectorProposalBinder<A, S, C>
where
    A: InvocationAdmissionPort,
    S: ConnectorSessionBindingPort,
    C: ConnectorApplicationPort,
{
    fn validate_current(&self, invocation: &InvocationIr) -> Result<(), ProposalError> {
        crate::prompt_ir::validate_current(invocation, &self.admission)
            .map_err(|_| ProposalError::StaleInvocation)?;
        let binding = self.session.current_binding(invocation)?;
        if binding.target.scope != invocation.prepared().invocation().data().task.scope {
            return Err(ProposalError::StaleInvocation);
        }
        Ok(())
    }

    fn validate_bound_current(
        &self,
        invocation: &InvocationIr,
        bound: &BoundConnectorProposal,
    ) -> Result<(), ProposalError> {
        crate::prompt_ir::validate_current(invocation, &self.admission)
            .map_err(|_| ProposalError::StaleInvocation)?;
        let current = self.session.current_binding(invocation)?;
        if current.target != bound.request.target
            || current.step != bound.request.step
            || current.execution != bound.request.execution
        {
            return Err(ProposalError::StaleInvocation);
        }
        Ok(())
    }

    fn bind(
        &self,
        invocation: &InvocationIr,
        proposal: &ToolCallProposal,
        ordinal: usize,
    ) -> Result<BoundConnectorProposal, ProposalError> {
        self.validate_current(invocation)?;
        let binding = self.session.current_binding(invocation)?;
        let inventory = self
            .connectors
            .discover(&binding.target)
            .map_err(ProposalError::Connector)?;
        let tool = invocation
            .prompt()
            .tools()
            .get(&proposal.capability.id)
            .ok_or(ProposalError::InvalidProposal)?;
        bind_canonical_data(
            &invocation.identity(),
            &invocation.prepared().invocation().data().task,
            tool,
            proposal,
            ordinal,
            binding,
            &inventory,
        )
    }
}

fn bind_canonical_data(
    identity: &InvocationIrIdentity,
    task: &ResolvedReference<TaskId>,
    tool: &ToolDefinition,
    proposal: &ToolCallProposal,
    ordinal: usize,
    binding: ConnectorSessionBinding,
    inventory: &ConnectorInventory,
) -> Result<BoundConnectorProposal, ProposalError> {
    if inventory.target != binding.target || binding.target.scope != task.scope {
        return Err(ProposalError::StaleInvocation);
    }
    let mut matching = inventory
        .capabilities
        .iter()
        .filter(|entry| entry.capability == proposal.capability.id);
    let capability = matching.next().ok_or(ProposalError::InvalidProposal)?;
    if matching.next().is_some() {
        return Err(ProposalError::InvalidProposal);
    }
    let pin = tool
        .connector_inventory
        .as_ref()
        .ok_or(ProposalError::StaleInvocation)?;
    tool.validate_connector_binding()
        .map_err(|_| ProposalError::StaleInvocation)?;
    if proposal.capability != tool.binding
        || proposal.capability.scope != task.scope
        || !tool.input.accepts(&proposal.arguments)
    {
        return Err(ProposalError::InvalidProposal);
    }
    if pin.connector != binding.target.connector
        || pin.scope != binding.target.scope
        || pin.revision != inventory.revision
        || pin.argument_schema_digest != capability.argument_schema_digest
    {
        return Err(ProposalError::StaleInvocation);
    }
    let correlation = proposal_correlation(identity, proposal, ordinal, &binding)?;
    Ok(BoundConnectorProposal {
        request: ConnectorRequest {
            target: inventory.target.clone(),
            capability: capability.capability.clone(),
            class: capability.class,
            inventory_revision: inventory.revision.clone(),
            arguments: typed_arguments(&proposal.arguments)?,
            task: task.id.clone(),
            step: binding.step,
            execution: binding.execution,
            correlation,
        },
    })
}

fn proposal_correlation(
    identity: &InvocationIrIdentity,
    proposal: &ToolCallProposal,
    ordinal: usize,
    binding: &ConnectorSessionBinding,
) -> Result<NonEmptyText, ProposalError> {
    // Equal argument payloads can intentionally describe distinct ordered
    // effects. The actual native identity and ordinal bind each instance.
    let bytes = serde_json::to_vec(&(
        "cg.connector-proposal-correlation/3.0",
        identity,
        binding.target.connector.as_str(),
        binding.target.scope.as_str(),
        binding.step.as_str(),
        binding.execution.as_str(),
        ordinal,
        proposal,
    ))
    .map_err(|_| ProposalError::InvalidProposal)?;
    let digest = gateway_domain::context_content_digest(&bytes);
    NonEmptyText::new(format!("proposal-{}", digest.as_str()))
        .map_err(|_| ProposalError::InvalidProposal)
}

fn typed_arguments(
    value: &Value,
) -> Result<std::collections::BTreeMap<NonEmptyText, TypedValue>, ProposalError> {
    let Value::Object(object) = value else {
        return Err(ProposalError::InvalidProposal);
    };
    object
        .iter()
        .map(|(name, value)| {
            let name =
                NonEmptyText::new(name.clone()).map_err(|_| ProposalError::InvalidProposal)?;
            let value = match value {
                Value::Bool(v) => TypedValue::Boolean(*v),
                Value::Number(v) => {
                    TypedValue::Integer(v.as_i64().ok_or(ProposalError::InvalidProposal)?)
                }
                Value::String(v) => {
                    TypedValue::string(v.clone()).map_err(|_| ProposalError::InvalidProposal)?
                }
                _ => return Err(ProposalError::InvalidProposal),
            };
            Ok((name, value))
        })
        .collect()
}

#[derive(Clone)]
pub struct BoundConnectorProposal {
    pub request: ConnectorRequest,
}

/// Serializable coordinates for an exact ordered batch. This is suitable for
/// binding a consent record and does not grant connector authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalBatchBinding {
    invocation: InvocationIrIdentity,
    ordered_requests: Vec<ContentDigest>,
}

impl ProposalBatchBinding {
    pub fn invocation_id(&self) -> &gateway_domain::ReferenceId {
        &self.invocation.invocation_id
    }

    pub(crate) fn invocation_digest(&self) -> &ContentDigest {
        &self.invocation.invocation_digest
    }

    pub fn ordered_requests(&self) -> &[ContentDigest] {
        &self.ordered_requests
    }

    /// The session attaches these references to its current action binding.
    /// Both references cover ordered requests, whose digests include all
    /// canonical typed arguments and execution coordinates.
    pub fn action_references(&self) -> Result<(RecordRef, RecordRef), SessionError> {
        if self.ordered_requests.is_empty() {
            return Err(SessionError::InvalidInteraction);
        }
        let action = serde_json::to_vec(&("cg.connector-proposal-action/1.0", self))
            .map_err(|_| SessionError::InvalidInput)?;
        let arguments = serde_json::to_vec(&(
            "cg.connector-proposal-arguments/1.0",
            &self.ordered_requests,
        ))
        .map_err(|_| SessionError::InvalidInput)?;
        Ok((
            content_reference("connector-proposal-action", &action)?,
            content_reference("connector-proposal-arguments", &arguments)?,
        ))
    }
}

/// Live interaction authority for a batch released by an authenticated
/// session. The caller obtains `binding` and `accepted_revision` from the
/// current fenced session and independently reconstructs its authority pins.
pub struct ConnectorBatchConsent<'a> {
    pub binding: &'a ActionBinding,
    pub accepted_revision: Revision,
    pub grant: &'a VerifiedConsent,
    pub authority: &'a dyn InteractionAuthorityPort,
    pub now_ms: &'a dyn Fn() -> Result<u64, SessionError>,
}

impl ConnectorBatchConsent<'_> {
    fn validate(&self, batch: &ProposalBatchBinding) -> Result<(), ProposalError> {
        let (action, arguments) = batch
            .action_references()
            .map_err(|_| ProposalError::InvalidProposal)?;
        if self.binding.action != action || self.binding.arguments != arguments {
            return Err(ProposalError::StaleInvocation);
        }
        let status = self
            .authority
            .live_status(self.grant)
            .map_err(|_| ProposalError::PolicyDenied)?;
        let live = matches!(status, ConsentStatus::Granted(grant) if grant.as_ref() == self.grant);
        self.grant
            .check_dispatch(
                self.binding,
                self.accepted_revision,
                (self.now_ms)().map_err(|_| ProposalError::PolicyDenied)?,
                !live,
            )
            .map_err(|_| ProposalError::PolicyDenied)
    }
}

/// Proposal-capable connector adapters must authorize without invoking a tool.
/// The returned authorization is tied to the exact request and can be consumed
/// once. The ordinary connector application API remains available to other callers.
pub trait ConnectorProposalDispatchPort {
    type Authorization<'a>: ConnectorProposalAuthorization
    where
        Self: 'a;

    fn authorize_proposal(
        &self,
        request: &ConnectorRequest,
    ) -> Result<Self::Authorization<'_>, ConnectorFailure>;
}

pub trait ConnectorProposalAuthorization {
    /// Recheck current inventory, policy and consent without starting an effect.
    fn validate(&self) -> Result<(), ConnectorFailure>;

    /// Revalidate the exact authorization and the originating session before
    /// transport can send the request.
    fn invoke(
        self,
        validate_session: &dyn Fn() -> Result<(), ConnectorFailure>,
    ) -> Result<ConnectorObservation, ConnectorFailure>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalError {
    StaleInvocation,
    InvalidProposal,
    PolicyDenied,
    Connector(ConnectorFailure),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchedProposal {
    pub ordinal: usize,
    /// Exact host-bound request that crossed ConnectorApplicationPort. It is
    /// retained for post-effect read correlation and immutable session audit.
    pub request: ConnectorRequest,
    pub observation: ConnectorObservation,
}

/// Successful observations are retained if a later proposal fails. `Complete`
/// means every proposed connector call returned a validated observation; it
/// never means the requested task goal is complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalBatch {
    pub invocation: gateway_domain::ContentDigest,
    pub all_calls_returned: bool,
    pub results: Vec<DispatchedProposal>,
    pub failure: Option<(usize, ProposalError)>,
}

pub struct ConnectorProposalDispatcher<B, C> {
    binder: B,
    connectors: C,
}

impl<B, C> ConnectorProposalDispatcher<B, C> {
    pub fn new(binder: B, connectors: C) -> Self {
        Self { binder, connectors }
    }
}

fn check_verified(
    invocation: &InvocationIr,
    verified: &VerifiedOutput,
) -> Result<(), ProposalError> {
    if verified.record().admitted_invocation != invocation.identity()
        || verified.output().data().invocation != invocation.identity()
    {
        return Err(ProposalError::StaleInvocation);
    }
    Ok(())
}

pub fn connector_proposal_batch_binding(
    invocation: &InvocationIr,
    pending: &[BoundConnectorProposal],
) -> Result<ProposalBatchBinding, ProposalError> {
    let ordered_requests = pending
        .iter()
        .map(|bound| {
            crate::sessions::connector_request_digest(&bound.request)
                .map_err(|_| ProposalError::InvalidProposal)
        })
        .collect::<Result<_, _>>()?;
    Ok(ProposalBatchBinding {
        invocation: invocation.identity(),
        ordered_requests,
    })
}

/// Deterministic binding against a supplied inventory. The caller owns
/// provenance and must rebind against fresh discovery before any dispatch.
pub fn bind_connector_proposals(
    invocation: &InvocationIr,
    verified: &VerifiedOutput,
    binding: &ConnectorSessionBinding,
    inventory: &ConnectorInventory,
) -> Result<Vec<BoundConnectorProposal>, ProposalError> {
    check_verified(invocation, verified)?;
    let task = &invocation.prepared().invocation().data().task;
    verified
        .output()
        .data()
        .tools
        .iter()
        .enumerate()
        .map(|(ordinal, proposal)| {
            let tool = invocation
                .prompt()
                .tools()
                .get(&proposal.capability.id)
                .ok_or(ProposalError::InvalidProposal)?;
            bind_canonical_data(
                &invocation.identity(),
                task,
                tool,
                proposal,
                ordinal,
                ConnectorSessionBinding {
                    target: binding.target.clone(),
                    step: binding.step.clone(),
                    execution: binding.execution.clone(),
                },
                inventory,
            )
        })
        .collect()
}

impl<B: ConnectorProposalBindingPort, C> ConnectorProposalDispatcher<B, C> {
    /// Resolve verified proposal data to consent coordinates before any tool
    /// call. Discovery is allowed and connector authorization is deferred.
    pub fn prepare(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
    ) -> Result<ProposalBatchBinding, ProposalError> {
        check_verified(invocation, verified)?;
        let requests = self
            .bind_proposals(invocation, verified)
            .map_err(|(_, error)| error)?;
        for request in &requests {
            self.binder.validate_bound_current(invocation, request)?;
        }
        connector_proposal_batch_binding(invocation, &requests)
    }

    fn bind_proposals(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
    ) -> Result<Vec<BoundConnectorProposal>, (usize, ProposalError)> {
        let proposals = &verified.output().data().tools;
        let mut pending = Vec::with_capacity(proposals.len());
        for (ordinal, proposal) in proposals.iter().enumerate() {
            let failure = |error| (ordinal, error);
            self.binder.validate_current(invocation).map_err(failure)?;
            let bound = self
                .binder
                .bind(invocation, proposal, ordinal)
                .map_err(failure)?;
            validate_bound(invocation, proposal, &bound).map_err(failure)?;
            // Discovery can change the originating invocation or coordinates.
            self.binder
                .validate_bound_current(invocation, &bound)
                .map_err(failure)?;
            pending.push(bound);
        }
        Ok(pending)
    }
}

impl<B: ConnectorProposalBindingPort, C: ConnectorProposalDispatchPort>
    ConnectorProposalDispatcher<B, C>
{
    /// Bind and authorize the entire verified batch before the first tool call.
    pub fn dispatch(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
    ) -> Result<ProposalBatch, ProposalError> {
        self.dispatch_batch(invocation, verified, None, None)
    }

    /// Rebind live proposal data and compare it to the exact ordered batch
    /// retained before approval. The connector still checks current consent,
    /// policy and inventory for every request.
    pub fn dispatch_prepared(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
        expected: &ProposalBatchBinding,
    ) -> Result<ProposalBatch, ProposalError> {
        self.dispatch_batch(invocation, verified, Some(expected), None)
    }

    /// Release only the batch approved by the current interaction authority.
    /// Native connector policy and consent checks still run for each request.
    pub fn dispatch_approved(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
        expected: &ProposalBatchBinding,
        consent: &ConnectorBatchConsent<'_>,
    ) -> Result<ProposalBatch, ProposalError> {
        self.dispatch_batch(invocation, verified, Some(expected), Some(consent))
    }

    fn dispatch_batch(
        &self,
        invocation: &InvocationIr,
        verified: &VerifiedOutput,
        expected: Option<&ProposalBatchBinding>,
        consent: Option<&ConnectorBatchConsent<'_>>,
    ) -> Result<ProposalBatch, ProposalError> {
        check_verified(invocation, verified)?;
        let mut batch = ProposalBatch {
            invocation: invocation.identity().invocation_digest,
            all_calls_returned: false,
            results: Vec::with_capacity(verified.output().data().tools.len()),
            failure: None,
        };
        let pending = match self.bind_proposals(invocation, verified) {
            Ok(pending) => pending,
            Err(failure) => {
                batch.failure = Some(failure);
                return Ok(batch);
            }
        };
        let validate_consent = || {
            if let Some((consent, expected)) = consent.zip(expected) {
                consent.validate(expected)?;
            }
            Ok(())
        };
        if let Some(expected) = expected {
            if expected != &connector_proposal_batch_binding(invocation, &pending)? {
                return Err(ProposalError::StaleInvocation);
            }
            if consent.is_some_and(|approval| {
                pending
                    .iter()
                    .any(|bound| bound.request.step.as_str() != approval.binding.step.as_str())
            }) {
                return Err(ProposalError::StaleInvocation);
            }
            validate_consent()?;
        }
        let mut authorized = Vec::with_capacity(pending.len());
        for (ordinal, bound) in pending.into_iter().enumerate() {
            match self.connectors.authorize_proposal(&bound.request) {
                Ok(authorization) => authorized.push((bound, authorization)),
                Err(error) => {
                    batch.failure = Some((ordinal, ProposalError::Connector(error)));
                    return Ok(batch);
                }
            }
        }
        // Later authorization can invalidate an earlier grant or its session
        // binding. Recheck every prepared call before releasing the first.
        for (ordinal, (bound, authorization)) in authorized.iter().enumerate() {
            let current = authorization
                .validate()
                .map_err(ProposalError::Connector)
                .and_then(|()| self.binder.validate_bound_current(invocation, bound))
                .and_then(|()| validate_consent());
            if let Err(error) = current {
                batch.failure = Some((ordinal, error));
                return Ok(batch);
            }
        }
        for (ordinal, (bound, authorization)) in authorized.into_iter().enumerate() {
            let validate_session = || {
                self.binder
                    .validate_bound_current(invocation, &bound)
                    .and_then(|()| validate_consent())
                    .map_err(|_| ConnectorFailure {
                        code: crate::connectors::ConnectorFailureCode::PermissionDenied,
                        effect: crate::connectors::ConnectorEffect::NotDispatched,
                        correlation: bound.request.correlation.clone(),
                    })
            };
            match authorization.invoke(&validate_session) {
                Ok(observation) => {
                    if ConnectorResult::validate_for_request(&bound.request, &observation).is_err()
                    {
                        let mutating = matches!(
                            bound.request.class,
                            crate::connectors::ConnectorOperationClass::Mutate
                                | crate::connectors::ConnectorOperationClass::Admin
                        );
                        batch.failure = Some((
                            ordinal,
                            ProposalError::Connector(ConnectorFailure {
                                code: crate::connectors::ConnectorFailureCode::StaleResult,
                                effect: if mutating {
                                    crate::connectors::ConnectorEffect::Unknown
                                } else {
                                    observation.metadata.effect
                                },
                                correlation: bound.request.correlation.clone(),
                            }),
                        ));
                        return Ok(batch);
                    }
                    batch.results.push(DispatchedProposal {
                        ordinal,
                        request: bound.request,
                        observation,
                    });
                }
                Err(error) => {
                    batch.failure = Some((ordinal, ProposalError::Connector(error)));
                    return Ok(batch);
                }
            }
        }
        batch.all_calls_returned = true;
        Ok(batch)
    }
}

fn validate_bound(
    invocation: &InvocationIr,
    proposal: &ToolCallProposal,
    bound: &BoundConnectorProposal,
) -> Result<(), ProposalError> {
    let request = &bound.request;
    let task = &invocation.prepared().invocation().data().task;
    if request.capability != proposal.capability.id
        || request.target.scope != task.scope
        || request.task != task.id
        || arguments_json(&request.arguments)? != proposal.arguments
        || proposal.capability.scope != task.scope
    {
        return Err(ProposalError::InvalidProposal);
    }
    Ok(())
}

fn arguments_json(
    arguments: &std::collections::BTreeMap<gateway_domain::NonEmptyText, TypedValue>,
) -> Result<Value, ProposalError> {
    let mut values = Map::new();
    for (name, value) in arguments {
        let value = match value {
            TypedValue::Boolean(v) => Value::Bool(*v),
            TypedValue::Integer(v) => Value::from(*v),
            TypedValue::String(v) => Value::String(v.as_str().to_owned()),
            TypedValue::Symbol(v) => Value::String(v.as_str().to_owned()),
            TypedValue::Decimal(_) | TypedValue::Set(_) => {
                return Err(ProposalError::InvalidProposal);
            }
        };
        values.insert(name.as_str().to_owned(), value);
    }
    Ok(Value::Object(values))
}

#[cfg(test)]
#[path = "connector_proposals/tests.rs"]
mod tests;
