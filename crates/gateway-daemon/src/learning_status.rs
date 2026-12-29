//! One operator-selected development attempt. No journal creation, revalidation,
//! notification delivery or user-controlled strings in the projected diagnostics.
use super::{Assignment, Entry, Outcome, Progress, SessionState, verified_payload};
use crate::{DatabaseError, database::Database, postgres_memory};
use gateway_application::memory::{CurationDecision, MemoryAction};
use gateway_domain::memory::{CurationState, MemoryEntry};
use postgres::{IsolationLevel, Transaction};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy)]
enum Problem {
    Store,
    Schema,
    Incomplete,
    Disputed,
}

impl From<DatabaseError> for Problem {
    fn from(error: DatabaseError) -> Self {
        match error {
            DatabaseError::Schema => Self::Schema,
            _ => Self::Store,
        }
    }
}

impl From<postgres::Error> for Problem {
    fn from(_: postgres::Error) -> Self {
        Self::Store
    }
}

type Result<T> = std::result::Result<T, Problem>;

fn journal<T: DeserializeOwned>(
    tx: &mut Transaction<'_>,
    scope: &str,
    kind: &str,
) -> Result<Option<T>> {
    let row = tx.query_opt(
        "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
        &[&scope, &kind],
    )?;
    row.map(|row| {
        let (payload, _) = verified_payload(&row).map_err(|_| Problem::Incomplete)?;
        serde_json::from_str(payload).map_err(|_| Problem::Incomplete)
    })
    .transpose()
}

fn captured(
    tx: &mut Transaction<'_>,
    task: &Assignment,
    snapshot: &str,
    digest: &str,
    observed: Option<i64>,
) -> Result<Option<MemoryEntry>> {
    let id = format!("experience-{}", task.run.as_str());
    let params: &[&(dyn postgres::types::ToSql + Sync)] = &[&task.scope.as_str(), &id];
    let row = tx.query_opt(
        &format!("{} WHERE scope=$1 AND id=$2", postgres_memory::SELECT),
        params,
    )?;
    let first = tx.query_opt(
        "SELECT decision_json FROM cg_memory_decisions WHERE scope=$1 AND id=$2 AND output_revision=1",
        params,
    )?;
    let (row, first) = match (row, first) {
        (None, None) => return Ok(None),
        (Some(row), Some(first)) => (row, first),
        _ => return Err(Problem::Incomplete),
    };
    let entry = postgres_memory::decode(row).map_err(|_| Problem::Incomplete)?;
    let record = &entry.record;
    let admission: CurationDecision =
        serde_json::from_str(first.get(0)).map_err(|_| Problem::Incomplete)?;
    if record.source_snapshot.as_str() != snapshot
        || record.source_digest.as_str() != digest
        || Some(record.observed_at.seconds()) != observed
        || admission.action != MemoryAction::Admit
        || admission.output_revision != 1
        || admission.scope != task.scope
        || admission.id != record.id
        || admission.input_snapshot != record.source_snapshot
        || admission.decided_at != record.created_at
    {
        return Err(Problem::Disputed);
    }
    Ok(Some(entry))
}

