//! Only launcher admission supplies review keys and development verifier profiles.
use super::{experience::*, *};
use crate::{
    postgres_experience::{PostgresExperienceStore, RetentionPolicy},
    postgres_memory::PostgresMemoryStore,
};
use gateway_application::{
    experience_patterns::VerifiedExecution,
    memory::{MemoryAction, MemoryApplication, MemoryChange, MemoryStore},
    sessions::attempts::AttemptRef,
};
use gateway_domain::{
    EvidenceId, FactId, ReferenceId, UnixTimestamp,
    learning::FingerprintSignal,
    memory::{CurationState, MemoryEntry},
};
use sha2::{Digest, Sha256};

mod dependencies;
use dependencies::Dependency;

type Result<T> = std::result::Result<T, SessionError>;

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub(super) policy: ReferenceId,
    pub(super) reviewer: PrincipalId,
    pub(super) public_key: Vec<u8>,
    pub(super) lifecycle: Option<super::erasure::Rules>,
    pub(super) feedback: Option<super::feedback::Rules>,
    #[serde(default)]
    reviews: Vec<Signed>,
    #[serde(default)]
    development_profiles: std::collections::BTreeMap<String, PathBuf>,
    #[serde(default)]
    recall: bool,
    #[serde(default)]
    current_repairs: std::collections::BTreeMap<String, Prevention>,
}

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Signed {
    statement: Statement,
    signature: Vec<u8>,
}

#[derive(Clone, Deserialize, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Statement {
    target: Value,
    task: ReferenceId,
    alternative: ReferenceId,
    action: MemoryAction,
    successor: Option<Value>,
    // Omit absent lessons to preserve the bytes of pre-recall signatures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lesson: Option<Lesson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    depends_on: Vec<Dependency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prevention: Option<Prevention>,
}

#[derive(Clone, Deserialize, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Prevention {
    worktree: AttemptRef,
    failed: AttemptRef,
    repaired: AttemptRef,
    risk: Risk,
}

#[derive(Clone, Deserialize, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Risk {
    Compatibility,
    IncorrectResult,
    MissingValidation,
    DataLoss,
}

#[derive(Clone, Deserialize, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    module: String,
    constraints_digest: String,
    test: String,
    checks: [u64; 3],
}

impl Lesson {
    fn matches(&self, receipt: &development::Receipt) -> bool {
        let task = receipt.assignment();
        task.paths.contains(&self.module)
            && self.constraints_digest.len() == 64
            && self
                .constraints_digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            // Assignment validation already bounds job names and rejects controls.
            && self.test == task.jobs[0]
            && receipt
                .checks()
                .is_some_and(|checks| checks.ids == self.checks)
    }
}

pub(super) fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}

impl Policy {
    pub(super) fn lessons(&self, owner: &OwnerBinding, scope: &str, id: &str) -> Vec<Value> {
        let identity = digest(&json!(owner));
        self.reviews
            .iter()
            .filter(|row| {
                let target = &row.statement.target;
                target["scope"] == scope
                    && target["id"] == id
                    && target["owner"] == identity
                    && row.statement.lesson.is_some()
                    && self.authenticate(owner, row).is_ok()
            })
            .map(|row| {
                let s = &row.statement;
                let warning = s.prevention.as_ref().map(|pair| &pair.risk);
                let parents = s
                    .depends_on
                    .iter()
                    .map(|d| digest(&json!(d)))
                    .collect::<Vec<_>>();
                json!({"lesson":s.lesson,"warning":warning,"parents":parents})
            })
            .collect()
    }

    fn authenticate(&self, owner: &OwnerBinding, signed: &Signed) -> Result<ReferenceId> {
        let bytes = json!(signed.statement).to_string();
        if self.reviewer == owner.principal || self.public_key.len() != 32 {
            return Err(SessionError::AuthorityDenied);
        }
        verify_signature(&self.public_key, bytes.as_bytes(), &signed.signature)?;
        ReferenceId::new(format!("review-{}", digest(&json!(signed.statement))))
            .map_err(invalid_input)
    }
}

pub(super) fn verify_signature(public_key: &[u8], message: &[u8], signature: &[u8]) -> Result<()> {
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let verifier = provider
        .signature_verification_algorithms
        .mapping
        .iter()
        .find(|(scheme, _)| *scheme == rustls::SignatureScheme::ED25519)
        .and_then(|(_, algorithms)| algorithms.first())
        .ok_or(SessionError::AuthorityDenied)?;
    verifier
        .verify_signature(public_key, message, signature)
        .map_err(|_| SessionError::AuthorityDenied)
}

