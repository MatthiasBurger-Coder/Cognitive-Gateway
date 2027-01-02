//! One operator-enrolled GitHub Actions attempt. No dispatch or session writes.
use super::*;
use crate::session_store::now_seconds;
use serde_json::json;
use std::io::Write;
mod notification;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Watch {
    profile: PathBuf,
    assignment: Assignment,
    revision: u64,
    cutoff: i64,
    expires_at: i64,
    goal_branch: Option<String>,
    automation_actor: u64,
    #[serde(default)]
    local_notification: bool,
}

impl Watch {
    fn admit(&self, profile: &Profile, now: i64) -> Result<()> {
        self.assignment.validate()?;
        if self.assignment != profile.assignment
            || self.assignment.reader_account != profile.account
            || self.assignment.verifier_app != profile.verifier_app
            || profile.verifier_app != ACTIONS_APP
            || self.revision == 0
            || self.automation_actor == 0
            || self.goal_branch.as_ref().is_some_and(|s| !branch(s))
        {
            return Err(SessionError::AuthorityDenied);
        }
        if self.cutoff <= 0
            || !(self.cutoff..self.expires_at).contains(&now)
            || self.expires_at - self.cutoff > 86400
        {
            return Err(STALE);
        }
        Ok(())
    }
}

fn branch(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Read a single pinned attempt, recheck admission and persist only a terminal disposition.
pub fn observe_ci(path: &Path) -> Result<Value> {
    observe(path, false, now_seconds, fetch_run)
}

/// Publish only to the enrolled local operator's private directory.
pub fn notify_ci(path: &Path) -> Result<Value> {
    observe(path, true, now_seconds, fetch_run)
}

fn fetch_run(profile: Profile, assignment: &Assignment) -> Result<Value> {
    let reader = CurlReader::new(profile.curl, Some(profile.token))
        .map_err(|_| SessionError::InvalidInput)?;
    current_run(&reader, assignment)
}

fn observe(
    path: &Path,
    notify: bool,
    clock: impl Fn() -> Result<i64>,
    fetch: impl FnOnce(Profile, &Assignment) -> Result<Value>,
) -> Result<Value> {
    let watch: Watch = read_private(path)?;
    if notify && !watch.local_notification {
        return Err(SessionError::AuthorityDenied);
    }
    let profile = read_profile(&watch.profile)?;
    watch.admit(&profile, clock()?)?;
    let run = fetch(profile, &watch.assignment)?;
    let latest: Watch = read_private(path)?;
    if watch != latest {
        return Err(STALE);
    }
    let profile = read_profile(&watch.profile)?;
    let now = clock()?;
    watch.admit(&profile, now)?;
    let task = &watch.assignment;
    let receipt = watch.profile.with_file_name(format!(
        "ci-{}-{}-{}.receipt",
        task.repository, task.ci_run, task.attempt
    ));
    let (mut report, notice) = assess(&watch, &run, now, &receipt)?;
    if notify {
        report["local_notification"] = match notice {
            Some(message) => json!(notification::publish(
                path, &watch, &receipt, &message, clock
            )?),
            None => json!("NOT_APPLICABLE"),
        };
    }
    Ok(report)
}

fn current_run(reader: &impl GitHubReader, t: &Assignment) -> Result<Value> {
    let api = repository_api(reader, t)?;
    let pr = api(format!("pulls/{}", t.pull))?;
    let suite = api(format!("check-suites/{}", t.check_suite))?;
    let runs = api(format!(
        "actions/workflows/{}/runs?event=pull_request&head_sha={}&per_page=1",
        t.workflow, t.head
    ))?;
    let run = &runs["workflow_runs"][0];
    let linked = |record: &Value| {
        record["pull_requests"].as_array().is_some_and(|prs| {
            prs.iter().any(|p| {
                p["number"] == t.pull && p["base"]["sha"] == t.base && p["head"]["sha"] == t.head
            })
        })
    };
    if pr["number"] != t.pull
        || pr["state"] != "open"
        || pr["base"]["repo"]["id"] != t.repository
        || pr["head"]["repo"]["id"] != t.repository
        || pr["base"]["sha"] != t.base
        || pr["head"]["sha"] != t.head
        || pr["head"]["ref"] != run["head_branch"]
        || !linked(&suite)
        || suite["id"] != t.check_suite
        || suite["repository"]["id"] != t.repository
        || suite["head_sha"] != t.head
        || suite["app"]["id"] != ACTIONS_APP
        || suite["app"]["slug"] != "github-actions"
        || suite["status"] != run["status"]
        || suite["conclusion"] != run["conclusion"]
        || !linked(run)
        || run["id"] != t.ci_run
        || run["run_attempt"] != t.attempt
        || run["check_suite_id"] != t.check_suite
        || run["workflow_id"] != t.workflow
        || run["path"] != t.workflow_path
        || run["head_sha"] != t.head
        || run["repository"]["id"] != t.repository
        || run["head_repository"]["id"] != t.repository
        || run["event"] != "pull_request"
    {
        return Err(STALE);
    }
    Ok(run.clone())
}

fn assess(w: &Watch, run: &Value, now: i64, path: &Path) -> Result<(Value, Option<Value>)> {
    let updated = timestamp(run["updated_at"].as_str().ok_or(STALE)?).ok_or(STALE)?;
    if !(w.cutoff..=now).contains(&updated) {
        return Err(STALE);
    }
    let user = |key: &str| run[key]["id"].as_u64().filter(|v| *v != 0).ok_or(STALE);
    let actor = user("triggering_actor")?;
    let original = user("actor")?;
    let head = run["head_branch"]
        .as_str()
        .filter(|s| branch(s))
        .ok_or(STALE)?;
    let terminal = match (run["status"].as_str(), run.get("conclusion")) {
        (Some("completed"), Some(Value::String(_))) => {
            conclusion(run)?;
            true
        }
        (
            Some("queued" | "in_progress" | "waiting" | "pending" | "requested"),
            Some(Value::Null),
        ) => false,
        _ => return Err(STALE),
    };
    let (decision, reason) = match w.goal_branch.as_deref() {
        _ if [actor, original].contains(&w.automation_actor) => ("NO_ACTION", "self"),
        None => ("CLARIFY", "missing_goal"),
        Some(goal) if goal != head => ("NO_ACTION", "unrelated"),
        _ if !terminal => ("MONITOR", "incomplete"),
        _ => match run["conclusion"].as_str() {
            Some("failure" | "timed_out") => ("NOTIFY", "failed"),
            Some("success") => ("NO_ACTION", "passed"),
            _ => ("CLARIFY", "inconclusive"),
        },
    };
    let task = &w.assignment;
    let report = json!({"decision":decision, "reason":reason, "attempt_key":task.key()?,
        "watch_revision":w.revision, "observed_at":now, "dispatch":false});
    let mut receipt = json!({"report":report, "assignment":task, "cutoff":w.cutoff,
        "expires_at":w.expires_at, "goal_branch":w.goal_branch, "automation_actor":w.automation_actor,
        "actor":actor, "original_actor":original, "head":head, "updated_at":updated, "conclusion":run["conclusion"]});
    let notice = if w.local_notification {
        receipt["local_notification"] = json!(true);
        if decision == "NOTIFY" {
            let message = notification::message(w, updated, &run["conclusion"])?;
            receipt["notice"] = message.clone();
            Some(message)
        } else {
            None
        }
    } else {
        None
    };
    if terminal {
        let bytes = serde_json::to_vec(&receipt).map_err(|_| SessionError::InvalidInput)?;
        if bytes.len() > 1_048_576 {
            return Err(SessionError::LimitExceeded);
        }
        match trusted_file::new_private_file(path) {
            Ok(mut file) => {
                file.write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .and_then(|_| {
                        std::fs::File::open(path.parent().unwrap()).and_then(|dir| dir.sync_all())
                    })
                    .map_err(|_| SessionError::Unavailable)?;
                return Ok((report, notice));
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(SessionError::Unavailable),
        }
    } else {
        match trusted_file::open(path, trusted_file::Policy::Private) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok((report, None)),
            _ => return Err(STALE),
        }
    }
    let mut previous: Value = read_private(path)?;
    let observed = previous["report"]["observed_at"].as_i64().ok_or(STALE)?;
    previous["report"]["observed_at"] = json!(now);
    if previous != receipt || !(updated..=now).contains(&observed) {
        return Err(STALE);
    }
    Ok((
        json!({"decision":"NO_ACTION","reason":"replay","attempt_key":task.key()?,
        "watch_revision":w.revision,"observed_at":observed,"dispatch":false}),
        notice,
    ))
}

// GitHub Actions emits whole UTC seconds. Reject offsets and invalid calendar dates.
fn timestamp(s: &str) -> Option<i64> {
    if s.len() != 20
        || !s.is_ascii()
        || !s.bytes().zip(b"0000-00-00T00:00:00Z").all(|(c, &p)| {
            if p == b'0' {
                c.is_ascii_digit()
            } else {
                c == p
            }
        })
    {
        return None;
    }
    let year = s[..4].parse::<i64>().ok()?;
    let month = s[5..7].parse::<usize>().ok()?.checked_sub(1)?;
    let day = s[8..10].parse::<i64>().ok()?;
    let hour = s[11..13].parse::<i64>().ok()?;
    let minute = s[14..16].parse::<i64>().ok()?;
    let second = s[17..19].parse::<i64>().ok()?;
    let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let lengths = [
        31,
        28 + i64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if year < 1970
        || !(1..=*lengths.get(month)?).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let years = (1970..year).map(|y| 365 + i64::from(leap(y))).sum::<i64>();
    let days = years + lengths[..month].iter().sum::<i64>() + day - 1;
    Some(((days * 24 + hour) * 60 + minute) * 60 + second)
}

#[cfg(test)]
mod tests;
