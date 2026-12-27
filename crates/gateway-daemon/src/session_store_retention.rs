//! Scope-local terminal batches and lookup rows share the live journal transaction.
use super::*;
use crate::cognitive_store::verified_payload;
use postgres::Transaction;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Retention {
    pub(super) batches: u64,
    archived_sessions: u64,
    pub(super) audit_high_water: u64,
}

pub(super) enum Lookup<'a> {
    Session(&'a SessionId),
    Command(&'a CommandKey),
    Record(&'a OwnerBinding, &'a RecordRef),
    Consent(&'a OwnerBinding, &'a ConsentRecordRef),
}

impl Lookup<'_> {
    pub(super) fn key(&self) -> Result<String, SessionError> {
        let bytes = match self {
            Self::Session(id) => serde_json::to_vec(&("session", id)),
            Self::Command(key) => serde_json::to_vec(&("command", key)),
            Self::Record(owner, r) => serde_json::to_vec(&("record", owner, r.id(), r.revision())),
            Self::Consent(owner, r) => serde_json::to_vec(&("consent", owner, r)),
        }
        .map_err(|_| SessionError::InvalidState)?;
        Ok(format!("task-index-v2-{:x}", Sha256::digest(bytes)))
    }
}

fn eligible(s: &StoredSession) -> bool {
    let c = &s.checkpoint;
    c.snapshot.state.terminal()
        && c.lease_until_ms.is_none()
        && c.pending.is_none()
        && c.snapshot.pending.is_none()
        && matches!(
            c.snapshot.dispatch_knowledge,
            DispatchKnowledge::None | DispatchKnowledge::Stopped | DispatchKnowledge::Verified
        )
}

fn references(c: &Checkpoint, r: &Record) -> bool {
    if c.owner != r.owner {
        return false;
    }
    let id = &r.reference;
    match r.kind {
        RecordKind::Artifact => c.artifact.as_ref() == Some(id),
        RecordKind::Evidence => c.snapshot.final_evidence.as_ref() == Some(id),
        RecordKind::PreExecutionGoal => c
            .pre_execution_goal
            .as_ref()
            .is_some_and(|v| v.record == *id),
        RecordKind::CompleteBefore => c
            .prepared_before
            .iter()
            .chain(c.completed_steps.iter().map(|s| &s.before))
            .any(|v| v.record == *id),
        RecordKind::ModelProposal => c
            .model_proposal
            .iter()
            .chain(c.completed_steps.iter().map(|s| &s.proposal))
            .any(|v| v.result.as_ref() == Some(id)),
        RecordKind::CompleteAfter => c
            .effect_claim
            .iter()
            .chain(c.completed_steps.iter().map(|s| &s.effect))
            .any(|v| v.after.as_ref().is_some_and(|a| a.record == *id)),
    }
}

impl Journal {
    pub(super) fn audit_high_water(&self) -> u64 {
        self.retention
            .map_or(self.observation_policy_audits.len() as u64, |r| {
                r.audit_high_water
            })
    }

    fn lengths(&self) -> [usize; 4] {
        [
            self.sessions.len(),
            self.commands.len(),
            self.records.len(),
            self.grants.len(),
        ]
    }

    fn keys_since(&self, [s, c, r, g]: [usize; 4]) -> Result<Vec<String>, SessionError> {
        self.sessions[s..]
            .iter()
            .map(|v| Lookup::Session(&v.checkpoint.snapshot.session))
            .chain(self.commands[c..].iter().map(|v| Lookup::Command(&v.key)))
            .chain(
                self.records[r..]
                    .iter()
                    .map(|v| Lookup::Record(&v.owner, &v.reference)),
            )
            .chain(
                self.grants[g..]
                    .iter()
                    .map(|v| Lookup::Consent(&v.binding.owner, &v.reference)),
            )
            .map(|v| v.key())
            .collect()
    }

