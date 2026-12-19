//! EPIC-05 interaction transitions on the shared session coordinator.
use super::*;

impl<J: SessionRepositoryPort, H: StructuredSessionHost> SessionCoordinator<J, H> {
    pub(super) fn semantic_before_runtime(
        &self,
        cp: &SessionCheckpoint,
    ) -> Result<&dyn SemanticClarificationPort, SessionError> {
        let runtime = self
            .host
            .semantic_runtime()
            .ok_or(SessionError::UnsupportedCapability)?;
        if runtime.before_profile(cp)? != cp.semantic_before_profile {
            return Err(SessionError::StaleRevision);
        }
        Ok(runtime)
    }

    pub(super) fn clarify_prepared_before(
        &self,
        current: &FencedSession,
        command: Option<CommandId>,
    ) -> Result<SessionSnapshot, SessionError> {
        let mut next = current.checkpoint.clone();
        if self.host.now_ms()? >= next.budget.deadline_ms {
            return self.fail_with_command(current, SessionState::Failed, command);
        }
        let runtime = self.semantic_before_runtime(&next)?;
        let result = runtime.evaluate(&next, &[]);
        let now = self.host.now_ms()?;
        if now >= next.budget.deadline_ms || result == Err(SessionError::ExpiredInteraction) {
            return self.fail_with_command(current, SessionState::Failed, command);
        }
        let result = result?;
        if result.is_complete() {
            return Err(SessionError::InvalidInteraction);
        }
        let revision = next.snapshot.revision.next()?;
        self.project_semantic_result(&mut next, result, revision, now)?;
        Ok(self
            .append(current, command, next, vec![])?
            .checkpoint
            .snapshot)
    }

    pub(super) fn start_semantics(
        &self,
        initial: &mut SessionCheckpoint,
        runtime: &dyn SemanticClarificationPort,
    ) -> Result<(), SessionError> {
        let result = runtime.evaluate(initial, &[])?;
        let now = self.host.now_ms()?;
        if now >= initial.budget.deadline_ms {
            return Err(SessionError::LimitExceeded);
        }
        if initial.initial_assessment.is_none() {
            let goal = content_reference("supported-goal", &encoded(initial.goal.intent())?)?;
            let basis = encoded(&result.clarification.binding.host_basis)?;
            initial.initial_assessment = Some(InitialAssessment {
                goal,
                authority: content_reference("semantic-host-basis", &basis)?,
                outcome: if result.is_complete() {
                    "UNKNOWN"
                } else {
                    "UNRESOLVED_INPUT"
                }
                .into(),
            });
        }
        self.project_semantic_result(initial, result, initial.snapshot.revision, now)
    }

    pub(super) fn revalidate_semantic_replies(
        &self,
        cp: &SessionCheckpoint,
    ) -> Result<(), SessionError> {
        if !cp.semantic_replies.is_empty() {
            let runtime = if cp.semantic_before_profile.is_some() {
                self.semantic_before_runtime(cp)?
            } else {
                self.host
                    .semantic_runtime()
                    .ok_or(SessionError::UnsupportedCapability)?
            };
            if !self.evaluate_semantic_history(cp, runtime)?.is_complete() {
                return Err(SessionError::StaleRevision);
            }
        }
        Ok(())
    }

    fn evaluate_semantic_history(
        &self,
        cp: &SessionCheckpoint,
        runtime: &dyn SemanticClarificationPort,
    ) -> Result<crate::completeness::CompletenessResult, SessionError> {
        let mut result = runtime.evaluate(cp, &[])?;
        validate_semantic_scope(&result.clarification.binding, cp.goal.scope())?;
        for (index, reply) in cp.semantic_replies.iter().enumerate() {
            // The question ID commits to the scoped capture and semantic revision.
            if !result.clarification.questions.iter().any(|question| {
                question.id == reply.question.as_str()
                    && question.field == reply.field
                    && question.expected.accepts(&reply.value)
            }) {
                return Err(SessionError::StaleRevision);
            }
            if self.host.now_ms()? >= cp.budget.deadline_ms {
                return Err(SessionError::ExpiredInteraction);
            }
            let replies = &cp.semantic_replies[..=index];
            result = runtime.evaluate(cp, replies)?;
            validate_semantic_scope(&result.clarification.binding, cp.goal.scope())?;
            if !replies_resolved(&result, replies) {
                return Err(SessionError::StaleRevision);
            }
        }
        if self.host.now_ms()? >= cp.budget.deadline_ms {
            return Err(SessionError::ExpiredInteraction);
        }
        Ok(result)
    }

