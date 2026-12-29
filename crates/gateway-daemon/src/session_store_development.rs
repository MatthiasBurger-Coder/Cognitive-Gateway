//! Independent receipt rows leave terminal sessions and archive bytes intact.
use super::*;
use crate::{cognitive_store::verified_payload, development::IndependentVerifier};
use gateway_application::sessions::development::*;

#[path = "learning_status.rs"]
mod status;
pub(crate) use status::learning_status;

// Separate journal kind keeps the signed source and legacy receipt format intact.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Progress {
    failures: u64,
    acknowledged: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    receipt: Option<Receipt>,
    quarantined: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observed_at: Option<i64>,
}

pub(crate) fn now_seconds() -> Result<i64, SessionError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| SessionError::Unavailable)?
        .as_secs()
        .try_into()
        .map_err(|_| SessionError::LimitExceeded)
}

impl Entry {
    fn reconcile(&mut self, receipt: Receipt) -> Result<Receipt, SessionError> {
        if self.quarantined {
            return Err(SessionError::StaleRevision);
        }
        match &self.receipt {
            Some(original) if original != &receipt => {
                self.quarantined = true;
                Err(SessionError::StaleRevision)
            }
            Some(original) => Ok(original.clone()),
            None => {
                self.observed_at = Some(now_seconds()?);
                self.receipt = Some(receipt.clone());
                Ok(receipt)
            }
        }
    }
}

/// Validate the exact #480 journal under the caller's transaction lock.
pub(super) fn linked_receipt(
    raw: &str,
    state: SessionState,
) -> Result<(Receipt, Option<i64>), SessionError> {
    let entry: Entry = serde_json::from_str(raw).map_err(|_| SessionError::StorageUnavailable)?;
    let receipt = entry.receipt.ok_or(SessionError::Unavailable)?;
    receipt.validate(state)?;
    if entry.quarantined {
        return Err(SessionError::StaleRevision);
    }
    Ok((receipt, entry.observed_at))
}

fn binding(task: &Assignment, current: &FencedSession) -> Result<SessionState, SessionError> {
    let cp = &current.checkpoint;
    let snapshot = &cp.snapshot;
    if task.owner != cp.owner
        || &task.scope != cp.goal.scope()
        || task.session != snapshot.session
        || task.run != snapshot.run
        || task.revision != snapshot.revision
    {
        return Err(SessionError::ScopeDenied);
    }
    Ok(snapshot.state)
}

impl PostgresSessionStore {
    /// Host supplies an independent policy snapshot, never a client result.
    pub fn verify_development(
        &self,
        task: &Assignment,
        source: &IndependentVerifier,
    ) -> Result<Receipt, SessionError> {
        self.assess_development(task, source)
    }

    pub(crate) fn assess_development(
        &self,
        task: &Assignment,
        source: &impl ChangeVerifier,
    ) -> Result<Receipt, SessionError> {
        let current = self.load(&task.owner, &task.session)?;
        let state = binding(task, &current)?;
        let observation = match assess(task, state, source) {
            Ok(receipt) => Some(receipt),
            Err(SessionError::StaleRevision) => None,
            Err(error) => return Err(error),
        };
        let key = task.key()?;
        let kind = format!("development-v1-{key}");
        self.store
            .transact_locked(&kind, &Entry::default(), |entry, tx, _| {
                // Lock in live -> archive order, as in terminal retention. Never
                // hold database locks across network or checkout operations.
                let scope = self.store.scope().as_str();
                let mut read = |kind: &str| -> Result<String, SessionError> {
                    let query = "SELECT payload,digest FROM cg_cognitive_journals
                    WHERE scope=$1 AND kind=$2 FOR SHARE";
                    let row = tx
                        .query_one(query, &[&scope, &kind])
                        .map_err(|_| SessionError::StorageUnavailable)?;
                    Ok(verified_payload(&row)?.0.to_owned())
                };
                let live: Journal = serde_json::from_str(&read("task-sessions-v2")?)
                    .map_err(|_| SessionError::StorageUnavailable)?;
                live.validate(self.store.scope(), &self.consent_authority)?;
                let journal = if live
                    .sessions
                    .iter()
                    .any(|s| s.checkpoint.snapshot.session == task.session)
                {
                    live
                } else {
                    let name =
                        retention::archive_name(&read(&Lookup::Session(&task.session).key()?)?)?;
                    self.decode_archive(&name, &read(&name)?)?
                };
                let locked =
                    journal.sessions[journal.index(&task.owner, &task.session)?].typed()?;
                if binding(task, &locked)? != state || locked.fence != current.fence {
                    return Err(SessionError::StaleRevision);
                }
                if let Some(prior) = &entry.receipt {
                    prior.validate(state)?;
                    if prior.key() != key {
                        return Err(SessionError::StorageUnavailable);
                    }
                }
                // Commit quarantine even though the caller receives a denial.
                match observation {
                    Some(receipt) => Ok(entry.reconcile(receipt)),
                    None if entry.receipt.is_some() => {
                        entry.quarantined = true;
                        Ok(Err(SessionError::StaleRevision))
                    }
                    None => Err(SessionError::StaleRevision),
                }
            })?
    }

