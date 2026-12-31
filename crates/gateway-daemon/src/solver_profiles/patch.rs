//! Bounded Linux workspace edits. Only the session owner holds a writable
//! checkout. A solver receives an approved projection and returns data.
use crate::{
    development::Checkout,
    session_store::{
        PostgresSessionStore,
        solver::{Effect, Outcome, Work},
    },
};
use gateway_application::{
    cognitive_routing::{RouteAttemptOutcome, RouteAttemptReport},
    sessions::{SessionError, SessionJournalPort, development},
};
use gateway_domain::{ContentDigest, context_content_digest};
use rustix::fs::{Mode, OFlags, openat};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, Write},
    os::unix::fs::MetadataExt,
};

type Result<T> = std::result::Result<T, SessionError>;
const INVALID: SessionError = SessionError::InvalidInput;
const STALE: SessionError = SessionError::StaleRevision;
const UNKNOWN: SessionError = SessionError::OutcomeUnknown;
const MAX: u64 = 262144;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    before: ContentDigest,
    after: ContentDigest,
    content: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    schema: String,
    binding: ContentDigest,
    base: String,
    edits: Vec<Edit>,
}

/// The host supplies the exact source inventory and challenge. No paths or
/// ownership claims from model output can enlarge this scope.
pub struct Challenge {
    pub base: String,
    pub allowed: BTreeMap<String, ContentDigest>,
    pub binding: ContentDigest,
}
fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('/').all(|segment| {
            !matches!(segment, "" | "." | "..")
                && !segment.eq_ignore_ascii_case(".git")
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}
impl Challenge {
    pub fn new(
        work: &Work<'_>,
        base: String,
        ordinal: u8,
        request: &ContentDigest,
        allowed: BTreeMap<String, ContentDigest>,
    ) -> Result<Self> {
        if !matches!(base.len(), 40 | 64)
            || !base
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || &context_content_digest(base.as_bytes()) != work.base
            || !(1..=2).contains(&ordinal)
            || !(1..=16).contains(&allowed.len())
            || allowed.keys().any(|p| !valid_path(p))
        {
            return Err(INVALID);
        }
        let cp = &work.session.checkpoint;
        let binding = context_content_digest(
            &serde_json::to_vec(&(
                "patch/v1",
                cp.goal.scope(),
                &cp.owner,
                &cp.snapshot.session,
                &cp.snapshot.run,
                cp.snapshot.revision,
                work.session.fence.value(),
                work.step.as_str(),
                &base,
                ordinal,
                request,
                &allowed,
            ))
            .map_err(|_| INVALID)?,
        );
        Ok(Self {
            base,
            allowed,
            binding,
        })
    }
    pub fn parse(&self, raw: &[u8]) -> Result<Patch> {
        if raw.len() > MAX as usize {
            return Err(SessionError::LimitExceeded);
        }
        let mut patch: Patch = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        if patch.schema != "patch/v1"
            || patch.binding != self.binding
            || patch.base != self.base
            || patch.edits.len() != self.allowed.len()
        {
            return Err(INVALID);
        }
        patch.edits.sort_by(|a, b| a.path.cmp(&b.path));
        for (edit, (path, before)) in patch.edits.iter().zip(&self.allowed) {
            if edit.path != *path
                || edit.before != *before
                || edit.before == edit.after
                || edit.content.contains('\0')
                || edit.after != context_content_digest(edit.content.as_bytes())
            {
                return Err(INVALID);
            }
        }
        Ok(patch)
    }
}

impl Patch {
    pub fn digest(&self) -> ContentDigest {
        context_content_digest(&serde_json::to_vec(self).expect("patch"))
    }
}

/// Must retain the exclusive workspace claim through write and readback.
/// Validate CG-09, current consent, profile, resource claim and task policy.
pub trait ReleaseAuthority {
    fn validate(&self, work: &Work<'_>, proposal: &ContentDigest) -> Result<()>;
}

fn checked_file(root: &File, path: &str, write: bool) -> Result<File> {
    let mut parent = root.try_clone().map_err(|_| STALE)?;
    let mut parts = path.split('/').peekable();
    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            parent = openat(
                &parent,
                part,
                flags | OFlags::DIRECTORY | OFlags::RDONLY,
                Mode::empty(),
            )
            .map_err(|_| STALE)?
            .into();
        } else {
            let mode = if write { OFlags::RDWR } else { OFlags::RDONLY };
            let file: File = openat(&parent, part, flags | mode, Mode::empty())
                .map_err(|_| STALE)?
                .into();
            let m = file.metadata().map_err(|_| STALE)?;
            if !m.is_file() || m.nlink() != 1 || m.len() > MAX || m.mode() & 0o6000 != 0 {
                return Err(STALE);
            }
            return Ok(file);
        }
    }
    Err(INVALID)
}
fn digest(file: &mut File) -> Result<ContentDigest> {
    let mut data = Vec::new();
    file.rewind().map_err(|_| STALE)?;
    file.take(MAX + 1)
        .read_to_end(&mut data)
        .map_err(|_| STALE)?;
    if data.len() > MAX as usize {
        return Err(STALE);
    }
    Ok(context_content_digest(&data))
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Readback {
    pub proposal: ContentDigest,
    pub base: String,
    pub paths: BTreeMap<String, ContentDigest>,
    pub observation: ContentDigest,
}
pub struct Release<'a> {
    pub work: Work<'a>,
    pub store: &'a PostgresSessionStore,
    pub checkout: &'a Checkout,
    pub authority: &'a dyn ReleaseAuthority,
    pub allowed: BTreeMap<String, ContentDigest>,
}
impl Release<'_> {
    fn current(&self, patch: &Patch) -> Result<()> {
        let cp = &self.work.session.checkpoint;
        let current = self.store.load(&cp.owner, &cp.snapshot.session)?;
        if self.work.session.fence != current.fence
            || current.checkpoint.snapshot != cp.snapshot
            || self.checkout.read(&["rev-parse", "HEAD"])? != format!("{}\n", patch.base).as_bytes()
            || self.checkout.read(&["rev-parse", "--show-prefix"])? != b"\n"
        {
            return Err(STALE);
        }
        self.authority.validate(&self.work, &patch.digest())
    }

    pub fn apply(&self, raw: &[u8], report: &RouteAttemptReport) -> Result<Readback> {
        let history = self
            .store
            .solver_history(&self.work)?
            .ok_or(SessionError::Unavailable)?;
        match history.effect {
            Some(Effect::ReadBack(..)) => return Err(SessionError::Duplicate),
            Some(_) => return Err(UNKNOWN),
            None => {}
        }
        let last = history.attempts.last().ok_or(SessionError::InvalidState)?;
        let root = self.checkout.root.canonicalize().map_err(|_| STALE)?;
        let worktree = context_content_digest(root.to_str().ok_or(INVALID)?.as_bytes());
        if last.outcome != Outcome::Proposal
            || root != self.checkout.root
            || last.trace.as_ref().is_none_or(|t| t.worktree != worktree)
            || report.outcome != RouteAttemptOutcome::Success
            || report.model.is_none()
            || last.observation
                != Some(context_content_digest(
                    &serde_json::to_vec(report).map_err(|_| INVALID)?,
                ))
        {
            return Err(SessionError::AuthorityDenied);
        }
        let base =
            String::from_utf8(self.checkout.read(&["rev-parse", "HEAD"])?).map_err(|_| STALE)?;
        let challenge = Challenge::new(
            &self.work,
            base.trim_end().into(),
            last.ordinal,
            &history.request,
            self.allowed.clone(),
        )?;
        let patch = challenge.parse(raw)?;
        let proposal = patch.digest();
        if report.output_reference.as_ref().map(|id| id.as_str()) != Some(proposal.as_str()) {
            return Err(INVALID);
        }
        self.current(&patch)?;
        let root: File = rustix::fs::open(
            &self.checkout.root,
            OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::RDONLY,
            Mode::empty(),
        )
        .map_err(|_| STALE)?
        .into();
        let mut handles = Vec::new();
        for edit in &patch.edits {
            let object = format!("{}:{}", patch.base, edit.path);
            let mut file = checked_file(&root, &edit.path, true)?;
            if digest(&mut file)? != edit.before
                || context_content_digest(&self.checkout.read(&["cat-file", "blob", &object])?)
                    != edit.before
            {
                return Err(STALE);
            }
            handles.push(file);
        }
        // A durable marker precedes any possible write. An interrupted writer
        // leaves this marker in place, so no restart can resend the patch.
        self.store.claim_patch(&self.work, &proposal)?;
        self.current(&patch).map_err(|_| UNKNOWN)?;
        for (edit, file) in patch.edits.iter().zip(&mut handles) {
            if digest(file).map_err(|_| UNKNOWN)? != edit.before {
                return Err(UNKNOWN);
            }
            file.rewind()
                .and_then(|_| file.write_all(edit.content.as_bytes()))
                .and_then(|_| file.set_len(edit.content.len() as u64))
                .and_then(|_| file.sync_all())
                .map_err(|_| UNKNOWN)?;
        }
        self.store.ack_patch(&self.work, &proposal, None)?;
        // Reopen independently. A readback is not a verified development change.
        self.current(&patch).map_err(|_| UNKNOWN)?;
        let mut paths = BTreeMap::new();
        for edit in &patch.edits {
            let mut file = checked_file(&root, &edit.path, false).map_err(|_| UNKNOWN)?;
            if digest(&mut file).map_err(|_| UNKNOWN)? != edit.after {
                return Err(UNKNOWN);
            }
            paths.insert(edit.path.clone(), edit.after.clone());
        }
        let observation =
            context_content_digest(&serde_json::to_vec(&(&proposal, &paths)).map_err(|_| UNKNOWN)?);
        self.store
            .ack_patch(&self.work, &proposal, Some(&observation))?;
        Ok(Readback {
            proposal,
            base: patch.base,
            paths,
            observation,
        })
    }
}

