//! Shared pre-session interpretation. Nothing here registers or executes a goal.
use crate::{completeness::*, interpretation::*, interpretation_adapters::*};
use gateway_domain::{interpretation::*, *};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub version: SchemaVersion,
    pub command_id: ReferenceId,
    pub correlation_id: ReferenceId,
    pub scope: ContextScopeId,
    /// Exact host capture, including all scoped source pins.
    pub capture_digest: ContentDigest,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct InterpretationResponse {
    pub version: SchemaVersion,
    pub command_id: ReferenceId,
    pub correlation_id: ReferenceId,
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Validated {
        task: Box<SemanticTaskIR>,
        revision: ContentDigest,
        capture_digest: ContentDigest,
        input: InterpretationPin,
    },
    Clarification {
        questions: Vec<ClarificationQuestion>,
        attempts: Vec<(SignalSource, AttemptStatus)>,
    },
    Rejected {
        reason: Rejection,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rejection {
    UnsupportedVersion,
    InvalidText,
    ResourceLimit,
    BindingMismatch,
    InvalidContext,
    UnsupportedIntent,
    Unavailable,
    AmbiguousInput,
    InvalidMeaning,
    Conflict,
}

/// Trusted, principal-bound semantic profile. Derive requirements for the
/// entire utterance or return a typed rejection. Never accept a client-supplied manifest.
/// Build only from grounded decisions and authenticated task definitions
/// (e.g. a CGSL task shape). validate_meaning independently checks fidelity.
pub trait NaturalLanguageHost: SemanticProposalHost {
    fn requirements(
        &self,
        binding: &InterpretationBinding,
        text: &str,
    ) -> Result<(ContentDigest, Vec<SemanticField>), Rejection>;

    /// Require independent evidence for the entire original utterance,
    /// including negation, qualifiers and any additional instructions.
    fn verify_utterance(
        &self,
        binding: &InterpretationBinding,
        text: &str,
        canonical_task: &str,
    ) -> bool;
    fn build_task(
        &self,
        binding: &InterpretationBinding,
        revision: &ContentDigest,
        decisions: &[InterpretationDecision],
    ) -> Result<SemanticTaskIR, CompletenessError>;
}

impl From<CompletenessError> for Rejection {
    fn from(error: CompletenessError) -> Self {
        match error {
            CompletenessError::Interpretation(_) => Self::InvalidContext,
            CompletenessError::ResourceLimit => Self::ResourceLimit,
            _ => Self::InvalidMeaning,
        }
    }
}

/// Final checks shared by exact and dynamic interpretation after compilation
/// and independent whole-utterance verification. No execution decision is made.
pub fn validate_interpretation(
    host: &impl SemanticProposalHost,
    context: &InterpretationContext,
    at: UnixTimestamp,
    revision: &ContentDigest,
    basis: &CompletenessResult,
    task: &SemanticTaskIR,
) -> Result<(), Rejection> {
    let plan = &basis.clarification;
    if &plan.binding != context.binding()
        || plan.capture_digest != context.digest()
        || &plan.semantic_revision != revision
    {
        return Err(Rejection::BindingMismatch);
    }
    let target = basis
        .decisions
        .iter()
        .find(|d| d.field.to_string() == "target")
        .and_then(|d| d.resolution.require_resolved().ok());
    if !basis.is_complete()
        || !matches!(target, Some(InterpretationValue::Target(t)) if t == &task.data().target)
        || !host.validate_meaning(task, basis)
        || !host.validate_permissions(task, basis)
    {
        return Err(Rejection::InvalidMeaning);
    }
    context
        .revalidate(host, at)
        .map_err(|_| Rejection::InvalidContext)
}

type Assistance<'a> = (&'a InterpretationPolicy, &'a InterpretationAdapters<'a>);

impl<H: NaturalLanguageHost, R: InterpretationLookup, P: InterpretationLookup>
    CompletenessValidator<'_, H, R, P>
{
    pub fn submit_text(
        &self,
        context: &InterpretationContext,
        request: Submission,
        at: UnixTimestamp,
        assistance: Option<Assistance<'_>>,
    ) -> InterpretationResponse {
        let outcome = self
            .interpret_text(context, &request, at, assistance)
            .unwrap_or_else(|reason| Outcome::Rejected { reason });
        InterpretationResponse {
            version: SchemaVersion::V1,
            command_id: request.command_id,
            correlation_id: request.correlation_id,
            outcome,
        }
    }

    fn interpret_text(
        &self,
        context: &InterpretationContext,
        request: &Submission,
        at: UnixTimestamp,
        assistance: Option<Assistance<'_>>,
    ) -> Result<Outcome, Rejection> {
        if request.version != SchemaVersion::V1 {
            return Err(Rejection::UnsupportedVersion);
        }
        let text = &request.text;
        if text.len() > 4096 {
            return Err(Rejection::ResourceLimit);
        }
        if text.trim().is_empty() || text.contains('\0') {
            return Err(Rejection::InvalidText);
        }
        let host = self.resolver.host;
        context
            .revalidate(host, at)
            .map_err(|_| Rejection::InvalidContext)?;
        let binding = context.binding();
        if request.command_id != binding.request
            || request.scope != binding.scope
            || request.capture_digest.as_str() != context.digest()
            || format!("{:x}", Sha256::digest(text.as_bytes())) != binding.input.digest.as_str()
        {
            return Err(Rejection::BindingMismatch);
        }
        let manifest = host.requirements(binding, text);
        context
            .revalidate(host, at)
            .map_err(|_| Rejection::InvalidContext)?;
        let (revision, fields) = manifest?;
        if fields.iter().any(|f| {
            let (start, end) = f.query.span;
            text.get(start..end).is_none_or(str::is_empty)
        }) || !fields.iter().any(|f| {
            f.query.field.to_string() == "target"
                && f.requirement == SemanticFieldRequirement::Mandatory
        }) {
            return Err(Rejection::InvalidMeaning);
        }
        let (basis, task) = self.compile(context, &revision, &fields, at, |decisions| {
            host.build_task(binding, &revision, decisions)
        })?;
        if let Some(task) = task {
            let canonical = task
                .to_canonical_json()
                .map_err(|_| Rejection::InvalidMeaning)?;
            if !host.verify_utterance(binding, text, &canonical) {
                return Err(Rejection::InvalidMeaning);
            }
            validate_interpretation(host, context, at, &revision, &basis, &task)?;
            return Ok(Outcome::Validated {
                task: Box::new(task),
                revision,
                capture_digest: request.capture_digest.clone(),
                input: binding.input.clone(),
            });
        }
        for gap in basis.gaps.iter().filter(|g| g.blocks_compilation()) {
            match gap.reason() {
                SemanticGapReason::ConflictingContext => return Err(Rejection::Conflict),
                SemanticGapReason::InvalidReference | SemanticGapReason::StaleReference => {
                    return Err(Rejection::InvalidContext);
                }
                SemanticGapReason::UnsupportedIntent => return Err(Rejection::UnsupportedIntent),
                _ => {}
            }
        }
        let (basis, attempts) = if let Some((policy, adapters)) = assistance {
            let assisted = self.assist_validated(context, basis, at, policy, adapters)?;
            // Even a validated suggestion cannot replace missing evidence.
            (assisted.deterministic, assisted.attempts)
        } else {
            (basis, vec![])
        };
        Ok(Outcome::Clarification {
            questions: basis.clarification.questions,
            attempts,
        })
    }
}
