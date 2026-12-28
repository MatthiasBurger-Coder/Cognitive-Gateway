//! One existing PostgreSQL journal row per immutable repair run. The row lock
//! serializes ordinal allocation. Linked #480 receipts stay locked through commit.
use super::{PostgresSessionStore, development_evidence::linked_receipt};
use crate::cognitive_store::verified_payload;
use gateway_application::sessions::{
    SessionError, SessionJournalPort, SessionSnapshot,
    attempts::{recurrence::*, *},
    development::{Outcome, Receipt},
};
use postgres::Transaction;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
type Result<T> = std::result::Result<T, SessionError>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    id: AttemptRef,
    proof: AttemptRef,
    pi: bool,
    codex: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delivery: Option<Delivery>,
    id: AttemptRef,
    received_ms: i64,
    // Preserve identity and the vector position after expiry to prevent replay.
    evidence: Option<AttemptEvidence>,
    receipt_digest: AttemptRef,
    outcome: Outcome,
}

pub(super) fn journal_key(task: &RepairTask) -> Result<String> {
    let identity = serde_json::to_vec(&(&task.owner, &task.worktree, &task.session, &task.run))
        .map_err(|_| SessionError::InvalidInput)?;
    Ok(format!("repair-v1-{:x}", Sha256::digest(identity)))
}

fn locked_receipt(
    tx: &mut Transaction<'_>,
    task: &RepairTask,
    snapshot: &SessionSnapshot,
    key: &AttemptRef,
) -> Result<(Receipt, AttemptRef)> {
    let kind = format!("development-v1-{}", key.as_str());
    let row = tx
        .query_opt(
            "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
            &[&task.scope.as_str(), &kind],
        )
        .map_err(|_| SessionError::StorageUnavailable)?
        .ok_or(SessionError::Unavailable)?;
    let (raw, digest) = verified_payload(&row)?;
    let (receipt, time) = linked_receipt(raw, snapshot.state)?;
    let a = receipt.assignment();
    if a.revision != snapshot.revision
        || a.scope != task.scope
        || a.owner != task.owner
        || a.run != task.run
        || a.session != task.session
        || a.repository != task.repository
        || a.issue != task.issue
        || receipt.key() != key.as_str()
    {
        return Err(SessionError::ScopeDenied);
    }
    if time.is_none()
        || receipt
            .checks()
            .is_none_or(|checks| checks.results.contains(&Outcome::Cancelled))
        || receipt.outcome() == Outcome::Cancelled
    {
        return Err(SessionError::InvalidState);
    }
    Ok((receipt, AttemptRef::try_from(digest.to_owned())?))
}

fn database_time(tx: &mut Transaction<'_>) -> Result<i64> {
    tx.query_one(
        "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
        &[],
    )
    .map(|r| r.get(0))
    .map_err(|_| SessionError::StorageUnavailable)
}

impl PostgresSessionStore {
    fn repair_state(
        &self,
        task: &RepairTask,
        source: &dyn AttemptSource,
    ) -> Result<SessionSnapshot> {
        source.authorize(task)?;
        if self.store.scope() != &task.scope {
            return Err(SessionError::ScopeDenied);
        }
        let cp = self.load(&task.owner, &task.session)?.checkpoint;
        if cp.snapshot.run != task.run || cp.goal.scope() != &task.scope {
            return Err(SessionError::ScopeDenied);
        }
        Ok(cp.snapshot)
    }
}