    // One pass over a bounded generation. Keep all record bytes and original audit ordinals.
    fn split_terminal(&mut self) -> Result<Option<Self>, SessionError> {
        let ids: BTreeSet<_> = self
            .sessions
            .iter()
            .filter(|s| eligible(s))
            .map(|s| s.checkpoint.snapshot.session.clone())
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let mut stats = self.retention.unwrap_or(Retention {
            batches: 0,
            archived_sessions: 0,
            audit_high_water: self.audit_high_water(),
        });
        stats.batches = stats
            .batches
            .checked_add(1)
            .ok_or(SessionError::LimitExceeded)?;
        stats.archived_sessions = stats
            .archived_sessions
            .checked_add(ids.len() as u64)
            .ok_or(SessionError::LimitExceeded)?;
        self.retention = Some(stats);
        let mut archive = Self::initial();
        archive.retention = Some(stats);
        archive.sessions = self
            .sessions
            .extract_if(.., |s| ids.contains(&s.checkpoint.snapshot.session))
            .collect();
        archive.commands = self
            .commands
            .extract_if(.., |c| ids.contains(&c.outcome.session))
            .collect();
        archive.grants = self
            .grants
            .extract_if(.., |g| ids.contains(&g.binding.session))
            .collect();
        archive.records = self
            .records
            .extract_if(.., |r| {
                archive
                    .sessions
                    .iter()
                    .any(|s| references(&s.checkpoint, r))
            })
            .collect();
        for audit in std::mem::take(&mut self.observation_policy_audits) {
            if ids.contains(&audit.session()?) {
                archive.observation_policy_audits.push(audit);
            } else {
                self.observation_policy_audits.push(audit);
            }
        }
        Ok(Some(archive))
    }
}

fn storage(_: postgres::Error) -> SessionError {
    SessionError::StorageUnavailable
}

// A scope can retain 1024 full live generations by default. Only starts spend
// this quota. A lower operator setting must never strand existing work.
fn check_retained_capacity(tx: &mut Transaction<'_>, live: &Journal) -> Result<(), SessionError> {
    let setting: Option<String> = tx
        .query_one(
            "SELECT current_setting('cg.max_retained_sessions', true)",
            &[],
        )
        .map_err(storage)?
        .get(0);
    let limit = match setting {
        None => 65_536,
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| SessionError::StorageUnavailable)?,
    };
    let archived = live.retention.map_or(0, |stats| stats.archived_sessions);
    if archived
        .checked_add(live.sessions.len() as u64)
        .is_none_or(|total| total > limit)
    {
        return Err(SessionError::LimitExceeded);
    }
    Ok(())
}

pub(super) fn archive_name(index: &str) -> Result<String, SessionError> {
    let batch = serde_json::from_str::<u64>(index).map_err(|_| SessionError::StorageUnavailable)?;
    Ok(format!("task-archive-v2-{batch}"))
}

fn batch_number(j: &Journal) -> Result<u64, SessionError> {
    let stats = j.retention.ok_or(SessionError::StorageUnavailable)?;
    Ok(stats.batches)
}

impl PostgresSessionStore {
    pub(super) fn decode_archive(
        &self,
        name: &str,
        payload: &str,
    ) -> Result<Journal, SessionError> {
        let j: Journal =
            serde_json::from_str(payload).map_err(|_| SessionError::StorageUnavailable)?;
        if format!("task-archive-v2-{}", batch_number(&j)?) != name
            || j.sessions.is_empty()
            || !j.sessions.iter().all(eligible)
        {
            return Err(SessionError::StorageUnavailable);
        }
        j.validate(self.store.scope(), &self.consent_authority)?;
        Ok(j)
    }

    pub(super) fn lookup<R>(
        &self,
        lookup: Lookup<'_>,
        operation: impl Fn(&Journal) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        // Moves are one-way and atomic. A live miss can safely consult the index after unlocking.
        let error = match self.read(&operation) {
            Err(e @ (SessionError::ScopeDenied | SessionError::Unavailable)) => e,
            result => return result,
        };
        let name = self
            .store
            .inspect(&lookup.key()?, |row| archive_name(row.ok_or(error)?.0))?;
        self.store.inspect(&name, |row| {
            let (payload, _) = row.ok_or(SessionError::StorageUnavailable)?;
            operation(&self.decode_archive(&name, payload)?)
        })
    }

