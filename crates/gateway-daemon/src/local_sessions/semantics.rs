//! Operator-admitted EPIC-05 capture for a registered session goal.
use super::{LocalSessionHost, SessionAdmission, SessionCheckpoint, SessionError};
use gateway_application::{
    completeness::{CompletenessHost, CompletenessResult, CompletenessValidator, SemanticField},
    connectors::{
        ConnectorEffect, ConnectorObservation, ConnectorObservationBasis, ConnectorOperationClass,
        ConnectorRequest,
    },
    interpretation::{
        CapturedInterpretationLookup, DeterministicInterpretationResolver, ExpectedMeaning,
        InterpretationContext, InterpretationError, InterpretationHost, InterpretationQuery,
        ReferenceExpression,
    },
    sessions::{
        RecordRef, SemanticClarificationPort, SemanticReply, StructuredSessionHost,
        content_reference, load_prepared_before_current, scoped_snapshots::CompleteScopedSnapshot,
    },
};
use gateway_domain::{
    ContentDigest, NonEmptyText, OriginalInput, Provenance, ProvenanceId, ReferenceId,
    SchemaVersion, SemanticFieldRequirement, SemanticGapReason, SemanticTarget, SourceId,
    SourceKind, SubjectPath, TypedValue, UnixTimestamp,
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
    target: SemanticTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    issue_before: Option<IssueBeforeAdmission>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct IssueBeforeAdmission {
    source: SourceId,
    number: i64,
    object: NonEmptyText,
}

struct IssueProjection {
    source: InterpretationPin,
    captured_at: UnixTimestamp,
    expires_at: UnixTimestamp,
}

impl SemanticClarificationPort for LocalSessionHost {
    fn before_profile(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<Option<RecordRef>, SessionError> {
        let current = self.current()?;
        if self.owner()? != checkpoint.owner {
            return Err(SessionError::ScopeDenied);
        }
        let session = current
            .sessions
            .as_ref()
            .ok_or(SessionError::StaleRevision)?;
        session.semantic_before_profile(checkpoint)
    }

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
        }
        if admission.before_profile(session, checkpoint)? != checkpoint.semantic_before_profile {
            return Err(SessionError::StaleRevision);
        }
        let now = self.now_ms()?;
        let at = i64::try_from(now / 1000).map_err(|_| SessionError::InvalidInput)?;
        let issue_source = if let Some(issue) = &admission.issue_before {
            let repository = self.access.selected_repository(&current)?;
            let snapshot = load_prepared_before_current(&repository, checkpoint, now)?;
            Some(issue.project(&snapshot, checkpoint.budget.deadline_ms)?)
        } else {
            None
        };
        admission.evaluate(checkpoint, replies, UnixTimestamp::new(at), issue_source)
    }
}

impl SemanticAdmission {
    pub(super) fn uses_issue_before(&self) -> bool {
        self.issue_before.is_some()
    }

    pub(super) fn before_profile(
        &self,
        session: &SessionAdmission,
        checkpoint: &SessionCheckpoint,
    ) -> Result<Option<RecordRef>, SessionError> {
        let Some(issue) = &self.issue_before else {
            return Ok(None);
        };
        let goal = checkpoint
            .goal
            .as_connector()
            .ok_or(SessionError::UnsupportedCapability)?;
        let runtime = session.connector_runtime(checkpoint)?;
        let before = runtime
            .complete_before
            .as_ref()
            .ok_or(SessionError::UnsupportedCapability)?;
        if goal.steps().len() != 1
            || !runtime.effect_after
            || runtime.effect_inventory.is_empty()
            || before.read.capability.as_str() != "github.issue.read"
            || before.read.source != issue.source
            || !issue.matches(&before.read.arguments)
        {
            return Err(SessionError::UnsupportedCapability);
        }
        let bytes = serde_json::to_vec(&(self, runtime.reference()?))
            .map_err(|_| SessionError::InvalidInput)?;
        content_reference("semantic-issue-before", &bytes).map(Some)
    }

    fn evaluate(
        &self,
        checkpoint: &SessionCheckpoint,
        replies: &[SemanticReply],
        at: UnixTimestamp,
        issue_source: Option<IssueProjection>,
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
        let mut provenance = exemplar.provenance.clone();
        let valid_until = if let Some(issue) = issue_source {
            let source = issue.source;
            capture.revision = source.revision.clone();
            capture.captured_at = issue.captured_at;
            capture.expires_at = issue.expires_at;
            provenance = Provenance::new(
                ProvenanceId::new(source.id.as_str()).map_err(|_| SessionError::InvalidInput)?,
                SourceKind::Tool,
                self.issue_before
                    .as_ref()
                    .ok_or(SessionError::InvalidInput)?
                    .source
                    .clone(),
                source.revision.as_str(),
            )
            .map_err(|_| SessionError::InvalidInput)?;
            capture.basis_refs.push(source);
            // A provider Issue proves the source identity and revision. The
            // admitted target remains a candidate for the operator to confirm.
            capture.relevant_facts.clear();
            issue.expires_at
        } else {
            exemplar.valid_until
        };
        let span = (0, input.as_str().len());
        if let [reply] = replies {
            if reply.field != self.field || *reply.value != target || at >= valid_until {
                return Err(SessionError::InvalidInput);
            }
            let mut answer = exemplar.clone();
            answer.valid_until = valid_until;
            answer.id = ReferenceId::new(reply.question.as_str())
                .map_err(|_| SessionError::InvalidInput)?;
            answer.tier = InterpretationTier::CurrentInput;
            answer.source = binding.input.clone();
            answer.span = Some(span);
            answer.required_pin = true;
            answer.supersedes = None;
            answer.provenance = Provenance::new(
                ProvenanceId::new(reply.question.as_str())
                    .map_err(|_| SessionError::InvalidInput)?,
                SourceKind::Caller,
                SourceId::new(checkpoint.owner.principal.as_str())
                    .map_err(|_| SessionError::InvalidInput)?,
                reply.pending.id.as_str(),
            )
            .map_err(|_| SessionError::InvalidInput)?;
            capture.relevant_facts.push(answer);
        } else if !replies.is_empty() {
            return Err(SessionError::InvalidInput);
        }
        let field = SemanticField {
            query: InterpretationQuery {
                field: self.field.clone(),
                expected: ExpectedMeaning::Target(self.target.kind),
                expression: ReferenceExpression::Focus,
                provenance,
                span,
                subject: exemplar.subject.clone(),
            },
            requirement: SemanticFieldRequirement::Mandatory,
            depends_on: vec![],
        };
        let host = AdmittedCapture { capture, field };
        let lookup = CapturedInterpretationLookup::default();
        let context =
            InterpretationContext::admit(host.capture.clone(), &host, at).map_err(|error| {
                match error {
                    InterpretationError::Scope => SessionError::ScopeDenied,
                    InterpretationError::Expired | InterpretationError::ChangedBasis => {
                        SessionError::StaleRevision
                    }
                    _ => SessionError::InvalidInput,
                }
            })?;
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
        .map_err(|_| SessionError::InvalidInput)?;
        if result.is_complete() && replies.is_empty() {
            return Err(SessionError::InvalidInput);
        }
        Ok(result)
    }
}

