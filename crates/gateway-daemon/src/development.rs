//! Trusted operator composition only. No MCP, connector or client write route.
use crate::github_connector::{CurlReader, GitHubReader};
use gateway_application::sessions::{SessionError, development::*};
use serde_json::Value;
use std::{collections::BTreeSet, path::PathBuf, process::Command};
mod operator;
#[cfg(target_os = "linux")]
pub use operator::{notify_ci, observe_ci};
pub(crate) use operator::review_profile;
pub use operator::{decision_profile, status_profile, verify_profile};

type Result<T> = std::result::Result<T, SessionError>;
const STALE: SessionError = SessionError::StaleRevision;
// GitHub.com Actions, pinned independently of PR and workflow payloads.
const ACTIONS_APP: u64 = 15368;

/// Use a dedicated verifier checkout, outside the editing client's control.
pub struct Checkout {
    pub git: PathBuf,
    pub root: PathBuf,
}

impl Checkout {
    pub(crate) fn read(&self, args: &[&str]) -> Result<Vec<u8>> {
        if !self.root.is_absolute() || !self.git.is_absolute() {
            return Err(SessionError::InvalidInput);
        }
        let output = Command::new(&self.git)
            .current_dir(&self.root)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .args([
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.untrackedCache=false",
            ])
            .args(args)
            .output()
            .map_err(|_| SessionError::Unavailable)?;
        if !output.status.success() || !output.stderr.is_empty() {
            return Err(SessionError::Unavailable);
        }
        Ok(output.stdout)
    }

    fn verify(&self, t: &Assignment) -> Result<()> {
        self.read(&["merge-base", "--is-ancestor", &t.base, &t.head])?;
        for revision in [&t.base, &t.head] {
            let object = format!("{revision}:{}", t.workflow_path);
            if self.read(&["rev-parse", "--verify", &object])?
                != format!("{}\n", t.workflow_blob).as_bytes()
            {
                return Err(STALE);
            }
        }
        let diff = self.read(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--name-only",
            "-z",
            &t.base,
            &t.head,
            "--",
        ])?;
        let paths = std::str::from_utf8(&diff)
            .map_err(|_| STALE)?
            .split_terminator('\0')
            .collect::<BTreeSet<_>>();
        let index = self.read(&["ls-files", "-v", "-z"])?;
        if paths != t.paths.iter().map(String::as_str).collect()
            || index
                .split(|b| *b == 0)
                .any(|line| !line.is_empty() && !line.starts_with(b"H "))
            || self.read(&["rev-parse", "--show-prefix"])? != b"\n"
            || !self
                .read(&[
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--untracked-files=all",
                    "--ignore-submodules=none",
                ])?
                .is_empty()
            || self.read(&["rev-parse", "HEAD", "HEAD^{tree}"])?
                != format!("{}\n{}\n", t.head, t.tree).as_bytes()
        {
            return Err(STALE);
        }
        Ok(())
    }
}

pub struct IndependentVerifier {
    /// Configured independently of the task and authenticated via GET /user.
    pub account: u64,
    pub verifier_app: u64,
    pub workspace: Checkout,
    pub checkout: Checkout,
    pub github: CurlReader,
}

impl ChangeVerifier for IndependentVerifier {
    fn observe(&self, t: &Assignment) -> Result<Checks> {
        t.validate()?;
        if self.account != t.reader_account || self.verifier_app != t.verifier_app {
            return Err(SessionError::AuthorityDenied);
        }
        let checks = github_checks(&self.github, t)?;
        self.checkout.verify(t)?;
        self.workspace.verify(t)?;
        Ok(checks)
    }
}

#[cfg(test)]
pub(crate) mod tests;

