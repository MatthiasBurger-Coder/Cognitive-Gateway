//! Durable, single-owner attempt reservations. No raw model input or output.
use super::*;
use crate::cognitive_store::verified_payload;
use gateway_domain::{ContentDigest, context_content_digest};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub attempts: u8,
    pub cost: u64,
    pub unit: String,
    pub latency_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Reserved,
    RejectedBeforeEffect,
    OutOfMemoryBeforeEffect,
    Proposal,
    Stopped,
    Unknown,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
    pub candidate: ContentDigest,
    pub ordinal: u8,
    pub cost: u64,
    pub latency_ms: u64,
    pub reserved_at_ms: u64,
    pub outcome: Outcome,
    pub observation: Option<ContentDigest>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub client: gateway_application::observation::Client,
    pub worktree: ContentDigest,
    pub profile: ContentDigest,
    pub decision: ContentDigest,
    pub qualification: Option<ContentDigest>,
    pub expires_ms: u64,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    pub request: ContentDigest,
    pub budget: Budget,
    pub deadline_ms: u64,
    pub attempts: Vec<Attempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
}
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Effect {
    Writing(ContentDigest),
    Reading(ContentDigest),
    ReadBack(ContentDigest, ContentDigest),
}
pub struct Work<'a> {
    pub session: &'a FencedSession,
    pub step: &'a PlanStepId,
    pub base: &'a ContentDigest,
}
pub struct Reservation<'a> {
    pub trace: Option<Trace>,
    pub request: ContentDigest,
    pub budget: Budget,
    pub candidate: &'a str,
    pub cost: u64,
    pub latency_ms: u64,
}
/// Kept by the session owner, never serialized into a proposal.
#[derive(Debug)]
pub struct Ticket {
    key: String,
    ordinal: u8,
    request: ContentDigest,
    pub deadline_ms: u64,
}
impl Ticket {
    pub fn ordinal(&self) -> u8 {
        self.ordinal
    }
    pub fn request(&self) -> &ContentDigest {
        &self.request
    }
}

fn key(work: &Work<'_>) -> Result<String, SessionError> {
    let cp = &work.session.checkpoint;
    let bytes = serde_json::to_vec(&(
        &cp.owner,
        &cp.snapshot.session,
        work.step.as_str(),
        work.base,
    ))
    .map_err(|_| SessionError::InvalidInput)?;
    Ok(format!(
        "solver-v1-{}",
        context_content_digest(&bytes).as_str()
    ))
}
fn database_time_ms(tx: &mut postgres::Transaction<'_>) -> Result<u64, SessionError> {
    let now: i64 = tx
        .query_one(
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            &[],
        )
        .map_err(|_| SessionError::StorageUnavailable)?
        .get(0);
    u64::try_from(now).map_err(|_| SessionError::InvalidState)
}

impl PostgresSessionStore {
    pub fn solver_history(&self, work: &Work<'_>) -> Result<Option<Ledger>, SessionError> {
        let cp = &work.session.checkpoint;
        self.load(&cp.owner, &cp.snapshot.session)?;
        self.store.inspect(&key(work)?, |row| {
            row.map(|(payload, _)| {
                serde_json::from_str(payload).map_err(|_| SessionError::StorageUnavailable)
            })
            .transpose()
        })
    }