impl IssueBeforeAdmission {
    fn matches(&self, arguments: &std::collections::BTreeMap<NonEmptyText, TypedValue>) -> bool {
        self.number > 0
            && arguments.len() == 1
            && arguments.iter().any(|(key, value)| {
                key.as_str() == "number" && *value == TypedValue::Integer(self.number)
            })
    }

    fn project(
        &self,
        snapshot: &CompleteScopedSnapshot,
        deadline_ms: u64,
    ) -> Result<IssueProjection, SessionError> {
        let [acquisition] = snapshot.acquisitions() else {
            return Err(SessionError::InvalidInteraction);
        };
        self.authenticate_read(&acquisition.request, &acquisition.observation)?;
        let id = |value| ReferenceId::new(value).map_err(|_| SessionError::InvalidInput);
        let max_age = i64::try_from(snapshot.profile().max_age_seconds)
            .map_err(|_| SessionError::LimitExceeded)?;
        let expires_at = acquisition
            .observation
            .metadata
            .observed_at
            .ok_or(SessionError::InvalidInteraction)?
            .seconds()
            .checked_add(max_age)
            .ok_or(SessionError::LimitExceeded)?;
        let deadline =
            i64::try_from(deadline_ms / 1_000).map_err(|_| SessionError::LimitExceeded)?;
        Ok(IssueProjection {
            source: InterpretationPin {
                id: id("semantic-issue-before")?,
                scope: snapshot.binding().capture.scope.clone(),
                contract: id("cg.connector-issue-observation")?,
                contract_version: SchemaVersion::V1,
                revision: id(snapshot.digest().as_str())?,
                digest: snapshot.digest().clone(),
            },
            captured_at: acquisition.observation.acquired_at,
            expires_at: UnixTimestamp::new(expires_at.min(deadline)),
        })
    }

    fn authenticate_read(
        &self,
        request: &ConnectorRequest,
        observation: &ConnectorObservation,
    ) -> Result<(), SessionError> {
        if request.capability.as_str() != "github.issue.read"
            || request.class != ConnectorOperationClass::Read
            || !self.matches(&request.arguments)
            || observation.source != self.source
            || observation.metadata.object_reference != self.object
            || observation.metadata.source_kind != SourceKind::Tool
            || observation.basis != ConnectorObservationBasis::SourceRead
            || observation.metadata.effect != ConnectorEffect::NoMutation
            || observation.metadata.partial
            || observation.source_revision.is_none()
        {
            return Err(SessionError::ScopeDenied);
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_domain::{CapabilityId, SourceTimestamp};

    #[test]
    fn issue_intake_requires_the_exact_versioned_authenticated_read() {
        let mut fixture = crate::complete_snapshot_fixture::Fixture::atomic();
        let acquisition = fixture.acquisitions.remove(0);
        let mut request = acquisition.request;
        let mut observation = acquisition.observation;
        let issue = IssueBeforeAdmission {
            source: SourceId::new("github-test").unwrap(),
            number: 271,
            object: NonEmptyText::new("example/repo/issues/271").unwrap(),
        };
        let number = NonEmptyText::new("number").unwrap();
        request.capability = CapabilityId::new("github.issue.read").unwrap();
        request.arguments = [(number.clone(), TypedValue::Integer(271))].into();
        observation.source = issue.source.clone();
        observation.source_revision = Some(SourceTimestamp::new("issue-revision-1").unwrap());
        observation.metadata.object_reference = issue.object.clone();
        observation.metadata.source_kind = SourceKind::Tool;
        assert_eq!(issue.authenticate_read(&request, &observation), Ok(()));

        let mut foreign = request.clone();
        foreign.arguments.insert(number, TypedValue::Integer(272));
        assert_eq!(
            issue.authenticate_read(&foreign, &observation),
            Err(SessionError::ScopeDenied)
        );
        let mut other = observation.clone();
        other.metadata.object_reference = NonEmptyText::new("foreign/repo/issues/271").unwrap();
        assert_eq!(
            issue.authenticate_read(&request, &other),
            Err(SessionError::ScopeDenied)
        );
        observation.source_revision = None;
        assert_eq!(
            issue.authenticate_read(&request, &observation),
            Err(SessionError::ScopeDenied)
        );
    }
}
