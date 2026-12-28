//! One task's read-only, scoped GitHub evidence. No memory or verification port.
use super::{GitHubConnector, normalization::NoIo};
use gateway_application::{connector_results::ConnectorResult, connectors::*};
use gateway_domain::*;
use serde_json::{Value, json};
use std::collections::VecDeque;

use ConnectorFailureCode::{ConflictingResult, SchemaMismatch, ScopeMismatch, Timeout};

/// Owned by the admitting host. Replace the entire view on any binding change.
pub struct Binding {
    pub repository: String,
    pub repository_id: u64,
    pub target: ConnectorTarget,
    pub inventory: ContentDigest,
    pub principal: NonEmptyText,
    pub task: TaskId,
    pub step: PlanStepId,
    pub issue: i64,
    pub pull: i64,
    pub max_age: FreshnessPolicy,
}

/// A fresh host-supplied Git snapshot and explicit run, never selected from a page.
pub struct Revision {
    pub head: String,
    pub run: i64,
    pub execution: NonEmptyText,
    pub deadline: UnixTimestamp,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unavailable {
    Connector(ConnectorFailureCode),
    Freshness(FreshnessStatus),
}
impl From<ConnectorFailureCode> for Unavailable {
    fn from(code: ConnectorFailureCode) -> Self {
        Self::Connector(code)
    }
}
type Result<T> = std::result::Result<T, Unavailable>;

#[derive(Debug, Clone)]
pub struct Attempt {
    pub repository_id: u64,
    pub scope: ContextScopeId,
    pub principal: NonEmptyText,
    pub run: i64,
    pub head: String,
    pub number: u64,
    pub status: String,
    pub conclusion: Option<String>,
    pub source: NonEmptyText,
    pub revision: SourceTimestamp,
    pub digest: ContentDigest,
    pub observed: UnixTimestamp,
    pub acquired: UnixTimestamp,
}

/// Provider content remains untrusted. Reviews are a partial page and can refer
/// to earlier commits. No approval or completion follows from these records.
#[derive(Debug)]
pub struct TaskEvidence {
    pub git_head: String,
    pub issue: ConnectorObservation,
    pub pull: ConnectorObservation,
    pub reviews: ConnectorObservation,
    pub current: Option<Attempt>,
    pub historical: Vec<Attempt>,
}

/// Private per-task archive. No cached read path, including after denied access.
pub struct Refresh {
    binding: Binding,
    attempts: VecDeque<Attempt>,
}

impl Refresh {
    pub fn new(binding: Binding) -> Self {
        Self {
            binding,
            attempts: VecDeque::new(),
        }
    }