    pub fn reserve_solver(
        &self,
        work: &Work<'_>,
        r: Reservation<'_>,
    ) -> Result<Ticket, SessionError> {
        let name = key(work)?;
        let cp = &work.session.checkpoint;
        let initial = Ledger {
            request: r.request.clone(),
            budget: r.budget.clone(),
            deadline_ms: 0,
            attempts: vec![],
            effect: None,
        };
        self.store
            .transact_locked(&name, &initial, |ledger, tx, _| {
                let sql = "SELECT payload,digest,revision FROM cg_cognitive_journals
                       WHERE scope=$1 AND kind='task-sessions-v2' FOR UPDATE";
                let row = tx
                    .query_opt(sql, &[&self.store.scope().as_str()])
                    .map_err(|_| SessionError::StorageUnavailable)?
                    .ok_or(SessionError::Unavailable)?;
                let payload = verified_payload(&row)?.0;
                let mut journal: Journal =
                    serde_json::from_str(payload).map_err(|_| SessionError::StorageUnavailable)?;
                journal.validate(self.store.scope(), &self.consent_authority)?;
                let index = journal.index(&cp.owner, &cp.snapshot.session)?;
                let current = journal.sessions[index].typed()?;
                if current.fence != work.session.fence || current.checkpoint.snapshot != cp.snapshot
                {
                    return Err(SessionError::StaleRevision);
                }
                let actual = &current.checkpoint;
                if actual.snapshot.state != SessionState::Runnable
                    || actual.pending.is_some()
                    || actual.effect_claim.is_some()
                    || !(actual
                        .goal
                        .as_artifact()
                        .is_some_and(|g| &g.basis().step == work.step)
                        || actual.goal.as_connector().is_some_and(|g| {
                            g.steps().get(actual.completed_steps.len()) == Some(work.step)
                        }))
                {
                    return Err(SessionError::InvalidState);
                }
                // The per-base row alone cannot serialize competing checkouts.
                let bindings = journal.sessions[index]
                    .solver_ledgers
                    .as_mut()
                    .ok_or(SessionError::OutcomeUnknown)?;
                let bound = bindings.get(work.step.as_str());
                if bound.is_some_and(|prior| prior != &name) {
                    return Err(SessionError::StaleRevision);
                }
                // Refuse to adopt orphan records or recreate a lost ledger.
                if bound.is_none() != ledger.attempts.is_empty() {
                    return Err(SessionError::OutcomeUnknown);
                }
                let now = database_time_ms(tx)?;
                let candidate = context_content_digest(r.candidate.as_bytes());
                let b = &r.budget;
                if r.candidate.is_empty()
                    || b.unit.is_empty()
                    || !(1..=2).contains(&b.attempts)
                    || !(1..=300000).contains(&b.latency_ms)
                    || r.latency_ms == 0
                    || ledger.request != r.request
                    || ledger.budget != *b
                {
                    return Err(SessionError::InvalidInput);
                }
                if let Some(last) = ledger.attempts.last() {
                    if matches!(last.outcome, Outcome::Unknown | Outcome::Reserved) {
                        return Err(SessionError::OutcomeUnknown);
                    }
                    if !matches!(
                        last.outcome,
                        Outcome::RejectedBeforeEffect | Outcome::OutOfMemoryBeforeEffect
                    ) || ledger.attempts.iter().any(|a| a.candidate == candidate)
                    {
                        return Err(SessionError::Duplicate);
                    }
                    if now < last.reserved_at_ms
                        || actual.budget.retries >= actual.budget.max_retries
                    {
                        return Err(SessionError::LimitExceeded);
                    }
                } else {
                    ledger.deadline_ms = actual
                        .budget
                        .deadline_ms
                        .min(now.saturating_add(b.latency_ms));
                }
                let totals = ledger
                    .attempts
                    .iter()
                    .try_fold((r.cost, r.latency_ms), |(cost, time), a| {
                        cost.checked_add(a.cost).zip(time.checked_add(a.latency_ms))
                    })
                    .ok_or(SessionError::LimitExceeded)?;
                if ledger.attempts.len() >= usize::from(b.attempts)
                    || totals.0 > b.cost
                    || totals.1 > b.latency_ms
                    || now.saturating_add(r.latency_ms)
                        > ledger.deadline_ms.min(actual.budget.deadline_ms)
                    || actual.budget.actions >= actual.budget.max_actions
                {
                    return Err(SessionError::LimitExceeded);
                }
                if bound.is_none() {
                    bindings.insert(work.step.as_str().to_owned(), name.clone());
                    self.store.persist_locked(
                        tx,
                        "task-sessions-v2",
                        payload,
                        row.get(2),
                        &journal,
                    )?;
                }
                let ordinal = ledger.attempts.len() as u8 + 1;
                ledger.attempts.push(Attempt {
                    trace: r.trace,
                    candidate,
                    ordinal,
                    cost: r.cost,
                    latency_ms: r.latency_ms,
                    reserved_at_ms: now,
                    outcome: Outcome::Reserved,
                    observation: None,
                });
                Ok(Ticket {
                    key: name.clone(),
                    ordinal,
                    request: r.request,
                    deadline_ms: ledger.deadline_ms,
                })
            })
    }