    /// Reobserve once. Only retry storage failures in the local handoff.
    pub(crate) fn verify_and_capture(
        &self,
        task: &Assignment,
        source: &impl ChangeVerifier,
        capture: impl Fn(&Receipt, i64) -> Result<(), SessionError>,
    ) -> Result<Receipt, SessionError> {
        let receipt = self.assess_development(task, source)?;
        if receipt.outcome() != Outcome::Verified {
            return Ok(receipt);
        }
        let kind = format!("development-v1-{}", receipt.key());
        let attempt = || {
            self.store.transact_locked(
                &format!("capture-progress-v1-{}", receipt.key()),
                &Progress::default(),
                |progress, tx, _| -> Result<_, SessionError> {
                    let row = tx.query_one(
                        "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
                        &[&task.scope.as_str(), &kind],
                    ).map_err(|_| SessionError::StorageUnavailable)?;
                    let entry: Entry = serde_json::from_str(verified_payload(&row)?.0)
                        .map_err(|_| SessionError::StorageUnavailable)?;
                    if entry.quarantined || entry.receipt.as_ref() != Some(&receipt) {
                        return Err(SessionError::StaleRevision);
                    }
                    if let Some(link)=receipt.repair() {
                        let prior=tx.query_one(
                            "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
                            &[&task.scope.as_str(), &format!("development-v1-{}",link.failed_receipt)],
                        ).map_err(|_| SessionError::StorageUnavailable)?;
                        let (failed,time)=linked_receipt(verified_payload(&prior)?.0,SessionState::Completed)?;
                        if time.is_none() || !link.matches(task,&failed) {
                            return Err(SessionError::StaleRevision);
                        }
                    }
                    // Capture commits independently. A crash here can lose this
                    // acknowledgement, never the durable admission decision.
                    let result = capture(&receipt, entry.observed_at.ok_or(SessionError::StaleRevision)?);
                    if result.is_ok() {
                        progress.acknowledged = true;
                    } else {
                        progress.failures = progress.failures.saturating_add(1);
                    }
                    Ok(result)
                },
            )?
        };
        match attempt() {
            Err(SessionError::StorageUnavailable) => attempt()?,
            result => result?,
        }
        Ok(receipt)
    }

    /// Historical outcome only. Successful reuse always goes through a fresh
    /// verify_development call, including an identical retry after a timeout.
    pub fn development_history(&self, task: &Assignment) -> Result<Receipt, SessionError> {
        self.captured_development(task).map(|pair| pair.0)
    }

    pub(crate) fn captured_development(
        &self,
        task: &Assignment,
    ) -> Result<(Receipt, Option<i64>), SessionError> {
        let current = self.load(&task.owner, &task.session)?;
        let state = binding(task, &current)?;
        let kind = format!("development-v1-{}", task.key()?);
        self.store.inspect(&kind, |row| {
            let (receipt, observed_at) =
                linked_receipt(row.ok_or(SessionError::Unavailable)?.0, state)?;
            if receipt.assignment() != task {
                return Err(SessionError::StaleRevision);
            }
            Ok((receipt, observed_at))
        })
    }
}