struct Service<'a> {
    host: &'a LocalSessionHost,
    repo: &'a PostgresSessionStore,
    owner: &'a OwnerBinding,
    policy: &'a Policy,
    retention: u32,
    memory: MemoryApplication<PostgresMemoryStore>,
}
struct Candidate {
    session: SessionId,
    entry: MemoryEntry,
    target: Value,
}

impl Service<'_> {
    fn current(&self) -> Result<UnixTimestamp> {
        self.host.issuer(self.owner, &self.owner.principal)?;
        let host = self.host.current()?;
        self.host.access.selected_repository(&host)?;
        let config = host.sessions.ok_or(SessionError::AuthorityDenied)?;
        if config.experience_review.as_ref() != Some(self.policy)
            || config.experience_retention_seconds != Some(self.retention)
        {
            return Err(SessionError::StaleRevision);
        }
        Ok(UnixTimestamp::new(seconds(self.host.now_ms()?)?))
    }

    fn candidate(&self, session: &SessionId) -> Result<Candidate> {
        let cp = self.repo.load(self.owner, session)?.checkpoint;
        let id = ReferenceId::new(format!("experience-{}", cp.snapshot.run.as_str()))
            .map_err(invalid_input)?;
        let entry = self
            .memory
            .store()
            .get(cp.goal.scope(), &id)
            .map_err(memory_error)?
            .ok_or(SessionError::StaleRevision)?;
        let r = &entry.record;
        let target = json!({"contract":"cg.experience-review.v1","scope":r.scope,"owner":digest(&json!(self.owner)),
            "session":session,"id":id,"revision":entry.revision,"snapshot":r.source_snapshot,"digest":r.source_digest.as_str(),
            "version":r.source_version.as_str(),"expires":r.expires_at.seconds(),"policy":self.policy.policy,
            "reviewer":self.policy.reviewer,"retention":self.retention});
        Ok(Candidate {
            session: session.clone(),
            entry,
            target,
        })
    }

    fn fresh(&self, c: &Candidate, statement: &Statement) -> Result<(VerifiedExecution, bool)> {
        let r = &c.entry.record;
        let now = self.current()?;
        if now >= r.expires_at
            || now < r.observed_at
            || r.max_age_seconds != u64::from(self.retention)
        {
            return Err(SessionError::StaleRevision);
        }
        if r.source_snapshot.as_str().starts_with("development-v1-") {
            let path = self
                .policy
                .development_profiles
                .get(c.session.as_str())
                .ok_or(SessionError::AuthorityDenied)?;
            let receipt =
                crate::development::review_profile(path, self.repo, &c.session, self.owner)?;
            let task = receipt.assignment();
            let expected = format!("github-{}-{}", task.repository, task.issue);
            if receipt.outcome() != development::Outcome::Verified
                || statement.task.as_str() != expected
                || task.policy != self.policy.policy.as_str()
                || statement
                    .lesson
                    .as_ref()
                    .is_some_and(|l| !l.matches(&receipt))
            {
                return Err(SessionError::StaleRevision);
            }
            let evidence = content_reference(
                &format!("development-v1-{}", receipt.key()),
                &serde_json::to_vec(&receipt).map_err(invalid_input)?,
            )?;
            let reference = |s: &str| ReferenceId::new(s).map_err(invalid_input);
            let (stored, time) = self.repo.captured_development(task)?;
            let store = PostgresMemoryStore::from_pool(self.repo.database())
                .map_err(|_| SessionError::StorageUnavailable)?;
            let (checked, _) = VerifiedOutcome {
                scope: &task.scope,
                run: &task.run,
                evidence: &evidence,
                validation: "independent-development-verification",
                label: "verified-development-checks",
                observed: time.ok_or(SessionError::StaleRevision)?,
                retention: self.retention,
            }
            .record(&mut MemoryApplication::new(store), now.seconds(), true)?;
            if stored != receipt || checked != c.entry {
                return Err(SessionError::StaleRevision);
            }
            // The signed pair also needs current operator admission. Failure to
            // confirm it withholds only the optional preventive warning.
            let prevention = statement.prevention.as_ref().is_some_and(|pair| {
                self.policy.current_repairs.get(c.session.as_str()) == Some(pair)
                    && self
                        .repo
                        .confirmed_repair(task, &pair.worktree, &pair.failed, &pair.repaired)
                        .unwrap_or(false)
            });
            return Ok((
                VerifiedExecution {
                    memory_id: r.id.clone(),
                    runtime: reference("development-session")?,
                    trace: r.source_snapshot.clone(),
                    evaluation: r.source_snapshot.clone(),
                    validation: reference("independent-development-verification")?,
                    label_basis: reference("verified-development-checks")?,
                    evidence: vec![EvidenceId::new(evidence.id().as_str()).map_err(invalid_input)?],
                    signals: vec![FingerprintSignal::Fact(
                        FactId::new(expected).map_err(invalid_input)?,
                    )],
                    semantic_hint: None,
                },
                prevention,
            ));
        }
        if statement.lesson.is_some() {
            return Err(SessionError::AuthorityDenied);
        }
        let (handoff, receipt) = record(
            self.host,
            self.repo,
            self.owner,
            &c.session,
            &self.owner.principal,
            true,
        )?;
        let evidence =
            serde_json::from_value(handoff["evidence"].clone()).map_err(invalid_input)?;
        execution(&c.entry, &receipt, &evidence).map(|e| (e, false))
    }

    fn history(&self, c: &Candidate) -> Result<Vec<gateway_application::memory::CurationDecision>> {
        self.memory
            .store()
            .decisions(&c.entry.record.scope, &c.entry.record.id)
            .map_err(memory_error)
    }

    fn approved(&self, c: &Candidate) -> Result<&Statement> {
        let last = self.history(c)?.pop().ok_or(SessionError::StaleRevision)?;
        let mut target = c.target.clone();
        target["revision"] = json!(last.input_revision);
        if last.action == MemoryAction::Validate
            && last.output_revision == c.entry.revision
            && let Some(s) = self.policy.reviews.iter().find(|s| {
                s.statement.target == target
                    && s.statement.action == MemoryAction::Validate
                    && self.policy.authenticate(self.owner, s).as_ref() == Ok(&last.reason)
            })
        {
            return Ok(&s.statement);
        }
        Err(SessionError::AuthorityDenied)
    }

    fn registered(&self, c: &Candidate, mut expected: VerifiedExecution) -> Result<bool> {
        let r = &c.entry.record;
        let pin = self
            .memory
            .eligibility_reference(&r.scope, &r.id, self.current()?)
            .map_err(memory_error)?;
        expected.evidence.sort();
        expected.signals.sort();
        expected.signals.dedup();
        let pool = self.repo.database();
        let mut client = pool.get().map_err(|_| SessionError::StorageUnavailable)?;
        let row = client.query_opt(
            "SELECT execution_json,eligibility_json,trace FROM cg_verified_executions WHERE scope=$1 AND memory_id=$2",
            &[&r.scope.as_str(),&r.id.as_str()]).map_err(|_|SessionError::StorageUnavailable)?;
        Ok(row.is_some_and(|row| {
            row.get::<_, &str>(2) == r.source_snapshot.as_str()
                && serde_json::from_str(row.get(0)).ok().as_ref() == Some(&expected)
                && serde_json::from_str(row.get(1)).ok().as_ref() == Some(&pin)
        }))
    }

    fn apply(&mut self, c: &Candidate) -> Result<Value> {
        let signed = self
            .policy
            .reviews
            .iter()
            .rev()
            .find(|s| s.statement.target["session"] == json!(c.session))
            .ok_or(SessionError::AuthorityDenied)?;
        let reason = self.policy.authenticate(self.owner, signed)?;
        let s = &signed.statement;
        if (s.lesson.is_some() && s.action != MemoryAction::Validate)
            || (s.prevention.is_some() && s.lesson.is_none())
            || (!s.depends_on.is_empty() && s.lesson.is_none())
        {
            return Err(SessionError::InvalidInput);
        }
        let replay = self.history(c)?.last().is_some_and(|d| {
            d.reason == reason && d.output_revision == c.entry.revision && d.action == s.action
        });
        let mut target = c.target.clone();
        if replay {
            target["revision"] = json!(c.entry.revision - 1);
        }
        if s.target != target || s.successor.is_some() != (s.action == MemoryAction::Supersede) {
            return Err(SessionError::StaleRevision);
        }
        let mut successor = None;
        let mut execution = None;
        match s.action {
            MemoryAction::Validate if c.entry.state == CurationState::Pending || replay => {
                self.check_support(c, s)?;
                execution = Some(self.fresh(c, s)?.0);
            }
            MemoryAction::Reject | MemoryAction::Invalidate => {}
            MemoryAction::Supersede if !replay => {
                let next = s.successor.as_ref().ok_or(SessionError::InvalidInput)?;
                let peer = self.candidate(
                    &serde_json::from_value(next["session"].clone()).map_err(invalid_input)?,
                )?;
                let prior = self.approved(c)?;
                let other = self.approved(&peer)?;
                if peer.target != *next
                    || prior.task != other.task
                    || s.task != prior.task
                    || prior.alternative != s.alternative
                    || prior.alternative == other.alternative
                    || !self.registered(&peer, self.fresh(&peer, other)?.0)?
                {
                    return Err(SessionError::AuthorityDenied);
                }
                self.check_support(&peer, other)?;
                let mut store = PostgresMemoryStore::from_pool(self.repo.database())
                    .map_err(|_| SessionError::StorageUnavailable)?;
                store.reviewing = true;
                store.successor_revision = Some(peer.entry.revision);
                self.memory = MemoryApplication::new(store);
                successor = Some(peer.entry.record.id);
            }
            MemoryAction::Supersede if replay => {}
            _ => return Err(SessionError::AuthorityDenied),
        }
        let r = &c.entry.record;
        let at = self.current()?;
        let entry = if replay {
            c.entry.clone()
        } else {
            self.memory
                .curate(
                    &r.scope,
                    &r.id,
                    c.entry.revision,
                    MemoryChange {
                        action: s.action,
                        reason,
                        at,
                        replacement: None,
                        successor,
                    },
                )
                .map_err(memory_error)?
        };
        if let Some(execution) = execution {
            PostgresExperienceStore::from_pool(self.repo.database(), RetentionPolicy::default())
                .map_err(|_| SessionError::StorageUnavailable)?
                .record_verified(&self.memory, &r.scope, at, execution)
                .map_err(experience_error)?;
        }
        if self.candidate(&c.session)?.entry != entry {
            return Err(SessionError::StaleRevision);
        }
        let evidence = RecordRef::new(
            RecordId::new(r.source_snapshot.as_str())?,
            RecordId::new(r.source_version.as_str())?,
            format!("sha256:{}", r.source_digest.as_str()),
        )?;
        let mut response = experience_receipt(&entry, false, &evidence);
        response["state"] = json!(format!("{:?}", entry.state));
        Ok(response)
    }
}

