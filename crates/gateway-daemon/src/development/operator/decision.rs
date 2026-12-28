//! Read-only projection of an independently maintained work record.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    task: String,
    receipt: String,
    decision: String,
    client: Client,
    direct_observation: Option<String>,
    observations: Vec<Item>,
    changes: Vec<Change>,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Client {
    Codex,
    Pi,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    recommendation: String,
    source: String,
    revision: String,
    presentation: Option<String>,
    review: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    decision: String,
    presentation: String,
    evidence: String,
    applied: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grants {
    task: String,
    decision: String,
    expires_at: i64,
    display: bool,
    export: bool,
    references: BTreeSet<String>,
}

fn opaque(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f'))
}

/// The operator pins the work record and freshly issued disclosure grants.
/// A presentation by itself is never evidence of a changed decision.
pub fn decision_profile(path: &Path, export: bool) -> Result<Value> {
    let profile = read_profile(path)?;
    let task = profile.assignment.key()?;
    let record: Record = read_private(
        profile
            .decision_record
            .as_deref()
            .ok_or(SessionError::AuthorityDenied)?,
    )?;
    let status = status(&profile, None)?;
    let grants: Grants = read_private(
        profile
            .decision_grants
            .as_deref()
            .ok_or(SessionError::AuthorityDenied)?,
    )?;
    if task != record.task
        || task != grants.task
        || record.decision != grants.decision
        || !opaque(&record.decision)
        || grants.expires_at <= crate::session_store::now_seconds()?
        || !grants.display
        || (export && !grants.export)
        || profile.capture_admission.is_none()
        || status["counts"].is_null()
    {
        return Err(SessionError::AuthorityDenied);
    }
    let row: Option<Value> = profile
        .consultation_receipt
        .as_deref()
        .and_then(|p| read_private(p).ok());
    let bound = row.as_ref().is_some_and(|r| {
        r["key"] == record.receipt
            && opaque(&record.receipt)
            && r["metrics"]["owner"] == json!(profile.assignment.owner)
            && r["metrics"]["scope"] == json!(profile.assignment.scope)
            && r["metrics"]["workspace"] == json!(profile.workspace)
            && r["metrics"]["issue"] == format!("#{}", profile.assignment.issue)
            && r["metrics"]["hit"].as_bool().map(u64::from) == status["lookup"]["hits"].as_u64()
    });
    let lookup = if bound {
        status["lookup"]["hits"].as_u64()
    } else {
        None
    };
    project(record, &grants, lookup)
}

fn project(record: Record, grants: &Grants, lookup: Option<u64>) -> Result<Value> {
    let allowed = |s: &str| opaque(s) && grants.references.contains(s);
    if record.observations.len() > 256 || record.changes.len() > 256 {
        return Err(SessionError::LimitExceeded);
    }
    let mut entries = BTreeMap::<String, Value>::new();
    let mut presentations = BTreeMap::new();
    let mut restricted = false;
    for item in record.observations {
        if lookup != Some(1)
            || !allowed(&item.source)
            || !allowed(&item.revision)
            || !allowed(&item.recommendation)
            || item.presentation.as_deref().is_some_and(|s| !allowed(s))
        {
            restricted = true;
            continue;
        }
        let mut row = json!({"recommendation":item.recommendation,"source":item.source,"revision":item.revision,
            "review":item.review.as_deref().filter(|s|allowed(s)),"stage":"retrieved","influence":"unknown"});
        if let Some(id) = item.presentation {
            if id == record.decision {
                return Err(SessionError::InvalidInput);
            }
            row["stage"] = json!("presented");
            row["presentation"] = json!(id);
            let mut matching = record
                .changes
                .iter()
                .filter(|c| c.decision == record.decision && c.presentation == id);
            if let Some(c) = matching.next()
                && matching.next().is_none()
                && allowed(&c.evidence)
                && c.evidence != id
                && c.evidence != record.decision
            {
                row["influence"] = json!(if c.applied { "applied" } else { "rejected" });
                row["change"] = json!(c.evidence);
            }
            if let Some(previous) = presentations.insert(id, item.recommendation.clone())
                && previous != item.recommendation
            {
                return Err(SessionError::InvalidInput);
            }
        }
        if let Some(old) = entries.get(&item.recommendation) {
            if old["source"] != row["source"]
                || old["revision"] != row["revision"]
                || old["review"] != row["review"]
            {
                return Err(SessionError::StaleRevision);
            }
            if old["influence"] != "unknown" && row["influence"] != "unknown" && old != &row {
                return Err(SessionError::StaleRevision);
            }
            if old["stage"] == "presented" && row["influence"] == "unknown" {
                continue;
            }
        }
        entries.insert(item.recommendation, row);
    }
    let unique: BTreeSet<_> = presentations.values().collect();
    Ok(
        json!({"version":1,"decision":record.decision,"client":record.client,
        "lookup":match lookup {Some(1)=>"hit",Some(0)=>"no_match",_=>"unavailable"},
        "direct_observation":record.direct_observation.as_deref().filter(|s|allowed(s)),
        "presented":unique.len(),"restricted_or_missing":restricted,
        "contributions":entries.into_values().collect::<Vec<_>>()}),
    )
}