impl AttemptJournal for PostgresSessionStore {
    fn record_attempt(
        &self,
        task: &RepairTask,
        id: &AttemptRef,
        source: &dyn AttemptSource,
    ) -> Result<u64> {
        let snapshot = self.repair_state(task, source)?;
        self.store
            .transact_locked(&journal_key(task)?, &Vec::<Slot>::new(), |slots, tx, _| {
                let evidence = source
                    .current(task, id)?
                    .ok_or(SessionError::AuthorityDenied)?;
                let (receipt, receipt_digest) =
                    locked_receipt(tx, task, &snapshot, &evidence.development_key)?;
                if (receipt.outcome() == Outcome::Failed) != evidence.failure_class.is_some()
                    || (receipt.outcome() == Outcome::Verified && evidence.transient)
                {
                    return Err(SessionError::InvalidInput);
                }
                source.authorize(task)?;
                let received_ms = database_time(tx)?;
                if let Some((index, old)) = slots.iter().enumerate().find(|(_, s)| s.id == *id) {
                    if old.receipt_digest != receipt_digest
                        || old.evidence.as_ref() != Some(&evidence)
                        || old.expired(received_ms)
                    {
                        return Err(SessionError::StaleRevision);
                    }
                    return Ok(index as u64 + 1);
                }
                if slots.iter().any(|s| s.receipt_digest == receipt_digest) {
                    return Err(SessionError::Duplicate);
                }
                if slots.len() >= MAX_ATTEMPTS {
                    return Err(SessionError::LimitExceeded);
                }
                slots.push(Slot {
                    delivery: None,
                    id: id.clone(),
                    received_ms,
                    evidence: Some(evidence),
                    receipt_digest,
                    outcome: receipt.outcome(),
                });
                Ok(slots.len() as u64)
            })
    }

    fn diagnostics(
        &self,
        task: &RepairTask,
        source: &dyn AttemptSource,
    ) -> Result<Vec<Diagnostic>> {
        self.with_diagnostics(task, source, |_, rows, _| Ok(rows))
    }
}

impl PostgresSessionStore {
    fn with_diagnostics<T>(
        &self,
        task: &RepairTask,
        source: &dyn AttemptSource,
        project: impl FnOnce(&mut [Slot], Vec<Diagnostic>, i64) -> Result<T>,
    ) -> Result<T> {
        let snapshot = self.repair_state(task, source)?;
        self.store
            .transact_locked(&journal_key(task)?, &Vec::<Slot>::new(), |slots, tx, _| {
                if slots.len() > MAX_ATTEMPTS {
                    return Err(SessionError::LimitExceeded);
                }
                let task_digest = task.task_digest()?;
                let mut rows = Vec::new();
                let start = database_time(tx)?;
                for (index, slot) in slots.iter_mut().enumerate() {
                    if slot.expired(start) {
                        slot.evidence = None;
                    }
                    let Some(evidence) = &slot.evidence else {
                        continue;
                    };
                    let Some(current) = source.current(task, &slot.id)? else {
                        slot.evidence = None;
                        continue;
                    };
                    if current != *evidence {
                        return Err(SessionError::StaleRevision);
                    }
                    let (receipt, digest) =
                        locked_receipt(tx, task, &snapshot, &evidence.development_key)?;
                    if slot.receipt_digest != digest || slot.outcome != receipt.outcome() {
                        return Err(SessionError::StaleRevision);
                    }
                    rows.push(Diagnostic {
                        task_digest: task_digest.clone(),
                        id: slot.id.clone(),
                        ordinal: index as u64 + 1,
                        received_ms: slot.received_ms,
                        revision: receipt.assignment().revision,
                        head: receipt.assignment().head.clone(),
                        result: receipt.outcome(),
                        evidence: current,
                    });
                }
                source.authorize(task)?;
                let now = database_time(tx)?;
                rows.retain(|d| {
                    let slot = &mut slots[d.ordinal as usize - 1];
                    if slot.expired(now) {
                        slot.evidence = None;
                        false
                    } else {
                        true
                    }
                });
                project(slots, rows, now)
            })
    }
}

impl Slot {
    fn expired(&self, now: i64) -> bool {
        self.outcome == Outcome::Failed && now >= self.received_ms.saturating_add(RETENTION_MS)
    }
}

