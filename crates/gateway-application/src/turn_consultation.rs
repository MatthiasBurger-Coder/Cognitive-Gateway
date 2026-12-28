//! Consultation v1. One owner per live client session. No tool or effect grants.
use crate::{
    edit_consultation::{Continuation, Outcome, Project, check_limits, evaluate, resolve},
    execution::Clock,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Instant};

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    Pi,
    Codex,
}

/// Supplied by host admission. Session scope has no project identifiers.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum Scope {
    Session,
    Project {
        workspace: String,
        project: String,
        issue: Option<String>,
        revision: String,
        targets: Vec<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Binding {
    pub client: Client,
    pub session: String,
    pub turn: String,
    pub scope: Scope,
    pub policy: String,
}

#[derive(Clone, Copy)]
pub enum Event {
    Human,
    Inspection,
    Continuation,
}

/// No Debug or Serialize. The transport must keep the original input private.
pub struct Submission<'a> {
    pub event: Event,
    pub turn: &'a str,
    pub original: &'a str,
    pub scope: &'a Scope,
    pub policy: &'a str,
    pub project: Project,
    pub enabled: bool,
    pub admitted: bool,
}

/// The admitting adapter owns authorization, provenance, redaction and freshness.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Eligibility {
    CurrentFact,
    ValidatedLesson,
    SessionFact,
    Withheld,
}

pub struct Candidate {
    pub binding: Binding,
    pub eligibility: Eligibility,
    pub id: String,
    pub excerpt: String,
}

pub enum Read {
    Hits(Vec<Candidate>),
    NoMatch(Binding),
    Stale,
    Denied,
    DispatchFailed,
    OptionalUnavailable,
}

