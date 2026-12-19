//! Coordinated consent, fenced dispatch reservation and retained transport outcome.
use super::*;

impl<J: SessionRepositoryPort, H: StructuredSessionHost> SessionCoordinator<J, H> {
    pub(super) fn approve_connector_effect(
        &self,
        current: &FencedSession,
        at: Mutation,
        grant: VerifiedConsent,
    ) -> Result<SessionSnapshot, SessionError> {
        let mut next = current.checkpoint.clone();
        let effect = next
            .effect_claim
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let runtime = self
            .host
            .proposal_runtime()
            .ok_or(SessionError::UnsupportedCapability)?;
        let before = load_prepared_before_current(&self.repository, &next, self.host.now_ms()?)?;
        let output = load_session_proposal(&self.repository, &next)?;
        if let Err(error) =
            effect.check_prepared(runtime.prepare_effect(current, &before, &output)?)
        {
            self.fail(current, SessionState::Failed)?;
            return Err(error);
        }
        let live = matches!(
            self.host.live_status(&grant)?,
            ConsentStatus::Granted(current) if current.as_ref() == &grant
        );
        let now = self.host.now_ms()?;
        before_fresh_at(&before, now)?;
        grant.check_approval(&effect.action, at.expected_revision, now, !live)?;
        next.accepted_consent = Some(grant);
        next.pending = None;
        next.snapshot.pending = None;
        next.snapshot.state = SessionState::Runnable;
        Ok(self
            .append(current, Some(at.command), next, vec![])?
            .checkpoint
            .snapshot)
    }

    pub(super) fn continue_connector_effect(
        &self,
        current: FencedSession,
        command: CommandId,
        runtime: &dyn SessionProposalRuntimePort,
    ) -> Result<SessionSnapshot, SessionError> {
        let cp = &current.checkpoint;
        let before = load_prepared_before_current(&self.repository, cp, self.host.now_ms()?)?;
        let output = load_session_proposal(&self.repository, cp)?;
        let prepared = runtime.prepare_effect(&current, &before, &output);
        let now = self.host.now_ms()?;
        before_fresh_at(&before, now)?;
        if self.load(&cp.owner, &cp.snapshot.session)? != current {
            return Err(SessionError::StaleRevision);
        }
        let prepared = prepared?;
        let mut next = cp.clone();
        let Some(effect) = &cp.effect_claim else {
            let effect = SessionEffectClaim::prepare(cp, prepared, now)?;
            let binding = &effect.action;
            next.snapshot.state = SessionState::PendingConsent;
            next.snapshot.pending = Some(PendingRef {
                id: binding.pending.clone(),
                issued_revision: binding.issued_revision,
                expires_at_ms: binding.expires_at_ms,
            });
            next.snapshot.dispatch = Some(binding.dispatch.clone());
            next.pending = Some(PendingInteraction::Consent(Box::new(binding.clone())));
            next.effect_claim = Some(effect);
            return Ok(self
                .append(&current, Some(command), next, vec![])?
                .checkpoint
                .snapshot);
        };
        if let Err(error) = effect.check_prepared(prepared) {
            self.fail(&current, SessionState::Failed)?;
            return Err(error);
        }
        let grant = cp
            .accepted_consent
            .as_ref()
            .ok_or(SessionError::ConsentRequired)?;
        let live = matches!(
            self.host.live_status(grant)?,
            ConsentStatus::Granted(current) if current.as_ref() == grant
        );
        let now = self.host.now_ms()?;
        let before_until = crate::sessions::before_snapshot::before_fresh_until(&before, now)?;
        grant.check_dispatch(&effect.action, cp.snapshot.revision, now, !live)?;
        next.budget.reserve(now, false)?;
        let revision = cp.snapshot.revision.next()?;
        let step = before.binding().capture.step.clone();
        let ledger = next
            .resource_ledger
            .as_mut()
            .ok_or(SessionError::InvalidState)?;
        let reservation = ledger.reserve(
            ResourceReservationBinding {
                owner: cp.owner.clone(),
                scope: cp.goal.scope().clone(),
                session: cp.snapshot.session.clone(),
                run: cp.snapshot.run.clone(),
                revision,
                step,
                dispatch: effect.action.dispatch.clone(),
            },
            effect.resources,
        )?;
        let cost_unit = ledger.limits().cost_unit.clone();
        let lease = 30_000.min(effect.action.expires_at_ms.min(before_until) - now);
        let monotonic_until = std::time::Instant::now()
            .checked_add(std::time::Duration::from_millis(lease))
            .ok_or(SessionError::LimitExceeded)?;
        next.effect_claim
            .as_mut()
            .ok_or(SessionError::InvalidState)?
            .claim_revision = Some(revision);
        next.snapshot.state = SessionState::Dispatching;
        next.snapshot.dispatch_knowledge = DispatchKnowledge::Reserved;
        next.lease_until_ms = Some(now + lease);
        let claimed = self.append(&current, Some(command), next, vec![])?;
        let mut resources = match SessionPhaseResources::mint(
            &reservation,
            SessionResourcePhase::ConnectorEffect,
            cost_unit,
            revision,
            claimed.fence,
            monotonic_until,
        ) {
            Ok(resources) => resources,
            Err(_) => return self.settle_connector_claim(&claimed, None, None),
        };
        resources.restrict(effect.resources.checked_sub(&effect.readback_resources)?)?;
        if let Err(error) = self.revalidate_semantic_replies(&claimed.checkpoint) {
            let report = SessionEffectReport {
                returned: Vec::new(),
                failure: Some((
                    0,
                    crate::connector_proposals::ProposalError::StaleInvocation,
                )),
            };
            self.settle_connector_claim(&claimed, Some(report), None)?;
            return Err(error);
        }
        let batch = match runtime.release_effect(&claimed, &before, &output, &mut resources) {
            Ok(batch) => batch,
            Err(_) => return self.settle_connector_claim(&claimed, None, None),
        };
        let report = match SessionEffectReport::from_batch(&batch, &effect.batch) {
            Ok(report) => report,
            Err(_) => return self.settle_connector_claim(&claimed, None, None),
        };
        if report.acknowledgement().is_none() || effect.readback_resources.is_zero() {
            return self.settle_connector_claim(&claimed, Some(report), None);
        }
        let mut next = claimed.checkpoint.clone();
        let effect = next
            .effect_claim
            .as_mut()
            .ok_or(SessionError::InvalidState)?;
        effect.report = Some(report);
        effect.readback = Some(SessionEffectReadback {
            effect_started_at_ms: now,
            revision: None,
        });
        let acknowledged = self.append(&claimed, None, next, vec![])?;
        self.reconcile_connector_claim(&acknowledged, Some(monotonic_until))
    }