impl Service<'_> {
    fn conflicts(
        &self,
        c: &Candidate,
        approval: &Statement,
        entries: &[MemoryEntry],
    ) -> Result<(Vec<Value>, bool)> {
        let mut conflicts = vec![];
        let mut ambiguous = false;
        let now = self.current()?;
        for entry in entries {
            if entry.record.id == c.entry.record.id
                || !entry.record.id.as_str().starts_with("experience-")
                || entry.state != CurationState::Validated
                || !entry.is_current(now)
            {
                continue;
            }
            // Missing review evidence is not evidence that a dispute was resolved.
            let Some(signed) = self.policy.reviews.iter().find(|s| {
                s.statement.target["id"] == json!(entry.record.id)
                    && s.statement.action == MemoryAction::Validate
            }) else {
                return Err(SessionError::AuthorityDenied);
            };
            let session = serde_json::from_value(signed.statement.target["session"].clone())
                .map_err(invalid_input)?;
            let peer = self.candidate(&session)?;
            if peer.entry != *entry {
                return Err(SessionError::StaleRevision);
            }
            let other = self.approved(&peer)?;
            // Different source issues may still give competing advice for B.
            if let (Some(a), Some(b)) = (&approval.lesson, &other.lesson)
                && a.module == b.module
                && a.constraints_digest == b.constraints_digest
            {
                ambiguous = true;
            }
            if approval.task == other.task && approval.alternative != other.alternative {
                let fresh = self.fresh(&peer, other).is_ok();
                conflicts.push(json!({"peer_verified":fresh,"task":approval.task,"policy":self.policy.policy,"alternatives":[approval.alternative,other.alternative],"evidence":[c.target,peer.target]}));
            }
        }
        Ok((conflicts, ambiguous))
    }

    fn inspect(&self, c: &Candidate, key: &str) -> Result<Value> {
        let mut result = json!({"target":c.target,"superseded_by":c.entry.superseded_by,"state":format!("{:?}",c.entry.state),"eligible":false,
            "validation":c.entry.record.validation,"label_basis":c.entry.record.label_basis,
            "decisions":self.history(c)?,"denied":self.repo.review_denials(key,None)?,"conflicts":[]});
        if c.entry.state != CurationState::Validated {
            return Ok(result);
        }
        let Ok(approval) = self.approved(c) else {
            return Ok(result);
        };
        let Ok((execution, prevention)) = self.fresh(c, approval) else {
            return Ok(result);
        };
        let scope = &c.entry.record.scope;
        let entries = self.memory.store().list(scope).map_err(memory_error)?;
        let Ok((conflicts, ambiguous)) = self.conflicts(c, approval, &entries) else {
            result["reason"] = json!("MEMORY_UNCERTAIN");
            return Ok(result);
        };
        if let Err(error) = self.supported(c, approval, &entries) {
            result["dependency_error"] = json!(error.code());
            return Ok(result);
        }
        let eligible = conflicts.is_empty() && self.registered(c, execution)?;
        if !entries.contains(&c.entry)
            || self.memory.store().list(scope).map_err(memory_error)? != entries
        {
            return Err(SessionError::StaleRevision);
        }
        let at = self.current()?;
        if at >= c.entry.record.expires_at || !c.entry.is_current(at) {
            return Err(SessionError::StaleRevision);
        }
        result["conflicts"] = json!(conflicts);
        result["eligible"] = json!(eligible);
        if self.policy.recall
            && eligible
            && !ambiguous
            && let Some(lesson) = &approval.lesson
        {
            let reference = self.lesson_reference(c, approval)?;
            result["lesson_reference"] = json!(reference);
            result["lesson"] = json!({
                "id": reference.lesson,
                "source": approval.task, "revision": c.entry.revision,
                "run": c.entry.record.id.as_str().strip_prefix("experience-"),
                "policy": self.policy.policy, "scope": scope,
                "validation": c.entry.record.validation, "evidence": c.entry.record.source_snapshot,
                "add_test": lesson
            });
            if prevention && let Some(pair) = &approval.prevention {
                result["lesson"]["risk"] = json!(pair.risk);
            }
        }
        Ok(result)
    }
}

