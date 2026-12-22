//! Private launcher admission. Only a validated submission may request a session.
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
    json!({"name":TOOL,"description":"Interpret a captured request. Set start_session to true only to start a registered read-only session.",
        "inputSchema":{"type":"object","additionalProperties":false,
        "required":["schema_version","operation","scope","input"],
        "properties":{"start_session":{"type":"boolean"},"schema_version":{"const":"1.0"},"operation":{"const":OPERATION},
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
    #[serde(default)]
    start_session: bool,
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
        start: impl FnOnce(
            &str,
            &SemanticTaskIR,
            &ContentDigest,
            &ReferenceId,
        ) -> Result<Value, &'static str>,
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
        let text = req.input.text.clone();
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
            Outcome::Validated { task, revision, .. } if req.start_session => {
                match start(&text, &task, &revision, &response.command_id) {
                    Ok(session) => json!({"status":"started","session":session}),
                    Err(code) => return Ok(gateway_application::codex::contracts::failure(code)),
                }
            }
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

impl Admission {
    /// Rebuild the operator-approved task without new inference. Admission
    /// fixes one shape, the exact utterance and the entire scoped capture.
    pub(crate) fn artifact_input(
        &self,
        text: &str,
        plan: &gateway_application::sessions::RecordRef,
    ) -> Result<(SemanticTaskIR, ContentDigest, ContentDigest), FacadeError> {
        let context = InterpretationContext::admit(self.capture.clone(), self, now()?)
            .map_err(|_| FacadeError::StaleRevision)?;
        let host = GroundedHost::<_, HttpLocalInferenceAdapter>::configured(
            self,
            None,
            &[self.cgsl.as_bytes()],
        )
        .map_err(|_| FacadeError::InvalidInput)?;
        let task = &host.shapes[0];
        let binding = context.binding();
        let at = now()?;
        // A live capture can outlast an individual target fact.
        let mut targets = self
            .capture
            .aliases
            .iter()
            .map(|a| &a.fact)
            .chain(&self.capture.relevant_facts)
            .filter(
                |f| matches!(&f.value, InterpretationValue::Target(t) if t == &task.data().target),
            )
            .peekable();
        if targets.peek().is_none()
            || targets.any(|f| self.validate_fact(f, at).is_err())
            || !self.confirms(
                binding,
                text,
                &task
                    .to_canonical_json()
                    .map_err(|_| FacadeError::InvalidInput)?,
            )
            || binding.host_basis.digest.as_str() != plan.digest().trim_start_matches("sha256:")
            || binding.task.as_ref().is_none_or(|t| t.id != task.data().id)
        {
            return Err(FacadeError::StaleRevision);
        }
        Ok((
            task.clone(),
            host.revision(binding, task.data().task_type),
            ContentDigest::new(context.digest()).map_err(|_| FacadeError::InvalidInput)?,
        ))
    }
}

impl gateway_application::semantic_planning::SemanticPlanningHost for Admission {
    fn validate_source(
        &self,
        task: &SemanticTaskIR,
        source: &DeclarativeContextSituationDocument,
        capabilities: &gateway_application::PlanningCapabilitySnapshot,
    ) -> Result<(), ValidationError> {
        // The launcher authenticates the complete source and capability
        // fingerprint via the registered Intent before accepting this mapping.
        if self.capture.binding.scope == task.data().target.reference.scope
            && capabilities.identity().strip_prefix("sha256:")
                == Some(self.capture.binding.host_basis.digest.as_str())
            && source
                .intent()
                .is_some_and(|i| Some(i.desired_state()) == task.data().desired_state.as_ref())
        {
            Ok(())
        } else {
            Err(ValidationError::InvalidStateCombination {
                reason: "unregistered semantic source",
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_application::sessions::content_reference;

    #[test]
    fn resume_rechecks_approved_input_plan_and_target_without_inference() {
        let text = "Inspect payments";
        let task = SemanticTaskIR::from_json(
            &include_str!("../../../../tests/fixtures/semantic-task-v1/minimal.json")
                .replace("project-x", "project-p")
                .replace("task-inspect", "task"),
        )
        .unwrap();
        let plan = content_reference("plan", b"registered").unwrap();
        let mut capture: InterpretationContextData = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/interpretation-v1/alias.json"
        ))
        .unwrap();
        capture.binding.input.digest =
            ContentDigest::new(format!("{:x}", Sha256::digest(text))).unwrap();
        capture.binding.host_basis.digest =
            ContentDigest::new(plan.digest().trim_start_matches("sha256:")).unwrap();
        for pin in [&capture.binding.input, &capture.binding.host_basis] {
            *capture
                .basis_refs
                .iter_mut()
                .find(|p| p.id == pin.id)
                .unwrap() = pin.clone();
        }
        capture.aliases.truncate(1);
        capture.relevant_facts.clear();
        capture.expires_at = UnixTimestamp::new(4_000_000_000);
        let alias = &mut capture.aliases[0];
        alias.kind = TargetKind::Artifact;
        alias.fact.value = InterpretationValue::Target(task.data().target.clone());
        alias.fact.valid_until = capture.expires_at;
        let bytes =
            serde_json::to_vec(&(&capture.binding, text, task.to_canonical_json().unwrap()))
                .unwrap();
        let mut admission = Admission {
            capture,
            approval_digest: ContentDigest::new(format!("{:x}", Sha256::digest(bytes))).unwrap(),
            cgsl: gateway_cgsl::serialize(&task).unwrap(),
            model: None,
        };
        assert_eq!(admission.artifact_input(text, &plan).unwrap().0, task);
        assert!(admission.artifact_input("Change payments", &plan).is_err());
        assert!(
            admission
                .artifact_input(text, &content_reference("plan", b"changed").unwrap())
                .is_err()
        );
        admission.capture.aliases[0].fact.valid_until = UnixTimestamp::new(200);
        assert_eq!(
            admission.artifact_input(text, &plan),
            Err(FacadeError::StaleRevision)
        );
    }
}
