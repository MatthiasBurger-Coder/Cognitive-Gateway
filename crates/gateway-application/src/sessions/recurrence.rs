//! A deterministic advisory projection over already admitted task diagnostics.
//! No operation, retry, budget change or decision about an RCA stop.
use super::*;
use sha2::{Digest, Sha256};

const WINDOW_MS: i64 = 600_000;

impl RepairTask {
    pub fn task_digest(&self) -> Result<AttemptRef, SessionError> {
        let bytes = serde_json::to_vec(&(
            self.scope.as_str(),
            &self.owner,
            &self.worktree,
            &self.session,
            &self.run,
            self.repository,
            self.issue,
        ))
        .map_err(|_| SessionError::InvalidInput)?;
        AttemptRef::try_from(format!("{:x}", Sha256::digest(bytes)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Pi,
    Codex,
    Status,
}

/// The admitting host identifies the reader, independently of client payloads.
pub trait AdvisorySource: AttemptSource {
    fn reader(&self, task: &RepairTask) -> Result<Reader, SessionError>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Advisory {
    pub id: AttemptRef,
    pub attempts: [AttemptRef; 3],
    pub review: &'static str,
}

pub trait RepairAdvisories {
    /// Pi and Codex each claim one delivery per active episode. Status is
    /// repeatable and does not consume either delivery.
    fn repair_advisories(
        &self,
        task: &RepairTask,
        source: &dyn AdvisorySource,
    ) -> Result<Vec<Advisory>, SessionError>;
}

fn same_target(a: &Diagnostic, b: &Diagnostic) -> bool {
    a.evidence.check == b.evidence.check && a.evidence.target == b.evidence.target
}

fn equivalent(a: &Diagnostic, b: &Diagnostic) -> bool {
    same_target(a, b)
        && a.evidence.hypothesis == b.evidence.hypothesis
        && a.evidence.failure_class == b.evidence.failure_class
        && a.evidence.evidence_revision == b.evidence.evidence_revision
}

/// Derive active episodes from one ordered, bounded journal. An episode is
/// identified by its equivalence class and last verified repair. Its ID stays
/// stable if the oldest observation disappears. The host checks the original
/// proof again and suppresses a changed proof before delivery.
pub fn active(task: &RepairTask, rows: &[Diagnostic]) -> Result<Vec<Advisory>, SessionError> {
    if rows.len() > MAX_ATTEMPTS {
        return Err(SessionError::LimitExceeded);
    }
    let binding = task.task_digest()?;
    let mut segment = 0;
    let mut open: Vec<(&Diagnostic, Advisory)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut last_time = 0;
    let mut last_ordinal = 0;
    for (index, row) in rows.iter().enumerate() {
        if row.task_digest != binding {
            return Err(SessionError::ScopeDenied);
        }
        if row.received_ms < last_time
            || row.ordinal <= last_ordinal
            || !seen.insert(row.id.as_str())
        {
            return Err(SessionError::StaleRevision);
        }
        if row.ordinal != last_ordinal + 1 {
            // A missing attempt might be a repair. Never bridge that gap.
            segment = index;
            open.clear();
        }
        last_time = row.received_ms;
        last_ordinal = row.ordinal;
        if row.result == Outcome::Verified {
            open.retain(|(trigger, _)| !same_target(trigger, row));
            continue;
        }
        if row.result != Outcome::Failed
            || row.evidence.transient
            || row.evidence.failure_class.is_none()
            || open.iter().any(|(trigger, _)| equivalent(trigger, row))
        {
            continue;
        }
        let prior = &rows[..index];
        let repair = prior
            .iter()
            .rev()
            .find(|other| other.result == Outcome::Verified && same_target(other, row));
        let mut recent = prior[segment..]
            .iter()
            .rev()
            .take_while(|other| {
                other.received_ms > row.received_ms - WINDOW_MS
                    && repair.is_none_or(|fixed| other.ordinal > fixed.ordinal)
            })
            .filter(|other| {
                other.result == Outcome::Failed
                    && !other.evidence.transient
                    && equivalent(other, row)
            });
        let (Some(second), Some(first)) = (recent.next(), recent.next()) else {
            continue;
        };
        let e = &row.evidence;
        let key = serde_json::to_vec(&(
            "repair-episode-v1",
            &binding,
            &e.check,
            &e.target,
            &e.failure_class,
            &e.hypothesis,
            &e.evidence_revision,
            repair.map(|r| &r.id),
        ))
        .map_err(|_| SessionError::InvalidInput)?;
        let advisory = Advisory {
            id: AttemptRef::try_from(format!("{:x}", Sha256::digest(key)))?,
            attempts: [first.id.clone(), second.id.clone(), row.id.clone()],
            review: "Review the root cause or change approach. Existing stop rules still apply.",
        };
        open.push((row, advisory));
    }
    Ok(open.into_iter().map(|(_, a)| a).collect())
}
