//! Single-use local coding proposal transport. This does not change the
//! prompt interpreter or the connector tool renderer.
use super::patch::{Challenge, Patch};
use crate::model_adapters::{AdapterDiagnostic, AdapterKind, AdapterReceipt, HttpModelAdapter};
use gateway_application::{
    invocation_qualification::solver::{Observation, Qualified, Reason, Runner},
    invocation_resilience::{
        BoundedInvocationPort, BoundedInvocationRequest, InvocationAttemptResponse,
    },
};
use gateway_domain::{
    SchemaVersion, cognitive_routing::PrivacyBoundary,
    invocation_resilience::InvocationAttemptFailure, prompt_ir::InvocationIrIdentity,
    prompt_rendering::CountMode,
};
use serde::Deserialize;
use std::cell::{Cell, RefCell};

/// The observation comes from the isolated service supervisor under a live
/// reservation, including loaded artifact and current device capacity.
pub trait Supervisor {
    fn observe(&self, port: u16) -> (u64, Result<Observation, Reason>);
}

pub struct LocalProposal<'a> {
    port: u16,
    transport: HttpModelAdapter,
    supervisor: &'a dyn Supervisor,
    binding: RefCell<&'a mut Qualified>,
    challenge: &'a Challenge,
    sent: Cell<bool>,
    receipt: RefCell<Option<AdapterReceipt>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema_version: SchemaVersion,
    invocation: InvocationIrIdentity,
    result: Patch,
    references: [(); 0],
    tools: [(); 0],
}

fn fits(input: u64, output: u64, context: u64) -> bool {
    (1..=8192).contains(&input) && (1..=2048).contains(&output) && input + output <= context
}

impl<'a> LocalProposal<'a> {
    pub fn new(
        port: u16,
        supervisor: &'a dyn Supervisor,
        binding: &'a mut Qualified,
        challenge: &'a Challenge,
    ) -> Result<Self, AdapterDiagnostic> {
        if port == 0 || challenge.allowed.len() != 1 {
            return Err(AdapterDiagnostic::InvalidConfiguration);
        }
        Ok(Self {
            port,
            supervisor,
            binding: RefCell::new(binding),
            challenge,
            transport: HttpModelAdapter::new(
                AdapterKind::LocalServiceV1,
                format!("http://127.0.0.1:{port}"),
                None,
            )?,
            sent: Cell::new(false),
            receipt: RefCell::new(None),
        })
    }
    pub fn receipt(&self) -> Option<AdapterReceipt> {
        self.receipt.borrow().clone()
    }
    fn admitted(&self, r: &BoundedInvocationRequest<'_>) -> bool {
        let prepared = r.ir.prepared();
        let data = prepared.invocation().data();
        let tokens = r.rendered.rendered().accounting();
        if self.sent.replace(true)
            || tokens.count.mode != CountMode::Exact
            || tokens.count.usage.total() != Some(tokens.total_input_tokens)
            || prepared.provider().data().locality != PrivacyBoundary::OnDevice
            || !data.permitted_capabilities.is_empty()
            || tokens.reserved_output_tokens != u64::from(data.generation.data().max_output_tokens)
            || r.binding.invocation != r.ir.identity()
            || r.rendered.identity() != &r.ir.identity()
        {
            return false;
        }
        let (now, obs) = self.supervisor.observe(self.port);
        let mut binding = self.binding.borrow_mut();
        let Ok(identity) = binding.recheck(now, obs) else {
            return false;
        };
        let Runner::Local { artifact, .. } = &identity.runner else {
            return false;
        };
        let provenance = &identity.provenance;
        let capability = prepared.capability().data();
        let profile = &tokens.count.profile;
        provenance.family.as_str() == "qwen3"
            && artifact == &capability.model.digest
            && provenance.model == capability.model
            && provenance.runtime == prepared.provider().data().adapter
            && provenance.tokenizer.id == profile.tokenizer
            && provenance.tokenizer.revision == profile.tokenizer_version
            && provenance.generation_profile == profile.generation_profile
            && provenance.renderer.id == profile.renderer
            && provenance.renderer.revision == profile.template_version
            && fits(
                tokens.total_input_tokens,
                tokens.reserved_output_tokens,
                tokens.context_limit.min(u64::from(
                    identity.context_tokens.min(capability.context_limit),
                )),
            )
    }
}
impl BoundedInvocationPort for LocalProposal<'_> {
    fn invoke(&self, r: BoundedInvocationRequest<'_>) -> InvocationAttemptResponse {
        let failed = || InvocationAttemptResponse {
            output: Err(InvocationAttemptFailure::Hard),
            usage: None,
        };
        if !self.admitted(&r) {
            return failed();
        }
        let identity = r.ir.identity();
        let input = r.rendered.rendered().accounting().total_input_tokens;
        let output = r.rendered.rendered().accounting().reserved_output_tokens;
        let mut response = self.transport.invoke(r);
        let Some(receipt) = self.transport.observation().and_then(|o| o.receipt) else {
            return response;
        };
        let (now, obs) = self.supervisor.observe(self.port);
        if self.binding.borrow_mut().recheck(now, obs).is_err()
            || response
                .usage
                .as_ref()
                .is_none_or(|u| u.input_tokens != input || u.output_tokens > output)
        {
            response.output = Err(InvocationAttemptFailure::Hard);
            return response;
        }
        self.receipt.replace(Some(receipt));
        let valid = response
            .output
            .as_ref()
            .ok()
            .and_then(|raw| serde_json::from_slice::<Envelope>(raw).ok())
            .is_some_and(|e| {
                e.schema_version == SchemaVersion::V1
                    && e.invocation == identity
                    && e.references.is_empty()
                    && e.tools.is_empty()
                    && serde_json::to_vec(&e.result)
                        .ok()
                        .is_some_and(|bytes| self.challenge.parse(&bytes).is_ok())
            });
        if !valid {
            response.output = Err(InvocationAttemptFailure::Hard)
        }
        response
    }
}

#[test]
fn solver_qwen_counts_rendered_input_and_full_reservation() {
    assert!(fits(8192, 2048, 10240));
    assert!(!fits(8193, 2048, 16384));
    assert!(!fits(8192, 2049, 16384));
    assert!(!fits(8192, 2048, 10239));
    assert!(!fits(u64::MAX, u64::MAX, u64::MAX));
}