pub(super) fn operate(
    host: &LocalSessionHost,
    repo: &PostgresSessionStore,
    owner: &OwnerBinding,
    session: &SessionId,
    decision: &str,
) -> Result<Value> {
    let config = host
        .current()?
        .sessions
        .ok_or(SessionError::AuthorityDenied)?;
    let checkpoint = repo.load(owner, session)?.checkpoint;
    let _guard =
        super::erasure::guard(&config.store_file, checkpoint.goal.scope().as_str(), owner)?;
    let key = format!("review-denied-{}", digest(&json!([owner, session])));
    let mut store = PostgresMemoryStore::from_pool(repo.database())
        .map_err(|_| SessionError::StorageUnavailable)?;
    store.reviewing = true;
    let Some(policy) = config.experience_review.as_ref() else {
        let id = ReferenceId::new(format!("experience-{}", checkpoint.snapshot.run.as_str()))
            .map_err(invalid_input)?;
        if store
            .get(checkpoint.goal.scope(), &id)
            .map_err(memory_error)?
            .is_none()
        {
            return Err(SessionError::StaleRevision);
        }
        if decision == "curate-experience" {
            repo.review_denials(&key, Some(SessionError::AuthorityDenied))?;
        }
        return Err(SessionError::AuthorityDenied);
    };
    let mut service = Service {
        host,
        repo,
        owner,
        policy,
        retention: config
            .experience_retention_seconds
            .filter(|r| *r > 0)
            .ok_or(SessionError::UnsupportedCapability)?,
        memory: MemoryApplication::new(store),
    };
    let result = if decision == "list-experience" {
        let mut pending = vec![];
        let mut sessions = repo.review_sessions(owner)?;
        sessions.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        sessions.dedup();
        for session in sessions {
            match service.candidate(&session) {
                Ok(c) if c.entry.state == CurationState::Pending => pending.push(c.target),
                Ok(_) | Err(SessionError::StaleRevision) => {}
                Err(e) => return Err(e),
            }
        }
        json!({"pending":pending})
    } else {
        let c = service.candidate(session)?;
        if decision == "curate-experience" {
            match service.apply(&c) {
                Err(e @ (SessionError::AuthorityDenied | SessionError::StaleRevision)) => {
                    repo.review_denials(&key, Some(e))?;
                    return Err(e);
                }
                result => result?,
            }
        } else {
            service.inspect(&c, &key)?
        }
    };
    service.current()?;
    Ok(result)
}