fn read(
    database: &str,
    task: &Assignment,
    retention: Option<u32>,
    window: Option<u64>,
    now: i64,
) -> Result<Value> {
    let key = task.key().map_err(|_| Problem::Incomplete)?;
    let scope = task.scope.as_str();
    let snapshot = format!("development-v1-{key}");
    let mut client = Database::parse(database)?.get()?;
    let mut tx = client
        .build_transaction()
        .read_only(true)
        .isolation_level(IsolationLevel::RepeatableRead)
        .start()?;
    let can_write: bool = tx.query_one(
        "SELECT NOT pg_is_in_recovery() AND current_setting('default_transaction_read_only') = 'off'
         AND has_table_privilege('cg_memory_entries','INSERT')
         AND has_table_privilege('cg_memory_entries','UPDATE')
         AND has_table_privilege('cg_memory_decisions','INSERT')
         AND has_table_privilege('cg_cognitive_journals','INSERT')
         AND has_table_privilege('cg_cognitive_journals','UPDATE')", &[],
    )?.get(0);
    let feedback = crate::local_sessions::feedback::status(&mut tx, &task.owner, scope, now)
        .map_err(|_| Problem::Incomplete)?;
    let entry: Option<Entry> = journal(&mut tx, scope, &snapshot)?;
    let progress: Option<Progress> =
        journal(&mut tx, scope, &format!("capture-progress-v1-{key}"))?;
    let mut memory = None;
    let mut verified = false;
    let mut observed = None;
    if let Some(entry) = &entry {
        let receipt = entry.receipt.as_ref().ok_or(Problem::Incomplete)?;
        if entry.quarantined || receipt.assignment() != task {
            return Err(Problem::Disputed);
        }
        let state = match (receipt.checks(), receipt.outcome()) {
            (None, Outcome::Failed) => SessionState::Failed,
            (None, Outcome::Cancelled) => SessionState::Cancelled,
            _ => SessionState::Completed,
        };
        receipt.validate(state).map_err(|_| Problem::Incomplete)?;
        if let Some(link) = receipt.repair() {
            let failed: Entry = journal(
                &mut tx,
                scope,
                &format!("development-v1-{}", link.failed_receipt),
            )?
            .ok_or(Problem::Incomplete)?;
            if failed.quarantined
                || failed.observed_at.is_none()
                || !link.matches(task, failed.receipt.as_ref().ok_or(Problem::Incomplete)?)
            {
                return Err(Problem::Disputed);
            }
        }
        verified = receipt.outcome() == Outcome::Verified;
        observed = entry.observed_at;
        if verified {
            let bytes = serde_json::to_vec(receipt).map_err(|_| Problem::Incomplete)?;
            memory = captured(
                &mut tx,
                task,
                &snapshot,
                &format!("{:x}", Sha256::digest(bytes)),
                observed,
            )?;
        }
    }
    tx.commit()?;
    let ack = progress.as_ref().is_some_and(|p| p.acknowledged);
    if (!verified && progress.is_some()) || (ack && memory.is_none()) {
        return Err(Problem::Incomplete);
    }
    let pending = memory
        .as_ref()
        .is_some_and(|m| m.state == CurationState::Pending);
    let age = observed
        .and_then(|t| now.checked_sub(t))
        .and_then(|v| u64::try_from(v).ok());
    let expired = age
        .zip(retention)
        .is_some_and(|(age, ttl)| age >= u64::from(ttl));
    let stalled = can_write
        && retention.is_some()
        && verified
        && memory.is_none()
        && age
            .zip(window)
            .is_some_and(|(elapsed, limit)| limit > 0 && elapsed >= limit);
    let (status, action) = if retention.is_none() {
        ("capture_disabled", "Restore capture_admission to resume")
    } else if !can_write {
        (
            "writes_denied",
            "Check runtime grants and primary connection",
        )
    } else if entry.is_none() {
        ("idle", "No recorded completion for this assignment")
    } else if !verified {
        ("zero_eligible", "Inspect failed or cancelled verification")
    } else if age.is_none() {
        ("unknown", "Check observation time and clock")
    } else if memory.is_some() && !ack {
        (
            "acknowledgement_unconfirmed",
            "Check the admission and replay once if still current",
        )
    } else if pending {
        ("pending_review", "Request independent curation")
    } else if memory.is_some() {
        ("reviewed", "Recheck eligibility before reuse")
    } else if window.is_none_or(|v| v == 0) {
        ("unknown", "Supply a positive window in seconds")
    } else if expired {
        (
            "capture_expired",
            "Investigate the missed handoff without extending retention",
        )
    } else if stalled {
        (
            "capture_stalled",
            "Check consumer and replay the same verifier profile once",
        )
    } else if progress.as_ref().is_some_and(|p| p.failures > 0) {
        ("capture_failed", "Check admission and store before retry")
    } else {
        ("awaiting_capture", "Check again at the window boundary")
    };
    Ok(json!({
        "repair":entry.as_ref().and_then(|e|e.receipt.as_ref()?.repair()),
        "status":status,"action":action,"window_seconds":window,"feedback":feedback,
        "alert":stalled.then(|| json!({"stage":"capture","id":format!("capture-{key}")})),
        "reference":entry.as_ref().map(|_| snapshot),
        "last_verified_revision":verified.then_some(&task.revision),
        "observed_at":observed,
        "last_progress":memory.as_ref().map(|m| m.record.created_at.seconds()).or(observed),
        "curation":memory.as_ref().map(|m| format!("{:?}",m.state)),
        "memory_revision":memory.as_ref().map(|m| m.revision),
        "counts":{"completions":u8::from(entry.is_some()),"verified":u8::from(verified),
            "captured":u8::from(memory.is_some()),"pending":u8::from(pending),
            "reviewed":u8::from(memory.is_some() && !pending),
            "capture_failures":progress.map(|p|p.failures)}
    }))
}

pub(crate) fn learning_status(
    database: &str,
    task: &Assignment,
    retention: Option<u32>,
    window: Option<u64>,
    now: i64,
) -> Value {
    read(database, task, retention, window, now).unwrap_or_else(|problem| {
        let (status, action) = match problem {
            Problem::Schema => ("wrong_schema", "Check schema version and runtime role"),
            Problem::Store => ("store_unavailable", "Check database reachability and trust"),
            Problem::Incomplete => ("unknown", "Check journal and memory telemetry"),
            Problem::Disputed => ("disputed", "Reconcile source and capture before retry"),
        };
        json!({"status":status,"action":action,"counts":null,"alert":null})
    })
}