impl RepairAdvisories for PostgresSessionStore {
    fn repair_advisories(
        &self,
        task: &RepairTask,
        source: &dyn AdvisorySource,
    ) -> Result<Vec<Advisory>> {
        self.with_diagnostics(task, source, |slots, rows, now| {
            let reader = source.reader(task)?;
            if slots
                .windows(2)
                .any(|s| s[1].received_ms < s[0].received_ms)
                || slots.last().is_some_and(|s| s.received_ms > now)
            {
                return Err(SessionError::StaleRevision);
            }
            if rows.last().is_none_or(|r| r.ordinal != slots.len() as u64) {
                return Ok(Vec::new());
            }
            let mut notices = Vec::new();
            for advisory in active(task, &rows)? {
                let proof = AttemptRef::try_from(format!(
                    "{:x}",
                    Sha256::digest(
                        serde_json::to_vec(&advisory.attempts)
                            .map_err(|_| SessionError::InvalidInput)?
                    )
                ))?;
                let prior = slots
                    .iter()
                    .position(|s| s.delivery.as_ref().is_some_and(|d| d.id == advisory.id));
                let at = prior
                    .or_else(|| slots.iter().position(|s| s.id == advisory.attempts[2]))
                    .ok_or(SessionError::StaleRevision)?;
                let delivery = slots[at].delivery.get_or_insert_with(|| Delivery {
                    id: advisory.id.clone(),
                    proof: proof.clone(),
                    pi: false,
                    codex: false,
                });
                if delivery.id != advisory.id || delivery.proof != proof {
                    // Revoked or expired supporting evidence cannot reopen the episode.
                    continue;
                }
                let already_sent = match reader {
                    Reader::Pi => std::mem::replace(&mut delivery.pi, true),
                    Reader::Codex => std::mem::replace(&mut delivery.codex, true),
                    Reader::Status => false,
                };
                if !already_sent {
                    notices.push(advisory);
                }
            }
            Ok(notices)
        })
    }
}

// Pre-edit advice uses only the signed and currently admitted pair. Reading
// does not create a journal or infer an attempt from a successful receipt.
impl PostgresSessionStore {
    pub(crate) fn confirmed_repair(
        &self,
        assignment: &gateway_application::sessions::development::Assignment,
        worktree: &AttemptRef,
        failed: &AttemptRef,
        repaired: &AttemptRef,
    ) -> Result<bool> {
        let a = assignment;
        let task = RepairTask {
            owner: a.owner.clone(),
            worktree: worktree.clone(),
            scope: a.scope.clone(),
            session: a.session.clone(),
            run: a.run.clone(),
            repository: a.repository,
            issue: a.issue,
        };
        let snapshot = self.load(&a.owner, &a.session)?.checkpoint.snapshot;
        let kind = journal_key(&task)?;
        let mut connection = self
            .database()
            .get()
            .map_err(|_| SessionError::StorageUnavailable)?;
        let mut tx = connection
            .transaction()
            .map_err(|_| SessionError::StorageUnavailable)?;
        let row=tx.query_opt("SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
            &[&task.scope.as_str(),&kind]).map_err(|_|SessionError::StorageUnavailable)?
            .ok_or(SessionError::Unavailable)?;
        let slots: Vec<Slot> = serde_json::from_str(verified_payload(&row)?.0)
            .map_err(|_| SessionError::StorageUnavailable)?;
        let find = |id: &AttemptRef| {
            slots
                .iter()
                .position(|slot| slot.id == *id)
                .ok_or(SessionError::Unavailable)
        };
        let (before, after) = (find(failed)?, find(repaired)?);
        if slots.len() > MAX_ATTEMPTS || before >= after {
            return Ok(false);
        }
        let failure = &slots[before];
        let repair = &slots[after];
        let (Some(first), Some(last)) = (&failure.evidence, &repair.evidence) else {
            return Ok(false);
        };
        if first.transient
            || first.check != last.check
            || first.target != last.target
            || first.applicability != last.applicability
        {
            return Ok(false);
        }
        let (original, first_digest) =
            locked_receipt(&mut tx, &task, &snapshot, &first.development_key)?;
        let (fixed, last_digest) =
            locked_receipt(&mut tx, &task, &snapshot, &last.development_key)?;
        let now = database_time(&mut tx)?;
        Ok(failure.receipt_digest == first_digest
            && repair.receipt_digest == last_digest
            && failure.outcome == Outcome::Failed
            && original.outcome() == Outcome::Failed
            && repair.outcome == Outcome::Verified
            && fixed.outcome() == Outcome::Verified
            && fixed.assignment() == assignment
            && failure.received_ms <= repair.received_ms
            && repair.received_ms <= now
            && !failure.expired(now))
    }
}
