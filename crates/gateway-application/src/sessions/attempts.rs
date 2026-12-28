//! Task-local diagnostic references. No command, prompt, source body or lesson.
use super::{OwnerBinding, Revision, RunId, SessionError, SessionId, development::Outcome};
use gateway_domain::ContextScopeId;
use serde::{Deserialize, Serialize};

#[path = "recurrence.rs"]
pub mod recurrence;

pub const MAX_ATTEMPTS: usize = 256;

/// Canonical digest of a versioned, redacted reference supplied by the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct AttemptRef(String);

impl TryFrom<String> for AttemptRef {
    type Error = SessionError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() != 64
            || !value
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
            || value.bytes().all(|c| c == b'0')
        {
            return Err(SessionError::InvalidInput);
        }
        Ok(Self(value))
    }
}
impl AttemptRef {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The admitting host supplies the immutable worktree identity, independently of
/// checkout paths, and authenticates this exact binding on every operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairTask {
    pub scope: ContextScopeId,
    pub owner: OwnerBinding,
    pub worktree: AttemptRef,
    pub session: SessionId,
    pub run: RunId,
    pub repository: u64,
    pub issue: u64,
}

/// #526 supplies the attempt boundary and diagnostic references. The development
/// key addresses #480. The journal derives the outcome and revision from #480.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttemptEvidence {
    pub development_key: AttemptRef,
    pub hypothesis: AttemptRef,
    pub change: AttemptRef,
    pub counterevidence: AttemptRef,
    pub applicability: AttemptRef,
    pub check: AttemptRef,
    pub target: AttemptRef,
    pub failure_class: Option<AttemptRef>,
    pub evidence_revision: AttemptRef,
    pub transient: bool,
}

/// Trusted, local, nonblocking admission snapshot. Never accept one from a client.
/// A missing binding must fail closed. None signifies a revoked reference,
/// while temporary acquisition failure must return an error.
pub trait AttemptSource {
    fn authorize(&self, task: &RepairTask) -> Result<(), SessionError>;
    fn current(
        &self,
        task: &RepairTask,
        id: &AttemptRef,
    ) -> Result<Option<AttemptEvidence>, SessionError>;
}

/// Point-in-time readback only. Reopen the journal before each use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub task_digest: AttemptRef,
    pub id: AttemptRef,
    pub ordinal: u64,
    pub received_ms: i64,
    pub revision: Revision,
    pub head: String,
    pub result: Outcome,
    pub evidence: AttemptEvidence,
}

pub trait AttemptJournal {
    fn record_attempt(
        &self,
        task: &RepairTask,
        id: &AttemptRef,
        source: &dyn AttemptSource,
    ) -> Result<u64, SessionError>;
    fn diagnostics(
        &self,
        task: &RepairTask,
        source: &dyn AttemptSource,
    ) -> Result<Vec<Diagnostic>, SessionError>;
}
