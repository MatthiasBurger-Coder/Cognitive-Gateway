//! Independent development evidence. No client command accepts these facts.
use super::{OwnerBinding, Revision, RunId, SessionError, SessionId, SessionState};
use gateway_domain::ContextScopeId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, SessionError>;

/// Supplied only by the admitting host, including the expected CI attempt.
/// The three distinct job names are ordered test, architecture, aggregate CI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub owner: OwnerBinding,
    pub scope: ContextScopeId,
    pub session: SessionId,
    pub run: RunId,
    pub revision: Revision,
    pub policy: String,
    pub reader_account: u64,
    pub verifier_app: u64,
    pub check_suite: u64,
    pub repository: u64,
    pub issue: u64,
    pub pull: u64,
    pub base: String,
    pub head: String,
    pub tree: String,
    pub merge: String,
    pub paths: BTreeSet<String>,
    pub workflow: u64,
    pub workflow_path: String,
    pub workflow_blob: String,
    pub ci_run: u64,
    pub attempt: u64,
    pub jobs: [String; 3],
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && s.bytes().any(|b| b != b'0')
}

impl Assignment {
    pub fn validate(&self) -> Result<()> {
        if [
            self.reader_account,
            self.verifier_app,
            self.check_suite,
            self.repository,
            self.issue,
            self.pull,
            self.workflow,
            self.ci_run,
            self.attempt,
        ]
        .contains(&0)
            || self.issue == self.pull
            || self.head == self.base
            || !hex(&self.policy, 64)
            || !hex(&self.workflow_blob, 40)
            || self
                .workflow_path
                .strip_prefix(".github/workflows/")
                .is_none_or(|name| {
                    name.len() > 128
                        || !name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
                        || !(name.ends_with(".yml") || name.ends_with(".yaml"))
                })
            || self
                .paths
                .iter()
                .any(|p| p.starts_with(".github/workflows/"))
            || [&self.head, &self.base, &self.tree, &self.merge]
                .iter()
                .any(|s| !hex(s, 40))
            || self.paths.is_empty()
            || self.paths.len() > 512
            || self.paths.iter().any(|p| {
                p.len() > 1024
                    || p.contains('\\')
                    || p.chars().any(char::is_control)
                    || p.split('/').any(|part| matches!(part, "" | "." | ".."))
            })
            || self.jobs.iter().collect::<BTreeSet<_>>().len() != 3
            || self
                .jobs
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control))
        {
            return Err(SessionError::InvalidInput);
        }
        Ok(())
    }

    pub fn key(&self) -> Result<String> {
        // Changing the expected tuple under an existing attempt is a dispute.
        let bytes = serde_json::to_vec(&(
            &self.scope,
            &self.owner,
            &self.session,
            &self.run,
            self.ci_run,
            self.attempt,
        ))
        .map_err(super::invalid_input)?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Verified,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    pub ids: [u64; 3],
    pub results: [Outcome; 3],
    pub workflow: Outcome,
}

impl Checks {
    pub fn outcome(&self) -> Outcome {
        std::iter::once(self.workflow)
            .chain(self.results)
            .find(|value| *value != Outcome::Verified)
            .unwrap_or(Outcome::Verified)
    }

    fn valid(&self) -> bool {
        !self.ids.contains(&0) && self.ids.iter().collect::<BTreeSet<_>>().len() == 3
    }
}

/// Authenticate the reader and the check producer independently. Compare every
/// Git, repository, PR and workflow identity with current independent facts.
pub trait ChangeVerifier {
    fn observe(&self, assignment: &Assignment) -> Result<Checks>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    key: String,
    assignment: Assignment,
    checks: Option<Checks>,
    outcome: Outcome,
}

impl Receipt {
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn assignment(&self) -> &Assignment {
        &self.assignment
    }
    pub fn outcome(&self) -> Outcome {
        self.outcome
    }
    pub fn checks(&self) -> Option<&Checks> {
        self.checks.as_ref()
    }

    pub fn validate(&self, state: SessionState) -> Result<()> {
        self.assignment.validate()?;
        let expected = match (state, &self.checks) {
            (SessionState::Failed, None) => Outcome::Failed,
            (SessionState::Cancelled, None) => Outcome::Cancelled,
            (SessionState::Completed, Some(c)) if c.valid() => c.outcome(),
            _ => return Err(SessionError::InvalidState),
        };
        if self.key != self.assignment.key()? || self.outcome != expected {
            return Err(SessionError::InvalidInput);
        }
        Ok(())
    }
}

/// Only a terminal session may be linked. Stopped tasks retain their own
/// diagnostic even if no remote checks were dispatched.
pub fn assess(
    task: &Assignment,
    state: SessionState,
    source: &impl ChangeVerifier,
) -> Result<Receipt> {
    task.validate()?;
    let (checks, outcome) = match state {
        SessionState::Failed => (None, Outcome::Failed),
        SessionState::Cancelled => (None, Outcome::Cancelled),
        SessionState::Completed => {
            let first = source.observe(task)?;
            if first != source.observe(task)? {
                return Err(SessionError::StaleRevision);
            }
            let outcome = first.outcome();
            (Some(first), outcome)
        }
        _ => return Err(SessionError::InvalidState),
    };
    let receipt = Receipt {
        key: task.key()?,
        assignment: task.clone(),
        checks,
        outcome,
    };
    receipt.validate(state)?;
    Ok(receipt)
}
