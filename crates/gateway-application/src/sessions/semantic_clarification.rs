//! Durable EPIC-05 interaction data and trusted validation boundary.
use super::*;
use crate::completeness::{ClarificationPlan, CompletenessResult};
use crate::interpretation::{InterpretationError, value_valid};
use gateway_domain::{
    ContentDigest, ContextScopeId, SchemaVersion, SubjectPath, TypedValue,
    interpretation::{InterpretationBinding, InterpretationValue},
};
use serde::{Deserialize, Serialize};

/// Rebuild the authenticated EPIC-05 capture and mandatory field manifest from
/// the registered input and ordered replies. Use the normal completeness and
/// semantic compilation entrypoint for both initial and clarified requests.
/// Replies are fresh current-input facts with the authenticated owner and
/// question as provenance. Only disclosure-admitted questions may be returned.
pub trait SemanticClarificationPort {
    /// Opt in to clarification from the coordinator's durable Before read.
    /// The reference identifies the current trusted projection configuration.
    fn before_profile(&self, _: &SessionCheckpoint) -> Result<Option<RecordRef>, SessionError> {
        Ok(None)
    }

    fn evaluate(
        &self,
        checkpoint: &SessionCheckpoint,
        replies: &[SemanticReply],
    ) -> Result<CompletenessResult, SessionError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticQuestionSet {
    pub pending: PendingRef,
    pub plan: ClarificationPlan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticReply {
    pub pending: PendingRef,
    pub question: RecordId,
    pub field: SubjectPath,
    pub value: Box<InterpretationValue>,
}

impl SemanticQuestionSet {
    pub(crate) fn validate_for(&self, checkpoint: &SessionCheckpoint) -> Result<(), SessionError> {
        validate_semantic_scope(&self.plan.binding, checkpoint.goal.scope())?;
        if self.plan.version != SchemaVersion::V1
            || ContentDigest::new(&self.plan.capture_digest).is_err()
            || self.plan.questions.is_empty()
            || self.plan.questions.len() > 128
            || self.pending.expires_at_ms > checkpoint.budget.deadline_ms
            || self.plan.questions.iter().enumerate().any(|(i, q)| {
                q.id.strip_prefix("q-")
                    .is_none_or(|digest| ContentDigest::new(digest).is_err())
                    || q.diagnostic != q.reason.diagnostic_code()
                    || self.plan.questions[..i]
                        .iter()
                        .any(|prior| prior.id == q.id || prior.field == q.field)
            })
        {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(())
    }

    pub(crate) fn reply(
        &self,
        answer: ClarificationAnswer,
        scope: &ContextScopeId,
    ) -> Result<SemanticReply, SessionError> {
        let ClarificationAnswer::Semantic {
            question,
            mut value,
        } = answer
        else {
            return Err(SessionError::InvalidInteraction);
        };
        let expected = self
            .plan
            .questions
            .iter()
            .find(|q| q.id == question.as_str())
            .ok_or(SessionError::InvalidInteraction)?;
        if !expected.expected.accepts(&value) {
            return Err(SessionError::InvalidInput);
        }
        if let InterpretationValue::Literal(TypedValue::Set(items)) = value.as_mut() {
            items.sort();
        }
        let reply = SemanticReply {
            pending: self.pending.clone(),
            question,
            field: expected.field.clone(),
            value,
        };
        reply.validate_value(scope)?;
        Ok(reply)
    }
}

pub(crate) fn validate_semantic_scope(
    binding: &InterpretationBinding,
    scope: &ContextScopeId,
) -> Result<(), SessionError> {
    if &binding.scope != scope
        || &binding.input.scope != scope
        || &binding.host_basis.scope != scope
        || binding
            .task
            .as_ref()
            .is_none_or(|task| &task.scope != scope)
        || binding
            .conversation
            .as_ref()
            .is_some_and(|pin| &pin.scope != scope)
    {
        return Err(SessionError::ScopeDenied);
    }
    Ok(())
}

pub(crate) fn replies_resolved(result: &CompletenessResult, replies: &[SemanticReply]) -> bool {
    replies.iter().all(|reply| {
        result.decisions.iter().any(|decision| {
            decision.field == reply.field
                && decision.resolution.require_resolved() == Ok(reply.value.as_ref())
        })
    })
}

impl SemanticReply {
    pub(crate) fn validate_value(&self, scope: &ContextScopeId) -> Result<(), SessionError> {
        value_valid(&self.value, scope).map_err(|error| match error {
            InterpretationError::Scope => SessionError::ScopeDenied,
            _ => SessionError::InvalidInput,
        })?;
        let value = serde_json::to_value(&self.value).map_err(|_| SessionError::InvalidInput)?;
        if value.to_string().len() > 4096 {
            return Err(SessionError::LimitExceeded);
        }
        if !crate::codex::security::credential_free(&value)
            || !crate::codex::security::inline_allowed(&value)
        {
            return Err(SessionError::AuthorityDenied);
        }
        Ok(())
    }
}