    pub fn record_solver(
        &self,
        ticket: Ticket,
        outcome: Outcome,
        observation: ContentDigest,
    ) -> Result<(), SessionError> {
        if outcome == Outcome::Reserved {
            return Err(SessionError::InvalidInput);
        }
        let expired =
            self.store
                .transact_locked(&ticket.key, &None::<Ledger>, |state, tx, _| {
                    let ledger = state.as_mut().ok_or(SessionError::Unavailable)?;
                    let last = ledger
                        .attempts
                        .last_mut()
                        .ok_or(SessionError::InvalidState)?;
                    if ledger.request != ticket.request
                        || last.ordinal != ticket.ordinal
                        || last.outcome != Outcome::Reserved
                    {
                        return Err(SessionError::StaleRevision);
                    }
                    // Lock wait counts against the deadline. Never trust a runtime's reported duration.
                    let expired = database_time_ms(tx)? >= ledger.deadline_ms;
                    last.outcome = if expired { Outcome::Unknown } else { outcome };
                    last.observation = Some(observation);
                    Ok(expired)
                })?;
        // Returning an error inside the transaction would discard the observation.
        if expired {
            return Err(SessionError::LimitExceeded);
        }
        Ok(())
    }
}
impl PostgresSessionStore {
    pub(crate) fn solver_store(&self) -> &CognitiveStore {
        &self.store
    }
}

#[cfg(target_os = "linux")]
impl PostgresSessionStore {
    pub(crate) fn claim_patch(
        &self,
        work: &Work<'_>,
        proposal: &ContentDigest,
    ) -> Result<(), SessionError> {
        let name = key(work)?;
        self.store
            .transact_locked(&name, &None::<Ledger>, |state, tx, _| {
                let ledger = state.as_mut().ok_or(SessionError::Unavailable)?;
                match ledger.effect {
                    Some(Effect::ReadBack(..)) => return Err(SessionError::Duplicate),
                    Some(_) => return Err(SessionError::OutcomeUnknown),
                    None => {}
                }
                let last = ledger.attempts.last().ok_or(SessionError::InvalidState)?;
                if last.outcome != Outcome::Proposal {
                    return Err(SessionError::InvalidState);
                }
                crate::solver_profiles::check_release(tx, self.store.scope().as_str(), last)?;
                let sql = "SELECT payload,digest,
                         floor(extract(epoch FROM clock_timestamp())*1000)::bigint
                     FROM cg_cognitive_journals
                     WHERE scope=$1 AND kind='task-sessions-v2' FOR UPDATE";
                let row = tx
                    .query_one(sql, &[&self.store.scope().as_str()])
                    .map_err(|_| SessionError::StorageUnavailable)?;
                let journal: Journal = serde_json::from_str(verified_payload(&row)?.0)
                    .map_err(|_| SessionError::StorageUnavailable)?;
                journal.validate(self.store.scope(), &self.consent_authority)?;
                let cp = &work.session.checkpoint;
                let stored = &journal.sessions[journal.index(&cp.owner, &cp.snapshot.session)?];
                let binding = stored
                    .solver_ledgers
                    .as_ref()
                    .and_then(|map| map.get(work.step.as_str()))
                    .ok_or(SessionError::OutcomeUnknown)?;
                if binding != &name {
                    return Err(SessionError::StaleRevision);
                }
                let current = stored.typed()?;
                let now =
                    u64::try_from(row.get::<_, i64>(2)).map_err(|_| SessionError::InvalidState)?;
                if current.fence != work.session.fence
                    || current.checkpoint.snapshot != cp.snapshot
                    || current.checkpoint.snapshot.state != SessionState::Runnable
                    || now >= ledger.deadline_ms
                {
                    return Err(SessionError::StaleRevision);
                }
                ledger.effect = Some(Effect::Writing(proposal.clone()));
                Ok(())
            })
    }

    pub(crate) fn ack_patch(
        &self,
        work: &Work<'_>,
        proposal: &ContentDigest,
        read: Option<&ContentDigest>,
    ) -> Result<(), SessionError> {
        self.store
            .transact(
                &key(work)?,
                &None::<Ledger>,
                |state| -> Result<(), SessionError> {
                    let ledger = state.as_mut().ok_or(SessionError::OutcomeUnknown)?;
                    ledger.effect = Some(match (&ledger.effect, read) {
                        (Some(Effect::Writing(p)), None) if p == proposal => {
                            Effect::Reading(p.clone())
                        }
                        (Some(Effect::Reading(p)), Some(observation)) if p == proposal => {
                            Effect::ReadBack(p.clone(), observation.clone())
                        }
                        _ => return Err(SessionError::OutcomeUnknown),
                    });
                    Ok(())
                },
            )
            .map_err(|_| SessionError::OutcomeUnknown)
    }
}