fn repository_api<'a>(
    reader: &'a impl GitHubReader,
    t: &Assignment,
) -> Result<impl Fn(String) -> Result<Value> + 'a> {
    let get = move |path: String| -> Result<Value> {
        let raw = reader
            .get(&format!("https://api.github.com/{path}"))
            .map_err(|_| SessionError::Unavailable)?;
        serde_json::from_slice(&raw).map_err(|_| SessionError::InvalidInput)
    };
    if t.verifier_app != ACTIONS_APP || get("user".into())?["id"] != t.reader_account {
        return Err(SessionError::AuthorityDenied);
    }
    let repo = get(format!("repositories/{}", t.repository))?;
    let name = repo["full_name"].as_str().ok_or(STALE)?;
    if repo["id"] != t.repository
        || name.split('/').count() != 2
        || name.split('/').any(|p| {
            matches!(p, "" | "." | "..")
                || !p
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
    {
        return Err(STALE);
    }
    let name = name.to_owned();
    Ok(move |suffix: String| get(format!("repos/{name}/{suffix}")))
}

fn github_checks(reader: &impl GitHubReader, t: &Assignment) -> Result<Checks> {
    let api = repository_api(reader, t)?;
    let issue = api(format!("issues/{}", t.issue))?;
    let pr = api(format!("pulls/{}", t.pull))?;
    if issue["number"] != t.issue
        || issue.get("pull_request").is_some()
        || pr["number"] != t.pull
        || pr["state"] != "open"
        || pr["user"]["id"].as_u64().is_none_or(|id| id == 0)
        || pr["base"]["repo"]["id"] != t.repository
        || pr["head"]["repo"]["id"] != t.repository
        || pr["base"]["sha"] != t.base
        || pr["head"]["sha"] != t.head
        || pr["merge_commit_sha"] != t.merge
        || api(format!("git/commits/{}", t.head))?["tree"]["sha"] != t.tree
    {
        return Err(STALE);
    }

    // Default pull_request checkout tests a synthetic merge. Accept it only
    // when it represents exactly the same tree and ordered parents.
    let merge = api(format!("git/commits/{}", t.merge))?;
    if merge["sha"] != t.merge
        || merge["tree"]["sha"] != t.tree
        || merge["parents"].as_array().is_none_or(|parents| {
            parents.len() != 2 || parents[0]["sha"] != t.base || parents[1]["sha"] != t.head
        })
    {
        return Err(STALE);
    }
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
    if !linked(run)
        || run["check_suite_id"] != t.check_suite
        || run["path"] != t.workflow_path
        || run["id"] != t.ci_run
        || run["workflow_id"] != t.workflow
        || run["run_attempt"] != t.attempt
        || run["head_sha"] != t.head
        || run["repository"]["id"] != t.repository
        || run["event"] != "pull_request"
        || run["status"] != "completed"
    {
        return Err(STALE);
    }
    let suite = api(format!("check-suites/{}", t.check_suite))?;
    if !linked(&suite)
        || suite["id"] != t.check_suite
        || suite["repository"]["id"] != t.repository
        || suite["head_sha"] != t.head
        || suite["app"]["id"] != t.verifier_app
        || suite["app"]["slug"] != "github-actions"
        || suite["status"] != "completed"
        || suite["conclusion"] != run["conclusion"]
    {
        return Err(STALE);
    }
    let response = api(format!(
        "actions/runs/{}/attempts/{}/jobs?per_page=100",
        t.ci_run, t.attempt
    ))?;
    let jobs = response["jobs"].as_array().ok_or(STALE)?;
    if response["total_count"] != jobs.len() {
        return Err(STALE);
    }
    let mut ids = [0; 3];
    let mut results = [Outcome::Failed; 3];
    for (i, name) in t.jobs.iter().enumerate() {
        let mut matched = jobs.iter().filter(|j| j["name"] == *name);
        let job = matched.next().ok_or(STALE)?;
        if matched.next().is_some()
            || job["run_id"] != t.ci_run
            || job["run_attempt"] != t.attempt
            || job["head_sha"] != t.head
            || job["status"] != "completed"
        {
            return Err(STALE);
        }
        let id = job["id"].as_u64().filter(|id| *id != 0).ok_or(STALE)?;
        // Never follow a URL supplied by a job. Resolve the matching check
        // within this repository using the attempt-specific job ID.
        let check = api(format!("check-runs/{id}"))?;
        if check["id"] != id
            || check["app"]["id"] != t.verifier_app
            || check["app"]["slug"] != "github-actions"
            || check["check_suite"]["id"] != t.check_suite
            || check["head_sha"] != t.head
            || check["name"] != *name
            || check["status"] != "completed"
            || check["conclusion"] != job["conclusion"]
        {
            return Err(STALE);
        }
        ids[i] = id;
        results[i] = conclusion(job)?;
    }
    Ok(Checks {
        ids,
        results,
        workflow: conclusion(run)?,
    })
}

fn conclusion(record: &Value) -> Result<Outcome> {
    match record["conclusion"].as_str() {
        Some("success") => Ok(Outcome::Verified),
        Some("cancelled") => Ok(Outcome::Cancelled),
        Some(
            "failure" | "timed_out" | "skipped" | "action_required" | "neutral" | "stale"
            | "startup_failure",
        ) => Ok(Outcome::Failed),
        _ => Err(STALE),
    }
}
