//! Composition for the pre-session text ingress. Sources and model pins are
//! operator inputs. The client supplies only the application Submission.
use gateway_application::{
    completeness::*,
    interpretation::*,
    interpretation_adapters::*,
    local_inference::{LocalInferencePort, LocalInferenceRequest},
    natural_language::{NaturalLanguageHost, Rejection},
};
use gateway_domain::{interpretation::*, *};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const SUITE: &str = include_str!("../../../models/suites/natural-language-v1.json");

/// Authenticate an independently established interpretation of the entire
/// request. A successful model call or an allowed shape is insufficient.
/// A verifier without independent evidence must return false.
pub trait UtteranceAuthority: SemanticProposalHost {
    fn confirms(&self, binding: &InterpretationBinding, text: &str, canonical_task: &str) -> bool;
}

pub mod candidate;
mod transport;
pub(crate) use transport::{Admission, OPERATION, TOOL, tool};

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPin {
    pub id: String,
    pub version: String,
    pub artifact_digest: String,
    pub template_digest: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Annotation {
    action: Action,
    target: Option<String>,
    ambiguous: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Inspect,
    Analyze,
    Unknown,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum InferenceStatus {
    NotRequested,
    Unconfigured,
    Unavailable,
    InvalidResponse,
    PinVerified,
}

/// One homogeneous target kind per scoped catalog. No model-supplied task
/// data is copied into the compiled IR.
pub struct GroundedHost<'a, H, P> {
    authority: &'a H,
    model: Option<(LocalSemanticAdapter<'a, P>, ModelPin)>,
    shapes: Vec<SemanticTaskIR>,
    // The transport builds a fresh host for each submission.
    inference: std::sync::OnceLock<InferenceStatus>,
}

impl<'a, H: UtteranceAuthority, P: LocalInferencePort> GroundedHost<'a, H, P> {
    pub fn from_cgsl(
        authority: &'a H,
        model: &'a P,
        pin: ModelPin,
        sources: &[&[u8]],
    ) -> Result<Self, Rejection> {
        Self::configured(authority, Some((model, pin)), sources)
    }

    fn configured(
        authority: &'a H,
        model: Option<(&'a P, ModelPin)>,
        sources: &[&[u8]],
    ) -> Result<Self, Rejection> {
        if sources.is_empty() || sources.len() > 64 || sources.iter().any(|s| s.len() > 65536) {
            return Err(Rejection::ResourceLimit);
        }
        let mut shapes: Vec<SemanticTaskIR> = Vec::new();
        for source in sources {
            let compiled = gateway_cgsl::compile("admitted-profile", source)
                .map_err(|_| Rejection::InvalidMeaning)?;
            let task = compiled.task_shape().ok_or(Rejection::InvalidMeaning)?;
            let data = task.data();
            if !matches!(
                data.task_type,
                SemanticTaskType::Analyze | SemanticTaskType::Inspect
            ) || shapes.iter().any(|other| {
                let prior = other.data();
                prior.id != data.id
                    || prior.target.kind != data.target.kind
                    || prior.target.reference.scope != data.target.reference.scope
                    || (prior.task_type == data.task_type && prior.target == data.target)
            }) {
                return Err(Rejection::InvalidMeaning);
            }
            shapes.push(task.clone());
        }
        Ok(Self {
            authority,
            model: model.map(|(port, pin)| (LocalSemanticAdapter(port), pin)),
            shapes,
            inference: std::sync::OnceLock::new(),
        })
    }

    fn annotate(&self, text: &str) -> Result<Annotation, Rejection> {
        let (model, pin) = self.model.as_ref().ok_or(Rejection::Unavailable)?;
        infer_annotation(model, pin, text, SUITE)
    }

    fn revision(&self, binding: &InterpretationBinding, action: SemanticTaskType) -> ContentDigest {
        let bytes = serde_json::to_vec(&("grounded/1.0", binding, action, &self.shapes))
            .expect("typed semantic catalog");
        ContentDigest::new(format!("{:x}", Sha256::digest(bytes))).expect("SHA-256")
    }
}

fn infer_annotation<T: serde::de::DeserializeOwned>(
    model: &impl InterpretationAdapter,
    pin: &ModelPin,
    text: &str,
    spec: &str,
) -> Result<T, Rejection> {
    let suite: serde_json::Value = serde_json::from_str(spec).expect("bundled suite");
    let request = LocalInferenceRequest {
        schema_version: "1.0".into(),
        role: "semantic-interpreter".into(),
        input_contract: suite["input_contract"]
            .as_str()
            .expect("input contract")
            .into(),
        output_contract: suite["output_contract"]
            .as_str()
            .expect("output contract")
            .into(),
        prompt: text.to_owned(),
        output_schema: suite["output_schema"].clone(),
    };
    let response = model
        .propose(&request)
        .map_err(|_| Rejection::Unavailable)?;
    let p = &response.provenance;
    // The model service hashes the JSON-encoded system string (ASCII).
    let system = serde_json::to_vec(&suite["system"]).expect("suite JSON");
    if !valid_inference_envelope(&response, &request)
        || response.model_id != pin.id
        || response.artifact_digest != pin.artifact_digest
        || p.model_version != pin.version
        || p.template_digest != pin.template_digest
        || suite["id"] != p.prompt_version
        || p.system_digest != format!("sha256:{:x}", Sha256::digest(system))
    {
        return Err(Rejection::InvalidMeaning);
    }
    serde_json::from_value(response.proposal).map_err(|_| Rejection::InvalidMeaning)
}

fn target_query(
    binding: &InterpretationBinding,
    text: &str,
    label: String,
    kind: TargetKind,
) -> Result<InterpretationQuery, Rejection> {
    if label.len() > 256
        || label.trim() != label
        || label.is_empty()
        || label.chars().any(char::is_control)
    {
        return Err(Rejection::InvalidMeaning);
    }
    let start = text.find(&label).ok_or(Rejection::InvalidMeaning)?;
    if text.rfind(&label) != Some(start) {
        return Err(Rejection::AmbiguousInput);
    }
    target_expression(
        binding,
        kind,
        (start, start + label.len()),
        ReferenceExpression::Entity(EntityQuery::Alias {
            label: NonEmptyText::new(label).map_err(|_| Rejection::InvalidMeaning)?,
            kind,
        }),
    )
}

fn target_expression(
    binding: &InterpretationBinding,
    kind: TargetKind,
    span: (usize, usize),
    expression: ReferenceExpression,
) -> Result<InterpretationQuery, Rejection> {
    let query = InterpretationQuery {
        field: "target".parse().expect("static path"),
        expected: ExpectedMeaning::Target(kind),
        span,
        expression,
        subject: None,
        provenance: Provenance::new(
            ProvenanceId::new(binding.request.as_str()).map_err(|_| Rejection::InvalidContext)?,
            SourceKind::Caller,
            SourceId::new(binding.input.id.as_str()).map_err(|_| Rejection::InvalidContext)?,
            binding.input.id.as_str(),
        )
        .map_err(|_| Rejection::InvalidContext)?,
    };
    Ok(query)
}

impl<H: UtteranceAuthority, P: LocalInferencePort> NaturalLanguageHost for GroundedHost<'_, H, P> {
    fn requirements(
        &self,
        binding: &InterpretationBinding,
        text: &str,
    ) -> Result<(ContentDigest, Vec<SemanticField>), Rejection> {
        let profile = self.shapes[0].data();
        if profile.target.reference.scope != binding.scope
            || binding.task.as_ref().is_none_or(|t| t.id != profile.id)
        {
            return Err(Rejection::BindingMismatch);
        }
        let response = self.annotate(text);
        self.inference.get_or_init(|| match response {
            Ok(_) => InferenceStatus::PinVerified,
            Err(_) if self.model.is_none() => InferenceStatus::Unconfigured,
            Err(Rejection::Unavailable) => InferenceStatus::Unavailable,
            Err(_) => InferenceStatus::InvalidResponse,
        });
        let annotation = response?;
        if annotation.ambiguous {
            return Err(Rejection::AmbiguousInput);
        }
        let action = match annotation.action {
            Action::Inspect => SemanticTaskType::Inspect,
            Action::Analyze => SemanticTaskType::Analyze,
            Action::Unknown => return Err(Rejection::UnsupportedIntent),
        };
        if !self.shapes.iter().any(|s| s.data().task_type == action) {
            return Err(Rejection::UnsupportedIntent);
        }
        let label = annotation.target.ok_or(Rejection::AmbiguousInput)?;
        let query = target_query(binding, text, label, profile.target.kind)?;
        Ok((
            self.revision(binding, action),
            vec![SemanticField {
                query,
                requirement: SemanticFieldRequirement::Mandatory,
                depends_on: vec![],
            }],
        ))
    }

    fn build_task(
        &self,
        binding: &InterpretationBinding,
        revision: &ContentDigest,
        decisions: &[InterpretationDecision],
    ) -> Result<SemanticTaskIR, CompletenessError> {
        let [decision] = decisions else {
            return Err(CompletenessError::Compilation);
        };
        let Ok(InterpretationValue::Target(target)) = decision.resolution.require_resolved() else {
            return Err(CompletenessError::Compilation);
        };
        self.shapes
            .iter()
            .find(|task| {
                &task.data().target == target
                    && self.revision(binding, task.data().task_type) == *revision
            })
            .cloned()
            .ok_or(CompletenessError::Compilation)
    }

    fn verify_utterance(
        &self,
        binding: &InterpretationBinding,
        text: &str,
        canonical: &str,
    ) -> bool {
        self.authority.confirms(binding, text, canonical)
    }
}

// Keep authentication, lineage, manifest coverage and policy in their
// existing owners. The model and compiler cannot implement these decisions.
impl<H: UtteranceAuthority, P> InterpretationHost for GroundedHost<'_, H, P> {
    fn authenticate(&self, b: &InterpretationBinding) -> Result<(), InterpretationError> {
        self.authority.authenticate(b)
    }
    fn validate_basis(&self, pin: &InterpretationPin, at: UnixTimestamp) -> bool {
        self.authority.validate_basis(pin, at)
    }
    fn validate_fact(
        &self,
        fact: &InterpretationFact,
        at: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        self.authority.validate_fact(fact, at)
    }
    fn validate_projection(&self, data: &InterpretationContextData) -> bool {
        self.authority.validate_projection(data)
    }
    fn validate_query(&self, b: &InterpretationBinding, query: &InterpretationQuery) -> bool {
        self.authority.validate_query(b, query)
    }
}
impl<H: UtteranceAuthority, P> CompletenessHost for GroundedHost<'_, H, P> {
    fn validate_requirements(
        &self,
        b: &InterpretationBinding,
        revision: &ContentDigest,
        fields: &[SemanticField],
    ) -> bool {
        self.authority.validate_requirements(b, revision, fields)
    }
}
impl<H: UtteranceAuthority, P> SemanticReferenceValidator for GroundedHost<'_, H, P> {
    fn validate(
        &self,
        task: &SemanticTaskData,
        reference: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        self.authority.validate(task, reference)
    }
}
impl<H: UtteranceAuthority, P> SemanticProposalHost for GroundedHost<'_, H, P> {
    fn validate_meaning(&self, task: &SemanticTaskIR, basis: &CompletenessResult) -> bool {
        self.authority.validate_meaning(task, basis)
    }
    fn validate_permissions(&self, task: &SemanticTaskIR, basis: &CompletenessResult) -> bool {
        self.authority.validate_permissions(task, basis)
    }
}
