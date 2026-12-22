//! Private launcher admission for interpretation only. No session or invocation authority.
use super::*;
use crate::local_inference::HttpLocalInferenceAdapter;
use gateway_application::{
    codex::{FacadeError, RequestContext, ScopeBinding, security},
    natural_language::{Outcome, Submission},
};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const TOOL: &str = "cg_text_submit_v1";
pub(crate) const OPERATION: &str = "text.submit";
pub(crate) fn tool() -> Value {
    json!({"name":TOOL,"description":"Interpret a captured request without starting a session.",
        "inputSchema":{"type":"object","additionalProperties":false,
        "required":["schema_version","operation","scope","input"],
        "properties":{"schema_version":{"const":"1.0"},"operation":{"const":OPERATION},
        "scope":gateway_application::codex::contracts::artifact("common.schema.json").unwrap()["$defs"]["scope"],
        "input":{"type":"object","additionalProperties":false,
        "required":["version","scope","command_id","correlation_id","capture_digest","text"],
        "properties":{"version":{"const":"1.0"},"scope":{"type":"string","maxLength":128},
        "command_id":{"type":"string","maxLength":128},"correlation_id":{"type":"string","maxLength":128},
        "capture_digest":{"type":"string","pattern":"^[a-f0-9]{64}$"},
        "text":{"type":"string","minLength":1,"maxLength":4096}}}}}})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema_version: String,
    operation: String,
    scope: Value,
    input: Submission,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Admission {
    capture: InterpretationContextData,
    cgsl: String,
    approval_digest: ContentDigest,
    model: Option<Model>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    port: std::num::NonZeroU16,
    pin: ModelPin,
}

fn now() -> Result<UnixTimestamp, FacadeError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FacadeError::StaleRevision)?
        .as_secs();
    Ok(UnixTimestamp::new(seconds as i64))
}

impl Admission {
    pub(crate) fn submit(
        &self,
        request: &Value,
        binding: &ScopeBinding,
        ctx: &RequestContext,
        current: impl Fn() -> Result<(), FacadeError>,
    ) -> Result<Value, FacadeError> {
        if !security::credential_free(request) {
            return Err(FacadeError::SensitivityDenied);
        }
        let req: Request =
            serde_json::from_value(request.clone()).map_err(|_| FacadeError::InvalidInput)?;
        if req.schema_version != "1.0" || req.input.version != SchemaVersion::V1 {
            return Err(FacadeError::UnsupportedVersion);
        }
        if req.operation != OPERATION {
            return Err(FacadeError::InvalidInput);
        }
        if req.scope != binding.scope
            || req.input.scope != binding.canonical_scope
            || self.capture.binding.scope != binding.canonical_scope
        {
            return Err(FacadeError::ScopeDenied);
        }
        if req.input.text.len() > 4096 {
            return Err(FacadeError::LimitExceeded);
        }
        current()?;
        let at = now()?;
        let capture = InterpretationContext::admit(self.capture.clone(), self, at)
            .map_err(|_| FacadeError::StaleRevision)?;
        let adapter = self
            .model
            .as_ref()
            .map(|m| {
                let remaining = ctx
                    .deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .as_secs();
                if remaining == 0 {
                    return Err(FacadeError::Timeout);
                }
                HttpLocalInferenceAdapter::new(
                    format!("http://127.0.0.1:{}", m.port),
                    remaining.min(30) as u32,
                )
                .map(|a| (a, m.pin.clone()))
                .map_err(|_| FacadeError::InvalidInput)
            })
            .transpose()?;
        let host = GroundedHost::configured(
            self,
            adapter.as_ref().map(|(a, p)| (a, p.clone())),
            &[self.cgsl.as_bytes()],
        )
        .map_err(|_| FacadeError::InvalidInput)?;
        let lookup = CapturedInterpretationLookup::default();
        ctx.check()?;
        let response = CompletenessValidator {
            resolver: DeterministicInterpretationResolver {
                host: &host,
                registry: &lookup,
                project: &lookup,
            },
        }
        .submit_text(&capture, req.input, at, None);
        current()?;
        capture
            .revalidate(self, now()?)
            .map_err(|_| FacadeError::StaleRevision)?;
        // Keep task data, pins and question evidence inside the admitted host.
        let outcome = match response.outcome {
            Outcome::Validated { revision, .. } => {
                json!({"status":"validated","revision":revision})
            }
            Outcome::Clarification { .. } => json!({"status":"clarification"}),
            Outcome::Rejected { reason } => json!({"status":"rejected","reason":reason}),
        };
        Ok(
            json!({"schema_version":"1.0","status":if outcome["status"]=="rejected" {"rejected"}else{"ok"},
            "result":{"version":response.version,"command_id":response.command_id,"correlation_id":response.correlation_id,"outcome":outcome}}),
        )
    }
}