    /// The host owns per-dispatch policy, deadline and accounting. Apply an
    /// additional whole-refresh deadline and recheck all ages at publication.
    pub fn refresh(
        &mut self,
        host: &dyn ConnectorApplicationPort,
        revision: &Revision,
        now: impl Fn() -> UnixTimestamp,
    ) -> Result<TaskEvidence> {
        let b = &self.binding;
        if b.repository_id == 0
            || !valid_head(&revision.head)
            || b.issue == b.pull
            || revision.run <= 0
            || b.issue <= 0
            || b.pull <= 0
            || b.max_age.max_age_seconds() == u64::MAX
        {
            return Err(SchemaMismatch.into());
        }
        let read = |name: &str, number: i64| {
            if now() >= revision.deadline {
                return Err(Timeout.into());
            }
            b.read(host, revision, name, number)
        };
        let (issue, i) = read("github.issue.read", b.issue)?;
        let (pull, p) = read("github.pull_request.read", b.pull)?;
        let (reviews, page) = read("github.pull_request.reviews", b.pull)?;
        let (workflow, w) = read("github.workflow.read", revision.run)?;
        if i["number"] != b.issue
            || i.get("pull_request").is_some()
            || p["number"] != b.pull
            || p["base"]["repo"]["id"] != b.repository_id
            || !page.is_array()
            || !p["head"]["sha"].as_str().is_some_and(valid_head)
            || w["id"] != revision.run
            || !w["head_sha"].as_str().is_some_and(valid_head)
            || w["repository"]["full_name"] != b.repository
            || w["repository"]["id"] != b.repository_id
        {
            return Err(ScopeMismatch.into());
        }
        // A superseded run is only visible after a separate current read of
        // that exact object. Never serve a previous result as a fallback.
        let prior = self.attempts.iter().rev().find(|a| a.run != revision.run);
        let previous = if let Some(old) = prior {
            let (o, v) = read("github.workflow.read", old.run)?;
            if v["id"] != old.run
                || v["head_sha"] != old.head
                || v["repository"]["full_name"] != b.repository
                || v["repository"]["id"] != b.repository_id
            {
                return Err(ScopeMismatch.into());
            }
            Some(o)
        } else {
            None
        };
        let at = now();
        if at >= revision.deadline {
            return Err(Timeout.into());
        }
        for o in [&issue, &pull, &reviews, &workflow]
            .into_iter()
            .chain(previous.iter())
        {
            require_fresh(o, at, b.max_age)?;
        }
        let attempt = Attempt {
            repository_id: b.repository_id,
            scope: b.target.scope.clone(),
            principal: b.principal.clone(),
            run: revision.run,
            head: w["head_sha"].as_str().unwrap().to_owned(),
            number: w["run_attempt"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or(SchemaMismatch)?,
            status: w["status"].as_str().ok_or(SchemaMismatch)?.to_owned(),
            conclusion: serde_json::from_value(w.get("conclusion").ok_or(SchemaMismatch)?.clone())
                .map_err(|_| SchemaMismatch)?,
            source: workflow.metadata.object_reference,
            revision: workflow.source_revision.unwrap(),
            digest: workflow.content_digest,
            observed: workflow.metadata.observed_at.unwrap(),
            acquired: workflow.acquired_at,
        };
        if (attempt.status == "completed") != attempt.conclusion.is_some() {
            return Err(SchemaMismatch.into());
        }
        let previous_run = prior.map(|a| a.run);
        for old in self.attempts.iter().filter(|a| a.run == attempt.run) {
            if old.head != attempt.head
                || old.number > attempt.number
                || (old.number == attempt.number
                    && old.conclusion.is_some()
                    && old.conclusion != attempt.conclusion)
            {
                return Err(ConflictingResult.into());
            }
        }
        let current = p["head"]["sha"] == revision.head && attempt.head == revision.head;
        self.attempts
            .retain(|a| a.run != attempt.run || a.number != attempt.number);
        self.attempts.push_back(attempt.clone());
        if self.attempts.len() > 32 {
            self.attempts.pop_front();
        }
        let historical = self
            .attempts
            .iter()
            .filter(|a| {
                Some(a.run) == previous_run
                    || (a.run == attempt.run && (!current || a.number != attempt.number))
            })
            .cloned()
            .collect();
        Ok(TaskEvidence {
            git_head: revision.head.clone(),
            issue,
            pull,
            reviews,
            current: current.then_some(attempt),
            historical,
        })
    }
}

fn valid_head(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        && value.bytes().any(|c| c != b'0')
}

impl Binding {
    fn read(
        &self,
        host: &dyn ConnectorApplicationPort,
        revision: &Revision,
        name: &str,
        number: i64,
    ) -> Result<(ConnectorObservation, Value)> {
        let mut args = json!({"number":number});
        if name == "github.pull_request.reviews" {
            args["page"] = json!(1);
        }
        let (route, url) = GitHubConnector::new(&self.repository, NoIo)
            .map_err(|_| SchemaMismatch)?
            .request_url(name, &args)
            .map_err(|_| SchemaMismatch)?;
        let request = ConnectorRequest {
            target: self.target.clone(),
            capability: CapabilityId::new(name).map_err(|_| SchemaMismatch)?,
            class: ConnectorOperationClass::Read,
            inventory_revision: self.inventory.clone(),
            arguments: args
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| {
                    (
                        NonEmptyText::new(k).unwrap(),
                        TypedValue::Integer(v.as_i64().unwrap()),
                    )
                })
                .collect(),
            task: self.task.clone(),
            step: self.step.clone(),
            execution: revision.execution.clone(),
            correlation: NonEmptyText::new(format!(
                "{}.{name}.{number}",
                revision.execution.as_str()
            ))
            .map_err(|_| SchemaMismatch)?,
        };
        let o = host.invoke(&request).map_err(|e| e.code)?;
        ConnectorResult::validate_for_request(&request, &o).map_err(|_| ScopeMismatch)?;
        let m = &o.metadata;
        if m.authenticated_source != self.principal
            || m.object_reference.as_str() != url
            || o.source.as_str() != format!("source.{name}")
            || o.basis != ConnectorObservationBasis::SourceRead
        {
            return Err(ScopeMismatch.into());
        }
        if m.quality.conflict() != ConflictStatus::None || m.partial != route.partial {
            return Err(ConflictingResult.into());
        }
        let subject = SubjectPath::new(["github", "content"]).map_err(|_| SchemaMismatch)?;
        let mut fields = o
            .records
            .observations()
            .iter()
            .filter(|v| v.subject() == &subject);
        let Some(TypedValue::String(raw)) = fields.next().map(|v| v.value()) else {
            return Err(SchemaMismatch.into());
        };
        let payload: Value = serde_json::from_str(raw.as_str()).map_err(|_| SchemaMismatch)?;
        if fields.next().is_some()
            || (!route.partial
                && (o.source_revision.is_none()
                    || o.source_revision.as_ref().map(|v| v.as_str())
                        != payload["updated_at"].as_str()))
        {
            return Err(SchemaMismatch.into());
        }
        Ok((o, payload))
    }
}

fn require_fresh(
    o: &ConnectorObservation,
    at: UnixTimestamp,
    max_age: FreshnessPolicy,
) -> Result<()> {
    let quality = o.metadata.quality.freshness();
    let age = evaluate_freshness(o.metadata.observed_at, Some(at), max_age)
        .map_err(|_| ConflictingResult)?;
    if o.acquired_at > at {
        return Err(ConflictingResult.into());
    }
    if quality != FreshnessStatus::Fresh || age != FreshnessStatus::Fresh {
        return Err(Unavailable::Freshness(
            if quality != FreshnessStatus::Fresh {
                quality
            } else {
                age
            },
        ));
    }

    Ok(())
}