    pub(super) fn reconcile_connector_claim(
        &self,
        acknowledged: &FencedSession,
        original_deadline: Option<std::time::Instant>,
    ) -> Result<SessionSnapshot, SessionError> {
        let cp = &acknowledged.checkpoint;
        let effect = cp.effect_claim.as_ref().ok_or(SessionError::InvalidState)?;
        let readback = effect.readback.as_ref().ok_or(SessionError::InvalidState)?;
        let until = cp.lease_until_ms.ok_or(SessionError::InvalidState)?;
        let clock = std::time::Instant::now();
        let now = self.host.now_ms()?;
        if readback.revision.is_some() {
            if now >= until {
                return self.settle_connector_claim(acknowledged, None, None);
            }
            return Ok(cp.snapshot.clone());
        }
        let limit = if original_deadline.is_some() {
            until
        } else {
            effect.action.expires_at_ms.min(now.saturating_add(30_000))
        };
        let before = match load_prepared_before_current(&self.repository, cp, now) {
            Ok(before) => before,
            Err(SessionError::ExpiredInteraction) => {
                return self.settle_connector_claim(acknowledged, None, None);
            }
            Err(error) => return Err(error),
        };
        let limit = limit.min(crate::sessions::before_snapshot::before_fresh_until(
            &before, now,
        )?);
        if original_deadline
            .is_some_and(|deadline| std::time::Instant::now() >= deadline || now >= limit)
        {
            // The caller's send window ended before the read was claimed.
            // A trusted recovery can revalidate the unused readback later.
            return Ok(cp.snapshot.clone());
        }
        if now >= limit {
            return self.settle_connector_claim(acknowledged, None, None);
        }
        let deadline = clock
            .checked_add(std::time::Duration::from_millis(limit - now))
            .ok_or(SessionError::LimitExceeded)?;
        let deadline = original_deadline.map_or(deadline, |original| deadline.min(original));
        let mut next = cp.clone();
        let read = next
            .effect_claim
            .as_mut()
            .and_then(|effect| effect.readback.as_mut())
            .ok_or(SessionError::InvalidState)?;
        read.revision = Some(cp.snapshot.revision.next()?);
        next.lease_until_ms = Some(limit);
        let claimed = self.append(acknowledged, None, next, vec![])?;
        let verified = (|| {
            let runtime = self
                .host
                .proposal_runtime()
                .ok_or(SessionError::UnsupportedCapability)?;
            let grant = cp
                .accepted_consent
                .as_ref()
                .ok_or(SessionError::ConsentRequired)?;
            let now = self.host.now_ms()?;
            let live = matches!(
                self.host.live_status(grant)?,
                ConsentStatus::Granted(current) if current.as_ref() == grant
            );
            grant.check_dispatch(
                &effect.action,
                effect.action.issued_revision.next()?,
                now,
                !live,
            )?;
            let output = load_session_proposal(&self.repository, cp)?;
            let ledger = cp
                .resource_ledger
                .as_ref()
                .ok_or(SessionError::InvalidState)?;
            let reservation = ledger
                .reservations()
                .last()
                .ok_or(SessionError::InvalidState)?;
            let mut resources = SessionPhaseResources::mint(
                reservation,
                SessionResourcePhase::ConnectorReadback,
                ledger.limits().cost_unit.clone(),
                claimed.checkpoint.snapshot.revision,
                claimed.fence,
                deadline,
            )?;
            resources.restrict(effect.readback_resources)?;
            let (request, after) = runtime
                .capture_effect_after(&claimed, &before, &output, &mut resources)?
                .ok_or(SessionError::UnsupportedCapability)?;
            let started =
                gateway_domain::UnixTimestamp::new((readback.effect_started_at_ms / 1000) as i64);
            self.finish_verified_after(&claimed, &before, after, &request, started, runtime)
        })();
        if let Ok((next, records)) = verified {
            return Ok(self
                .append(&claimed, None, next, records)?
                .checkpoint
                .snapshot);
        }
        self.settle_connector_claim(&claimed, None, None)
    }