impl InterpretationHost for Admission {
    fn authenticate(&self, b: &InterpretationBinding) -> Result<(), InterpretationError> {
        (b == &self.capture.binding)
            .then_some(())
            .ok_or(InterpretationError::Admission)
    }
    fn validate_basis(&self, p: &InterpretationPin, _: UnixTimestamp) -> bool {
        self.capture.basis_refs.contains(p)
    }
    fn validate_projection(&self, data: &InterpretationContextData) -> bool {
        data == &self.capture
    }
    fn validate_fact(
        &self,
        f: &InterpretationFact,
        _: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        if !now().is_ok_and(|time| time < f.valid_until) {
            return Err(SemanticGapReason::StaleReference);
        }
        (self.capture.relevant_facts.contains(f)
            || self.capture.aliases.iter().any(|a| &a.fact == f))
        .then_some(())
        .ok_or(SemanticGapReason::InvalidReference)
    }
    fn validate_query(&self, b: &InterpretationBinding, q: &InterpretationQuery) -> bool {
        self.authenticate(b).is_ok()
            && q.field.to_string() == "target"
            && matches!(
                q.expression,
                ReferenceExpression::Entity(EntityQuery::Alias { .. })
            )
    }
}
impl CompletenessHost for Admission {
    fn validate_requirements(
        &self,
        b: &InterpretationBinding,
        _: &ContentDigest,
        fields: &[SemanticField],
    ) -> bool {
        matches!(fields, [f] if f.requirement == SemanticFieldRequirement::Mandatory && self.validate_query(b, &f.query))
    }
}
impl SemanticReferenceValidator for Admission {
    fn validate(
        &self,
        _: &SemanticTaskData,
        r: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        self.capture
            .basis_refs
            .iter()
            .any(|p| {
                p.scope == r.scope
                    && p.id.as_str() == r.id
                    && p.contract == r.contract
                    && p.contract_version == r.contract_version
                    && p.revision == r.revision
                    && p.digest == r.digest
            })
            .then_some(())
            .ok_or(ValidationError::InvalidStateCombination {
                reason: "unadmitted reference",
            })
    }
}
impl SemanticProposalHost for Admission {
    fn validate_meaning(&self, t: &SemanticTaskIR, b: &CompletenessResult) -> bool {
        b.is_complete()
            && matches!(b.decisions.as_slice(), [d] if d.resolution.require_resolved() == Ok(&InterpretationValue::Target(t.data().target.clone())))
    }
    fn validate_permissions(&self, t: &SemanticTaskIR, _: &CompletenessResult) -> bool {
        t.data().capability_requirements.is_empty() && t.data().process.is_none()
    }
}
impl UtteranceAuthority for Admission {
    fn confirms(&self, b: &InterpretationBinding, text: &str, canonical: &str) -> bool {
        // An operator attests the exact tuple independently of model output.
        let Ok(bytes) = serde_json::to_vec(&(b, text, canonical)) else {
            return false;
        };
        self.authenticate(b).is_ok()
            && format!("{:x}", Sha256::digest(text)) == b.input.digest.as_str()
            && format!("{:x}", Sha256::digest(bytes)) == self.approval_digest.as_str()
    }
}
