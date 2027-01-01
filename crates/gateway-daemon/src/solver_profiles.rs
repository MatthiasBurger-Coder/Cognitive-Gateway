//! Operator configuration only. A profile never grants execution authority.
use crate::cognitive_store::{CognitiveStore, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const MAX_BYTES: usize = 65536;
const KIND: &str = "solver-profile/v1";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Automatic,
    Manual,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Pi,
    Codex,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Binding {
    Local {
        family: String,
        variant: String,
        quantization: String,
        runtime: String,
        artifact_sha256: Option<String>,
        memory_mib: u32,
    },
    CodexCli {
        provider: String,
        model: String,
        executable_sha256: String,
        secret_ref: u32,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    id: String,
    context_tokens: u32,
    binding: Binding,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: String,
    scope: String,
    expected_revision: u64,
    enabled: bool,
    default_mode: Mode,
    origins: Vec<Origin>,
    candidates: Vec<Candidate>,
    #[serde(default)]
    allow_external: bool,
    #[serde(default)]
    spend_micros: u64,
    #[serde(default)]
    fallback: bool,
    #[serde(default = "one")]
    attempts: u8,
    timeout_seconds: u16,
}
fn one() -> u8 {
    1
}
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && s.bytes().any(|b| b != b'0')
}
fn label(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        && ![
            "sk-",
            "ghp_",
            "github_pat_",
            "xox",
            "bearer",
            "token",
            "password",
            "secret",
            "api_key",
            "akia",
        ]
        .iter()
        .any(|p| s.contains(p))
}
pub fn template(scope: &str) -> serde_json::Value {
    serde_json::json!({
        "schema": KIND, "scope": scope, "expected_revision": 0, "enabled": false,
        "default_mode": "automatic", "origins": ["pi","codex"],
        "allow_external": false, "spend_micros": 0,
        "fallback": false, "attempts": 1, "timeout_seconds": 300,
        "candidates": [{
            "id": "local", "context_tokens": 10240,
            "binding": {
                "kind": "local", "family": "qwen3", "variant": "unset",
                "quantization": "unset", "runtime": "unset",
                "artifact_sha256": null, "memory_mib": 0
            }
        }]
    })
}

impl Profile {
    fn parse(raw: &[u8], scope: &str) -> Option<Self> {
        if raw.len() > MAX_BYTES {
            return None;
        }
        let mut p: Self = serde_json::from_slice(raw).ok()?;
        p.origins.sort_unstable();
        p.candidates.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if p.schema != KIND
            || p.scope != scope
            || p.origins.is_empty()
            || p.origins.windows(2).any(|w| w[0] == w[1])
            || !(1..=32).contains(&p.candidates.len())
            || p.candidates.windows(2).any(|w| w[0].id == w[1].id)
            || !(1..=300).contains(&p.timeout_seconds)
            || p.attempts != 1 + u8::from(p.fallback)
            || p.fallback && (p.default_mode == Mode::Manual || p.candidates.len() < 2)
            || !p.allow_external && p.spend_micros != 0
        {
            return None;
        }
        for c in &p.candidates {
            if !label(&c.id) || c.context_tokens == 0 {
                return None;
            }
            let valid = match &c.binding {
                Binding::Local {
                    family,
                    variant,
                    quantization,
                    runtime,
                    artifact_sha256,
                    memory_mib,
                } => {
                    [family, variant, quantization, runtime]
                        .into_iter()
                        .all(|s| label(s) && (!p.enabled || s != "unset"))
                        && artifact_sha256.as_deref().is_none_or(is_digest)
                        && (!p.enabled || (artifact_sha256.is_some() && *memory_mib > 0))
                }
                Binding::CodexCli {
                    provider,
                    model,
                    executable_sha256,
                    secret_ref,
                } => {
                    p.allow_external
                        && label(provider)
                        && label(model)
                        && is_digest(executable_sha256)
                        && *secret_ref > 0
                }
            };
            if !valid {
                return None;
            }
        }
        Some(p)
    }
    fn digest(&self) -> String {
        hash(&serde_json::to_vec(self).expect("profile JSON"))
    }
    fn redacted(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).expect("profile JSON");
        for c in value["candidates"].as_array_mut().expect("candidate array") {
            c["binding"]
                .as_object_mut()
                .expect("binding")
                .remove("secret_ref");
        }
        value
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Journal {
    revisions: Vec<Profile>,
    revoked: BTreeSet<u64>,
    rejections: Vec<Rejection>,
}
#[derive(Serialize, Deserialize)]
struct Rejection {
    current_revision: u64,
    submitted_sha256: String,
    reason: String,
}

pub enum Operation<'a> {
    Inspect,
    History,
    Validate(&'a [u8]),
    Activate(&'a [u8]),
    Revoke(u64),
}
#[derive(Serialize)]
pub struct Outcome {
    pub accepted: bool,
    pub result: serde_json::Value,
}
impl Outcome {
    fn new(accepted: bool, result: serde_json::Value) -> Self {
        Self { accepted, result }
    }
}
impl Journal {
    fn inspect(&self) -> serde_json::Value {
        let revision = self.revisions.len() as u64;
        let Some(p) = self.revisions.last() else {
            return serde_json::json!({"revision":0,"state":"legacy"});
        };
        let state = if self.revoked.contains(&revision) {
            "revoked"
        } else if p.enabled {
            "configured"
        } else {
            "legacy"
        };
        serde_json::json!({"revision":revision,"digest":p.digest(),"state":state,"profile":p.redacted()})
    }
    fn apply(&mut self, scope: &str, op: Operation<'_>) -> Outcome {
        let current = self.revisions.len() as u64;
        match op {
            Operation::Inspect => {}
            Operation::History => {
                let revisions: Vec<_> = self
                    .revisions
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let revision = i as u64 + 1;
                        serde_json::json!({
                            "revision": revision, "digest": p.digest(),
                            "revoked": self.revoked.contains(&revision), "profile": p.redacted()
                        })
                    })
                    .collect();
                return Outcome::new(
                    true,
                    serde_json::json!({"revisions":revisions,"rejections":self.rejections}),
                );
            }
            Operation::Revoke(revision) => {
                if revision == 0 || revision > current {
                    return Outcome::new(false, serde_json::json!({"reason":"unknown_revision"}));
                }
                self.revoked.insert(revision);
            }
            Operation::Activate(raw) | Operation::Validate(raw) => {
                let reason = match Profile::parse(raw, scope) {
                    Some(p) if p.expected_revision == current => {
                        if matches!(op, Operation::Validate(_)) {
                            return Outcome::new(
                                true,
                                serde_json::json!({"digest":p.digest(),"profile":p.redacted()}),
                            );
                        }
                        self.revisions.push(p);
                        return Outcome::new(true, self.inspect());
                    }
                    Some(_) => "stale_revision",
                    None => "invalid_profile",
                };
                let rejected = Rejection {
                    current_revision: current,
                    submitted_sha256: hash(raw),
                    reason: reason.into(),
                };
                let result = serde_json::to_value(&rejected).expect("rejection");
                if matches!(op, Operation::Activate(_)) {
                    if self.rejections.len() >= 256 {
                        self.rejections.remove(0);
                    }
                    self.rejections.push(rejected);
                }
                return Outcome::new(false, result);
            }
        }
        Outcome::new(true, self.inspect())
    }
}

/// Return rejected mutations as data so their audit entry commits with the scoped lock.
pub fn manage(store: &CognitiveStore, op: Operation<'_>) -> Result<Outcome, StoreError> {
    store.transact(KIND, &Journal::default(), |j| {
        Ok(j.apply(store.scope().as_str(), op))
    })
}

/// Host-supplied policy ceilings. No field here can broaden the operator profile.
pub struct Limits {
    pub origin: Origin,
    pub candidates: BTreeSet<String>,
    pub allow_external: bool,
    pub spend_micros: u64,
    pub attempts: u8,
    pub timeout_seconds: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Denial {
    Revoked,
    Origin,
    Budget,
    Candidate,
    Superseded,
}

/// A frozen configuration for CG-26. Candidate order carries no preference.
#[derive(Debug)]
pub struct Snapshot {
    pub revision: u64,
    pub digest: String,
    pub candidates: BTreeSet<String>,
    pub manual_required: bool,
    pub spend_micros: u64,
    pub attempts: u8,
    pub timeout_seconds: u16,
}

impl Journal {
    fn narrow(&self, limits: &Limits, deterministic: bool) -> Result<Option<Snapshot>, Denial> {
        let Some(p) = self.revisions.last() else {
            return Ok(None);
        };
        let revision = self.revisions.len() as u64;
        if self.revoked.contains(&revision) {
            return Err(Denial::Revoked);
        }
        if !p.enabled {
            return Ok(None);
        }
        if !p.origins.contains(&limits.origin) {
            return Err(Denial::Origin);
        }
        if limits.attempts == 0 || limits.timeout_seconds == 0 {
            return Err(Denial::Budget);
        }
        let external = p.allow_external && limits.allow_external;
        let candidates: BTreeSet<_> = p
            .candidates
            .iter()
            .filter(|c| limits.candidates.contains(&c.id))
            .filter(|c| external || matches!(c.binding, Binding::Local { .. }))
            .map(|c| c.id.clone())
            .collect();
        if candidates.is_empty() && !deterministic {
            return Err(Denial::Candidate);
        }
        let attempts = if candidates.len() == 1 {
            1
        } else {
            p.attempts.min(limits.attempts)
        };
        Ok(Some(Snapshot {
            revision,
            digest: p.digest(),
            candidates,
            manual_required: p.default_mode == Mode::Manual,
            spend_micros: if external {
                p.spend_micros.min(limits.spend_micros)
            } else {
                0
            },
            attempts,
            timeout_seconds: p.timeout_seconds.min(limits.timeout_seconds),
        }))
    }
}

/// None means legacy behavior. A denial must never trigger implicit fallback.
/// Pass the prior snapshot for a fresh read before release. This check alone
/// cannot authorize execution or replace a session fence.
pub fn snapshot(
    store: &CognitiveStore,
    limits: &Limits,
    prior: Option<&Snapshot>,
) -> Result<Result<Option<Snapshot>, Denial>, StoreError> {
    read_snapshot(store, limits, prior, false)
}

pub(crate) fn read_snapshot(
    store: &CognitiveStore,
    limits: &Limits,
    prior: Option<&Snapshot>,
    deterministic: bool,
) -> Result<Result<Option<Snapshot>, Denial>, StoreError> {
    store.transact(KIND, &Journal::default(), |j| {
        if j.revisions
            .last()
            .is_some_and(|p| p.scope != store.scope().as_str())
        {
            return Err(StoreError::InvalidJournal);
        }
        let mut next = j.narrow(limits, deterministic);
        if let Some(old) = prior {
            if j.revoked.contains(&old.revision) {
                return Ok(Err(Denial::Revoked));
            }
            if let Ok(ref mut value) = next {
                let Some(new) = value else {
                    return Ok(Err(Denial::Superseded));
                };
                if new.revision != old.revision || new.digest != old.digest {
                    return Ok(Err(Denial::Superseded));
                }
                new.candidates.retain(|id| old.candidates.contains(id));
                if new.candidates.is_empty() && !deterministic {
                    return Ok(Err(Denial::Candidate));
                }
                new.attempts = if new.candidates.len() == 1 {
                    1
                } else {
                    new.attempts.min(old.attempts)
                };
                new.timeout_seconds = new.timeout_seconds.min(old.timeout_seconds);
                new.spend_micros = new.spend_micros.min(old.spend_micros);
            }
        }
        Ok(next)
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn check_release(
    tx: &mut postgres::Transaction<'_>,
    scope: &str,
    attempt: &crate::session_store::solver::Attempt,
) -> Result<(), gateway_application::sessions::SessionError> {
    use gateway_application::sessions::SessionError;
    use gateway_domain::context_content_digest;
    let trace = attempt
        .trace
        .as_ref()
        .ok_or(SessionError::AuthorityDenied)?;
    let row = tx
        .query_opt(
            "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
            &[&scope, &KIND],
        )
        .map_err(|_| SessionError::StorageUnavailable)?
        .ok_or(SessionError::AuthorityDenied)?;
    let journal: Journal = serde_json::from_str(crate::cognitive_store::verified_payload(&row)?.0)
        .map_err(|_| SessionError::StorageUnavailable)?;
    let profile = journal
        .revisions
        .last()
        .ok_or(SessionError::AuthorityDenied)?;
    if !profile.enabled
        || profile.scope != scope
        || profile.digest() != trace.profile.as_str()
        || trace.qualification.is_none()
        || journal.revoked.contains(&(journal.revisions.len() as u64))
        || !profile
            .candidates
            .iter()
            .any(|c| context_content_digest(c.id.as_bytes()) == attempt.candidate)
    {
        return Err(SessionError::AuthorityDenied);
    }
    Ok(())
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod cli;
pub mod host;
#[cfg(target_os = "linux")]
pub mod patch;
#[cfg(target_os = "linux")]
pub mod qwen;