    fn finish_verified_after(
        &self,
        current: &FencedSession,
        before: &scoped_snapshots::CompleteScopedSnapshot,
        after: scoped_snapshots::CompleteScopedSnapshot,
        request: &crate::connectors::ConnectorRequest,
        started: gateway_domain::UnixTimestamp,
        runtime: &dyn SessionProposalRuntimePort,
    ) -> Result<(SessionCheckpoint, Vec<RecordWrite>), SessionError> {
        let cp = &current.checkpoint;
        let goal = cp.goal.as_connector().ok_or(SessionError::InvalidState)?;
        let lease_until = cp.lease_until_ms.ok_or(SessionError::InvalidState)?;
        if self.host.now_ms()? >= lease_until {
            return Err(SessionError::ExpiredInteraction);
        }
        let pair = scoped_snapshots::ScopedStepSnapshotPair::validate(
            before.clone(),
            after,
            request,
            started,
        )
        .map_err(|_| SessionError::InvalidInteraction)?;
        let has_next = cp.completed_steps.len() + 1 < goal.steps().len();
        let receipt = if has_next {
            None
        } else {
            let mut pairs = cp
                .completed_steps
                .iter()
                .map(|step| self.reload_step_pair(cp, step))
                .collect::<Result<Vec<_>, _>>()?;
            pairs.push(pair.clone());
            let rules = runtime.effect_goal_rules(cp)?;
            scoped_snapshots::verify_atomic_step_goal(goal, &pairs, self.host.now_ms()?, rules)
                .map_err(|_| SessionError::InvalidInteraction)?
        };
        let after = pair.after();
        if after
            .binding()
            .reservation
            .as_ref()
            .is_none_or(|reservation| reservation.fence != current.fence)
        {
            return Err(SessionError::StaleRevision);
        }
        let bytes = after
            .encode()
            .map_err(|_| SessionError::InvalidInteraction)?;
        let after_record =
            content_reference(&format!("after-{}", after.digest().as_str()), &bytes)?;
        let verified_at_ms = self.host.now_ms()?;
        if verified_at_ms >= lease_until {
            return Err(SessionError::ExpiredInteraction);
        }
        let mut records = vec![RecordWrite {
            reference: after_record.clone(),
            kind: RecordKind::CompleteAfter,
            bytes,
        }];
        let mut next = cp.clone();
        let effect = next
            .effect_claim
            .as_mut()
            .ok_or(SessionError::InvalidState)?;
        effect.after = Some(SessionEffectAfter {
            record: after_record.clone(),
            binding: after.binding().clone(),
            snapshot_digest: after.digest().clone(),
            verified_at_ms,
            effect_started_at_seconds: started.seconds(),
        });
        next.lease_until_ms = None;
        if has_next {
            let previous = CompletedConnectorStep {
                before: next
                    .prepared_before
                    .take()
                    .ok_or(SessionError::InvalidState)?,
                proposal: next
                    .model_proposal
                    .take()
                    .ok_or(SessionError::InvalidState)?,
                effect: next.effect_claim.take().ok_or(SessionError::InvalidState)?,
                consent: next
                    .accepted_consent
                    .take()
                    .ok_or(SessionError::InvalidState)?
                    .record()
                    .clone(),
            };
            next.completed_steps.push(previous);
            next.snapshot.state = SessionState::Runnable;
            next.snapshot.dispatch = None;
            next.snapshot.dispatch_knowledge = DispatchKnowledge::None;
            return Ok((next, records));
        }
        if let Some(receipt) = receipt {
            let mut proof = serde_json::json!({
                "contract": "cg.connector-post-effect-goal-verification",
                "contract_version": "1.0",
                "owner": cp.owner, "scope": cp.goal.scope(), "session": cp.snapshot.session, "run": cp.snapshot.run,
                "before": cp.prepared_before.as_ref().ok_or(SessionError::InvalidState)?.record,
                "after": after_record, "dispatch": effect.action.dispatch,
                "prior_steps": cp.completed_steps.iter().map(|step| serde_json::json!({
                    "before": step.before.record, "after": step.effect.after.as_ref().map(|after| &after.record),
                    "dispatch": step.effect.action.dispatch,
                })).collect::<Vec<_>>(),
                "goal_digest": receipt.goal_digest(), "readset_digest": receipt.readset_digest(),
                "validation": receipt.validation(), "facts": receipt.facts().iter().map(|id|id.as_str()).collect::<Vec<_>>(),
                "evidence": receipt.evidence().iter().map(|id|id.as_str()).collect::<Vec<_>>()
            });
            if let Some(procedure) = &cp.procedure {
                proof["approved_procedure"] = serde_json::to_value(&procedure.version)
                    .map_err(|_| SessionError::InvalidInput)?;
            }
            let bytes = encoded(&proof)?;
            let reference = content_reference(
                &format!("post-goal-{}", receipt.source_digest().as_str()),
                &bytes,
            )?;
            next.snapshot.final_evidence = Some(reference.clone());
            next.snapshot.state = SessionState::Completed;
            next.snapshot.dispatch_knowledge = DispatchKnowledge::Verified;
            records.push(RecordWrite {
                reference,
                kind: RecordKind::Evidence,
                bytes,
            });
        } else {
            next.snapshot.state = SessionState::Failed;
            next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
        }
        Ok((next, records))
    }