    pub(super) fn recover_semantics(
        &self,
        current: &FencedSession,
        questions: &SemanticQuestionSet,
    ) -> Result<SessionSnapshot, SessionError> {
        let mut next = current.checkpoint.clone();
        let now = self.host.now_ms()?;
        if now >= next.budget.deadline_ms {
            return self.fail(current, SessionState::Failed);
        }
        let runtime = self
            .host
            .semantic_runtime()
            .ok_or(SessionError::UnsupportedCapability)?;
        let result = self.evaluate_semantic_history(&next, runtime);
        let now = self.host.now_ms()?;
        if now >= next.budget.deadline_ms {
            return self.fail(current, SessionState::Failed);
        }
        let result = result?;
        if now < questions.pending.expires_at_ms
            && !result.is_complete()
            && result.clarification == questions.plan
        {
            return Ok(next.snapshot);
        }
        if result
            .clarification
            .binding
            .task
            .as_ref()
            .map(|task| &task.id)
            != questions.plan.binding.task.as_ref().map(|task| &task.id)
        {
            return Err(SessionError::ScopeDenied);
        }
        if !result.is_complete() && next.budget.reserve_retry(now).is_err() {
            return self.fail(current, SessionState::Failed);
        }
        let revision = next.snapshot.revision.next()?;
        self.project_semantic_result(&mut next, result, revision, now)?;
        Ok(self
            .append(current, None, next, vec![])?
            .checkpoint
            .snapshot)
    }

    fn project_semantic_result(
        &self,
        next: &mut SessionCheckpoint,
        result: crate::completeness::CompletenessResult,
        revision: Revision,
        now: u64,
    ) -> Result<(), SessionError> {
        validate_semantic_scope(&result.clarification.binding, next.goal.scope())?;
        if result.is_complete() {
            next.pending = None;
            next.snapshot.pending = None;
            next.snapshot.state = SessionState::Runnable;
            if next
                .goal
                .as_artifact()
                .is_some_and(|goal| !goal.basis().sources.is_empty())
            {
                self.question(next, revision, now)?;
            }
        } else {
            let pending = PendingRef {
                id: PendingId::new(format!(
                    "semantic-{}-{}",
                    next.snapshot.run.as_str(),
                    revision.value()
                ))?,
                issued_revision: revision,
                expires_at_ms: now
                    .checked_add(300_000)
                    .ok_or(SessionError::LimitExceeded)?
                    .min(next.budget.deadline_ms),
            };
            let questions = SemanticQuestionSet {
                pending: pending.clone(),
                plan: result.clarification,
            };
            questions.validate_for(next)?;
            next.snapshot.pending = Some(pending);
            next.pending = Some(PendingInteraction::Semantic(Box::new(questions)));
            next.snapshot.state = SessionState::PendingClarification;
        }
        Ok(())
    }
    pub(super) fn clarify_semantics(
        &self,
        current: &FencedSession,
        at: Mutation,
        questions: &SemanticQuestionSet,
        answer: ClarificationAnswer,
    ) -> Result<SessionSnapshot, SessionError> {
        let cp = &current.checkpoint;
        let runtime = self
            .host
            .semantic_runtime()
            .ok_or(SessionError::UnsupportedCapability)?;
        let reply = questions.reply(answer, cp.goal.scope())?;
        let fresh = self.evaluate_semantic_history(cp, runtime)?;
        if fresh.is_complete() || fresh.clarification != questions.plan {
            return Err(SessionError::StaleRevision);
        }
        let mut next = cp.clone();
        next.semantic_replies.push(reply.clone());
        let result = runtime.evaluate(cp, &next.semantic_replies)?;
        if result
            .clarification
            .binding
            .task
            .as_ref()
            .map(|task| &task.id)
            != questions.plan.binding.task.as_ref().map(|task| &task.id)
        {
            return Err(SessionError::ScopeDenied);
        }
        if !replies_resolved(&result, &next.semantic_replies) {
            return Err(SessionError::InvalidInput);
        }
        let now = self.host.now_ms()?;
        questions
            .pending
            .check(&reply.pending.id, at.expected_revision, now)?;
        self.project_semantic_result(&mut next, result, at.expected_revision.next()?, now)?;
        Ok(self
            .append(current, Some(at.command), next, vec![])?
            .checkpoint
            .snapshot)
    }
}
