//! Operator-admitted EPIC-05 capture for a registered session goal.
use super::{LocalSessionHost, SessionCheckpoint, SessionError};
use crate::local_sessions::invalid_input;
use gateway_application::{
    completeness::{CompletenessHost, CompletenessResult, CompletenessValidator, SemanticField},
    interpretation::{
        CapturedInterpretationLookup, DeterministicInterpretationResolver, ExpectedMeaning,
        InterpretationContext, InterpretationError, InterpretationHost, InterpretationQuery,
        ReferenceExpression,
    },
    sessions::{
        SemanticClarificationPort, SemanticReply, StructuredSessionHost, content_reference,
    },
};
use gateway_domain::{
    ContentDigest, OriginalInput, Provenance, ProvenanceId, ReferenceId, SemanticFieldRequirement,
    SemanticGapReason, SemanticTarget, SourceId, SourceKind, SubjectPath, UnixTimestamp,
    interpretation::{
        InterpretationBinding, InterpretationContextData, InterpretationFact, InterpretationPin,
        InterpretationTier, InterpretationValue,
    },
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SemanticAdmission {
    capture: InterpretationContextData,
    field: SubjectPath,
    pub(super) target: SemanticTarget,
}

impl SemanticClarificationPort for LocalSessionHost {
    fn evaluate(
        &self,
        checkpoint: &SessionCheckpoint,
        replies: &[SemanticReply],
    ) -> Result<CompletenessResult, SessionError> {
        let current = self.current()?;
        if self.owner()? != checkpoint.owner {
            return Err(SessionError::ScopeDenied);
        }
        let session = current
            .sessions
            .as_ref()
            .ok_or(SessionError::StaleRevision)?;
        if !session.enabled || &session.intent != checkpoint.goal.intent() {
            return Err(SessionError::StaleRevision);
        }
        let admission = session
            .semantic_clarification
            .as_ref()
            .ok_or(SessionError::StaleRevision)?;
        if let Some(goal) = checkpoint.goal.as_connector() {
            let target = session.connector_runtime(checkpoint)?.semantic_target(
                &current,
                goal,
                checkpoint.execution,
            )?;
            if target != admission.target {
                return Err(SessionError::StaleRevision);
            }
        } else if super::SemanticArtifactV1::recognizes(&session.intent) {
            let Some(OriginalInput::Inline(text)) = session.intent.original_input() else {
                return Err(SessionError::InvalidInput);
            };
            current.current_artifact_intent(text.as_str(), None)?;
        }
        let at = i64::try_from(self.now_ms()? / 1000).map_err(invalid_input)?;
        admission.evaluate(checkpoint, replies, UnixTimestamp::new(at))
    }
}

impl SemanticAdmission {
    fn evaluate(
        &self,
        checkpoint: &SessionCheckpoint,
        replies: &[SemanticReply],
        at: UnixTimestamp,
    ) -> Result<CompletenessResult, SessionError> {
        let intent = checkpoint.goal.intent();
        let Some(OriginalInput::Inline(input)) = intent.original_input() else {
            return Err(SessionError::InvalidInput);
        };
        let binding = &self.capture.binding;
        if &binding.scope != checkpoint.goal.scope()
            || self.target.reference.scope != binding.scope
            || binding
                .task
                .as_ref()
                .is_none_or(|task| task.id.as_str() != intent.id().as_str())
        {
            return Err(SessionError::ScopeDenied);
        }
        let expected_input = content_reference("semantic-input", input.as_str().as_bytes())?;
        if expected_input.digest().strip_prefix("sha256:") != Some(binding.input.digest.as_str()) {
            return Err(SessionError::StaleRevision);
        }
        let plan = checkpoint.goal.as_connector().map_or_else(
            || checkpoint.goal.artifact_basis().map(|basis| &basis.plan),
            |goal| Ok(goal.plan()),
        )?;
        if plan.digest().strip_prefix("sha256:") != Some(binding.host_basis.digest.as_str()) {
            return Err(SessionError::StaleRevision);
        }
        let target = InterpretationValue::Target(self.target.clone());
        let exemplar = self
            .capture
            .relevant_facts
            .iter()
            .find(|fact| fact.field == self.field && fact.value == target)
            .ok_or(SessionError::InvalidInput)?;
        let mut capture = self.capture.clone();
        let span = (0, input.as_str().len());
        if let [reply] = replies {
            if reply.field != self.field || *reply.value != target || at >= exemplar.valid_until {
                return Err(SessionError::InvalidInput);
            }
            let mut answer = exemplar.clone();
            answer.id = ReferenceId::new(reply.question.as_str()).map_err(invalid_input)?;
            answer.tier = InterpretationTier::CurrentInput;
            answer.source = binding.input.clone();
            answer.span = Some(span);
            answer.required_pin = true;
            answer.supersedes = None;
            answer.provenance = Provenance::new(
                ProvenanceId::new(reply.question.as_str()).map_err(invalid_input)?,
                SourceKind::Caller,
                SourceId::new(checkpoint.owner.principal.as_str()).map_err(invalid_input)?,
                reply.pending.id.as_str(),
            )
            .map_err(invalid_input)?;
            capture.relevant_facts.push(answer);
        } else if !replies.is_empty() {
            return Err(SessionError::InvalidInput);
        }
        let field = SemanticField {
            query: InterpretationQuery {
                field: self.field.clone(),
                expected: ExpectedMeaning::Target(self.target.kind),
                expression: ReferenceExpression::Focus,
                provenance: exemplar.provenance.clone(),
                span,
                subject: exemplar.subject.clone(),
            },
            requirement: SemanticFieldRequirement::Mandatory,
            depends_on: vec![],
        };
        let host = AdmittedCapture { capture, field };
        let lookup = CapturedInterpretationLookup::default();
        let context = InterpretationContext::admit(host.capture.clone(), &host, at)
            .map_err(admission_error)?;
        let result = CompletenessValidator {
            resolver: DeterministicInterpretationResolver {
                host: &host,
                registry: &lookup,
                project: &lookup,
            },
        }
        .validate(
            &context,
            &binding.host_basis.digest,
            std::slice::from_ref(&host.field),
            at,
        )
        .map_err(invalid_input)?;
        if result.is_complete() && replies.is_empty() {
            return Err(SessionError::InvalidInput);
        }
        Ok(result)
    }
}

struct AdmittedCapture {
    capture: InterpretationContextData,
    field: SemanticField,
}

impl InterpretationHost for AdmittedCapture {
    fn authenticate(&self, binding: &InterpretationBinding) -> Result<(), InterpretationError> {
        if binding != &self.capture.binding {
            return Err(InterpretationError::Admission);
        }
        Ok(())
    }

    fn validate_basis(&self, pin: &InterpretationPin, _: UnixTimestamp) -> bool {
        self.capture.basis_refs.contains(pin)
    }

    fn validate_fact(
        &self,
        fact: &InterpretationFact,
        _: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        self.capture
            .relevant_facts
            .contains(fact)
            .then_some(())
            .ok_or(SemanticGapReason::InvalidReference)
    }

    fn validate_projection(&self, capture: &InterpretationContextData) -> bool {
        capture.binding == self.capture.binding
            && capture.id == self.capture.id
            && capture.revision == self.capture.revision
            && capture.aliases.is_empty()
            && capture.temporal_anchors.is_empty()
    }

    fn validate_query(&self, binding: &InterpretationBinding, query: &InterpretationQuery) -> bool {
        self.authenticate(binding).is_ok() && query == &self.field.query
    }
}

impl CompletenessHost for AdmittedCapture {
    fn validate_requirements(
        &self,
        binding: &InterpretationBinding,
        revision: &ContentDigest,
        fields: &[SemanticField],
    ) -> bool {
        self.authenticate(binding).is_ok()
            && revision == &binding.host_basis.digest
            && fields == std::slice::from_ref(&self.field)
    }
}

fn admission_error(error: InterpretationError) -> SessionError {
    match error {
        InterpretationError::Scope => SessionError::ScopeDenied,
        InterpretationError::Expired | InterpretationError::ChangedBasis => {
            SessionError::StaleRevision
        }
        _ => SessionError::InvalidInput,
    }
}

#[test]
fn admission_errors_keep_scope_and_stale_basis_distinct_from_malformed_input() {
    use InterpretationError::*;
    assert_eq!(admission_error(Scope), SessionError::ScopeDenied);
    for error in [Expired, ChangedBasis] {
        assert_eq!(admission_error(error), SessionError::StaleRevision);
    }
    for error in [Admission, InvalidCapture, InvalidQuery] {
        assert_eq!(admission_error(error), SessionError::InvalidInput);
    }
}