    fn reload_step_pair(
        &self,
        checkpoint: &SessionCheckpoint,
        step: &CompletedConnectorStep,
    ) -> Result<scoped_snapshots::ScopedStepSnapshotPair, SessionError> {
        let after = step
            .effect
            .after
            .as_ref()
            .ok_or(SessionError::InvalidState)?;
        let before_bytes = self
            .repository
            .load_artifact(&checkpoint.owner, &step.before.record)?;
        let before =
            decode_before_record(&step.before, &before_bytes, step.before.validated_at_ms)?;
        let after_bytes = self
            .repository
            .load_artifact(&checkpoint.owner, &after.record)?;
        let capture = decode_effect_after(&step.effect, &step.before, &after_bytes)?;
        let request = capture.acquisitions()[0]
            .observation
            .metadata
            .verifies
            .clone()
            .ok_or(SessionError::InvalidInteraction)?;
        scoped_snapshots::ScopedStepSnapshotPair::validate(
            before,
            capture,
            &request,
            gateway_domain::UnixTimestamp::new(after.effect_started_at_seconds),
        )
        .map_err(|_| SessionError::InvalidInteraction)
    }

    pub(super) fn settle_connector_claim(
        &self,
        current: &FencedSession,
        report: Option<SessionEffectReport>,
        command: Option<CommandId>,
    ) -> Result<SessionSnapshot, SessionError> {
        let mut next = current.checkpoint.clone();
        let effect = next
            .effect_claim
            .as_mut()
            .ok_or(SessionError::InvalidState)?;
        if report.is_some() {
            effect.report = report;
        }
        let stopped = effect
            .report
            .as_ref()
            .is_some_and(SessionEffectReport::no_effect);
        next.snapshot.state = if stopped {
            SessionState::Failed
        } else {
            SessionState::OutcomeUnknown
        };
        next.snapshot.dispatch_knowledge = if stopped {
            DispatchKnowledge::Stopped
        } else {
            DispatchKnowledge::Unknown
        };
        next.lease_until_ms = None;
        Ok(self
            .append(current, command, next, vec![])?
            .checkpoint
            .snapshot)
    }
}