    fn archive(&self, tx: &mut Transaction<'_>, live: &mut Journal) -> Result<(), SessionError> {
        let Some(batch) = live.split_terminal()? else {
            return Ok(());
        };
        batch.validate(self.store.scope(), &self.consent_authority)?;
        live.validate(self.store.scope(), &self.consent_authority)?;
        let index = batch_number(&batch)?.to_string();
        let name = format!("task-archive-v2-{index}");
        let payload = serde_json::to_string(&batch).map_err(|_| SessionError::InvalidState)?;
        if payload.len() > 33_554_432 {
            return Err(SessionError::LimitExceeded);
        }
        let scope = self.store.scope().as_str();
        let digest = format!("{:x}", Sha256::digest(&payload));
        tx.execute(
            "INSERT INTO cg_cognitive_journals VALUES ($1,$2,0,$3,$4)",
            &[&scope, &name, &payload, &digest],
        )
        .map_err(storage)?;
        let index_digest = format!("{:x}", Sha256::digest(&index));
        tx.execute(
            "INSERT INTO cg_cognitive_journals SELECT $1,k,0,$3,$4 FROM unnest($2::text[]) AS k",
            &[&scope, &batch.keys_since([0; 4])?, &index, &index_digest],
        )
        .map_err(storage)?;
        Ok(())
    }

    // Terminal withdrawal is the sole supported mutation of a historical batch.
    fn update_archived<R>(
        &self,
        tx: &mut Transaction<'_>,
        name: &str,
        operation: impl FnOnce(&mut Journal) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        let scope = self.store.scope().as_str();
        let row = tx.query_one("SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR UPDATE", &[&scope,&name]).map_err(storage)?;
        let mut batch = self.decode_archive(name, verified_payload(&row)?.0)?;
        let result = operation(&mut batch)?;
        batch.validate(self.store.scope(), &self.consent_authority)?;
        let payload = serde_json::to_string(&batch).map_err(|_| SessionError::InvalidState)?;
        let digest = format!("{:x}", Sha256::digest(&payload));
        tx.execute("UPDATE cg_cognitive_journals SET payload=$3,digest=$4,revision=revision+1 WHERE scope=$1 AND kind=$2", &[&scope,&name,&payload,&digest]).map_err(storage)?;
        Ok(result)
    }

    /// Trusted host maintenance. Only settled terminal sessions can leave the live row.
    pub fn archive_terminal(&self) -> Result<usize, SessionError> {
        self.store
            .transact_locked("task-sessions-v2", &Journal::initial(), |live, tx, _| {
                live.validate(self.store.scope(), &self.consent_authority)?;
                let before = live.sessions.len();
                self.archive(tx, live)?;
                Ok(before - live.sessions.len())
            })
    }

    pub(super) fn update<R>(
        &self,
        target: Option<&SessionId>,
        operation: impl FnOnce(&mut Journal) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        let scope = self.store.scope().as_str();
        self.store.transact_locked(
            "task-sessions-v2",
            &Journal::initial(),
            |live, tx, size| {
                live.validate(self.store.scope(), &self.consent_authority)?;
                if (target.is_none() && live.sessions.len() >= MAX_SESSIONS)
                    || live.commands.len() >= MAX_ENTRIES - MAX_SESSIONS
                    || live.records.len() >= MAX_ENTRIES - 1
                    || live.grants.len() >= MAX_ENTRIES
                    || observation_audit::near_limit(live)
                    || size >= 24 * 1024 * 1024
                {
                    self.archive(tx, live)?;
                }
                if let Some(id) = target
                    && !live.sessions.iter().any(|s| &s.checkpoint.snapshot.session == id)
                    && let Some(row) = tx.query_opt(
                        "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
                        &[&scope, &Lookup::Session(id).key()?],
                    ).map_err(storage)?
                {
                    return self.update_archived(tx, &archive_name(verified_payload(&row)?.0)?, operation);
                }
                let prior = live.lengths();
                let result = operation(live)?;
                // Keep one command slot per unfinished session for revision-bound cancellation.
                if live.commands.len() > prior[1] && live.commands.len() > MAX_ENTRIES - MAX_SESSIONS {
                    let unfinished = live.sessions.iter()
                        .filter(|s| !s.checkpoint.snapshot.state.terminal()).count();
                    if live.commands.len() + unfinished > MAX_ENTRIES {
                        return Err(SessionError::LimitExceeded);
                    }
                }
                if live.retention.is_some() && live.lengths() != prior {
                    let keys = live.keys_since(prior)?;
                    let duplicate = tx.query_opt(
                        "SELECT 1 FROM cg_cognitive_journals WHERE scope=$1 AND kind=ANY($2) LIMIT 1",
                        &[&scope, &keys],
                    ).map_err(storage)?;
                    if duplicate.is_some() {
                        return Err(SessionError::Duplicate);
                    }
                }
                if live.sessions.len() > prior[0] {
                    check_retained_capacity(tx, live)?;
                }
                live.validate(self.store.scope(), &self.consent_authority)?;
                Ok(result)
            },
        )
    }
}