pub trait TurnPort {
    /// Never read a project store for Scope::Session.
    fn inspect(&mut self, binding: &Binding) -> Read;
    /// Recheck current admission and evidence, then stage the exact envelope.
    /// No solver starts here. Discard staged data unless the owner returns Ready.
    fn stage(&mut self, binding: &Binding, original: &str, context: &str, warning: bool) -> bool;
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Receipt {
    pub version: u8,
    pub binding: Binding,
    pub status: &'static str,
    pub evidence: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", content = "detail", rename_all = "snake_case")]
pub enum Decision {
    Ready(Box<Receipt>),
    Retry,
    Excluded(&'static str),
    Stopped(&'static str),
}

/// Keep the owner for the lifetime of the transport session. Never evict
/// live identities or persist prompts. A restart needs a new session identity.
pub struct Turns {
    client: Client,
    session: String,
    seen: BTreeMap<String, ([u8; 32], Instant)>,
}

fn valid(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

impl Scope {
    fn valid(&self, project: Project) -> bool {
        match self {
            Self::Session => project == Project::Other,
            Self::Project {
                workspace,
                project,
                issue,
                revision,
                targets,
            } => {
                valid(workspace)
                    && valid(project)
                    && valid(revision)
                    && issue.as_deref().is_none_or(valid)
                    && targets.len() <= 512
                    && targets.iter().all(|t| valid(t))
            }
        }
    }
}

impl Turns {
    pub fn new(client: Client, session: String) -> Self {
        Self {
            client,
            session,
            seen: BTreeMap::new(),
        }
    }

    pub fn consult(
        &mut self,
        request: Submission<'_>,
        clock: &impl Clock,
        port: &mut impl TurnPort,
    ) -> Decision {
        let start = clock.monotonic();
        match request.event {
            Event::Inspection => return Decision::Excluded("inspection"),
            Event::Continuation => return Decision::Excluded("continuation"),
            Event::Human => {}
        }
        let mode = match resolve(request.project, request.enabled) {
            Ok(Some(mode)) => mode,
            Ok(None) => return Decision::Excluded("opted_out"),
            Err(reason) => return Decision::Stopped(reason),
        };
        if !request.admitted {
            return Decision::Stopped("denied");
        }
        let start = self
            .seen
            .get(request.turn)
            .map_or(start, |(_, first)| *first);
        let elapsed = || elapsed_ms(start, clock.monotonic());
        if let Err(reason) = check_limits(request.original.len(), 0, elapsed()) {
            return Decision::Stopped(reason);
        }
        if !valid(&self.session)
            || !valid(request.turn)
            || !valid(request.policy)
            || !request.scope.valid(request.project)
            || request.original.trim().is_empty()
        {
            return Decision::Stopped("invalid");
        }
        let check =
            |outcome, bytes| evaluate(mode, outcome, request.original.len(), bytes, elapsed());
        let binding = Binding {
            client: self.client,
            session: self.session.clone(),
            turn: request.turn.into(),
            scope: request.scope.clone(),
            policy: request.policy.into(),
        };
        let Ok(bytes) = serde_json::to_vec(&(&binding, mode)) else {
            return Decision::Stopped("invalid");
        };
        let fingerprint: [u8; 32] = Sha256::new()
            .chain_update(bytes)
            .chain_update(request.original.as_bytes())
            .finalize()
            .into();
        if let Some((previous, _)) = self.seen.get(request.turn) {
            return if previous == &fingerprint {
                Decision::Retry
            } else {
                Decision::Stopped("conflicting_retry")
            };
        }
        if self.seen.len() >= 4096 {
            return Decision::Stopped("session_limit");
        }
        self.seen.insert(request.turn.into(), (fingerprint, start));
        let (outcome, context, evidence) = match project(&binding, port.inspect(&binding)) {
            Ok(value) => value,
            Err(reason) => return Decision::Stopped(reason),
        };
        let continuation = match check(outcome, context.len()) {
            Ok(value) => value,
            Err(reason) => return Decision::Stopped(reason),
        };
        if !port.stage(
            &binding,
            request.original,
            &context,
            continuation == Continuation::Unassisted,
        ) {
            return Decision::Stopped("missing_delivery");
        }
        if let Err(reason) = check(outcome, context.len()) {
            return Decision::Stopped(reason);
        }
        Decision::Ready(Box::new(Receipt {
            version: 1,
            binding,
            evidence,
            status: match continuation {
                Continuation::Assisted => "hit",
                Continuation::NoMatch => "no_match",
                Continuation::Unassisted => "optional_unavailable",
            },
        }))
    }
}

fn elapsed_ms(start: Instant, now: Instant) -> u64 {
    now.checked_duration_since(start)
        .and_then(|d| d.as_nanos().div_ceil(1_000_000).try_into().ok())
        .unwrap_or(u64::MAX)
}

fn project(binding: &Binding, read: Read) -> Result<(Outcome, String, Vec<String>), &'static str> {
    let empty = |outcome| Ok((outcome, String::new(), vec![]));
    let candidates = match read {
        Read::NoMatch(scope) if scope == *binding => return empty(Outcome::ValidatedNoMatch),
        Read::NoMatch(_) | Read::Stale => return empty(Outcome::Stale),
        Read::Denied => return empty(Outcome::Denied),
        Read::DispatchFailed => return empty(Outcome::DispatchFailed),
        Read::OptionalUnavailable => return empty(Outcome::OptionalUnavailable),
        Read::Hits(items) if items.len() <= 64 => items,
        Read::Hits(_) => return empty(Outcome::Invalid),
    };
    let mut ids = Vec::new();
    let mut facts = Vec::new();
    for candidate in candidates {
        let allowed = match binding.scope {
            Scope::Session => candidate.eligibility == Eligibility::SessionFact,
            Scope::Project { .. } => matches!(
                candidate.eligibility,
                Eligibility::CurrentFact | Eligibility::ValidatedLesson
            ),
        };
        if candidate.binding != *binding || !allowed {
            continue;
        }
        if !valid(&candidate.id)
            || candidate.excerpt.trim().is_empty()
            || ids.contains(&candidate.id)
        {
            return empty(Outcome::Invalid);
        }
        check_limits(0, candidate.excerpt.len(), 0)?;
        ids.push(candidate.id.clone());
        facts.push((candidate.id, candidate.excerpt));
    }
    if facts.is_empty() {
        return empty(Outcome::Stale);
    }
    let Ok(context) = serde_json::to_string(&serde_json::json!({"version":1,"advisory": facts}))
    else {
        return empty(Outcome::Invalid);
    };
    Ok((Outcome::DeliveredHit, context, ids))
}

#[cfg(test)]
mod tests;