impl Readback {
    /// Resolve only independently verified, terminal #480 evidence for this exact
    /// change. Re-read committed blobs rather than trusting a path list alone.
    pub fn verify(
        &self,
        work: &Work<'_>,
        checkout: &Checkout,
        receipt: &development::Receipt,
        verifier: &crate::development::IndependentVerifier,
    ) -> Result<()> {
        let a = receipt.assignment();
        let cp = &work.session.checkpoint;
        receipt.validate(cp.snapshot.state)?;
        if receipt.outcome() != development::Outcome::Verified
            || a.scope != *cp.goal.scope()
            || a.owner != cp.owner
            || a.session != cp.snapshot.session
            || a.run != cp.snapshot.run
            || a.revision != cp.snapshot.revision
            || a.base != self.base
            || context_content_digest(a.base.as_bytes()) != *work.base
            || a.paths != self.paths.keys().cloned().collect()
            || checkout.read(&["rev-parse", "HEAD"])? != format!("{}\n", a.head).as_bytes()
        {
            return Err(STALE);
        }
        if development::assess(a, cp.snapshot.state, verifier)? != *receipt {
            return Err(STALE);
        }
        for (path, expected) in &self.paths {
            if !valid_path(path)
                || context_content_digest(&checkout.read(&[
                    "cat-file",
                    "blob",
                    &format!("{}:{path}", a.head),
                ])?) != *expected
            {
                return Err(STALE);
            }
        }
        Ok(())
    }
}
