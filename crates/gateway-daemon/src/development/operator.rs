//! Dedicated operator input. The private file is the admission boundary.
use super::*;
use crate::{cognitive_store::CognitiveStore, session_store::PostgresSessionStore, trusted_file};
use serde::Deserialize;
use std::{io::Read, path::Path};
#[cfg(target_os = "linux")]
mod ci;
mod decision;
#[cfg(target_os = "linux")]
pub use ci::{notify_ci, observe_ci};
mod repair;
pub use decision::decision_profile;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    database: String,
    account: u64,
    verifier_app: u64,
    token: String,
    git: PathBuf,
    curl: PathBuf,
    checkout: PathBuf,
    workspace: PathBuf,
    assignment: Assignment,
    capture_admission: Option<PathBuf>,
    consultation_receipt: Option<PathBuf>,
    repair_grant: Option<PathBuf>,
    decision_record: Option<PathBuf>,
    decision_grants: Option<PathBuf>,
}

impl Profile {
    fn verify(self, selected: Option<&PostgresSessionStore>) -> Result<Receipt> {
        self.assignment.validate()?;
        if self.account != self.assignment.reader_account
            || self.verifier_app != self.assignment.verifier_app
            || self.verifier_app != ACTIONS_APP
            || !self.checkout.is_absolute()
            || !self.workspace.is_absolute()
            || !self.git.is_absolute()
            || self
                .checkout
                .canonicalize()
                .map_err(|_| SessionError::Unavailable)?
                == self
                    .workspace
                    .canonicalize()
                    .map_err(|_| SessionError::Unavailable)?
        {
            return Err(SessionError::AuthorityDenied);
        }
        let source = IndependentVerifier {
            account: self.account,
            verifier_app: self.verifier_app,
            checkout: Checkout {
                root: self.checkout,
                git: self.git.clone(),
            },
            workspace: Checkout {
                root: self.workspace.clone(),
                git: self.git,
            },
            github: CurlReader::new(self.curl, Some(self.token))
                .map_err(|_| SessionError::InvalidInput)?,
        };
        let owned;
        let repository = match selected {
            Some(repo) => repo,
            None => {
                let store = CognitiveStore::connect(&self.database, self.assignment.scope.clone())?;
                owned = PostgresSessionStore::new(store)?;
                &owned
            }
        };
        let source = repair::Verifier {
            source,
            repository,
            grant: self.repair_grant.as_deref(),
        };
        match self.capture_admission {
            None => repository.assess_development(&self.assignment, &source),
            Some(path) => {
                let capture = crate::local_sessions::development_capture::Capture {
                    admission: &path,
                    workspace: &self.workspace,
                    database: &self.database,
                };
                repository.verify_and_capture(&self.assignment, &source, |receipt, observed| {
                    source.recheck(receipt.assignment(), receipt.repair())?;
                    capture.record(receipt, observed, crate::session_store::now_seconds)
                })
            }
        }
    }
}

/// No stdin, repository settings, environment overrides or client-supplied results.
pub fn verify_profile(path: &Path) -> Result<Receipt> {
    read_profile(path)?.verify(None)
}

pub(crate) fn review_profile(
    path: &Path,
    repo: &PostgresSessionStore,
    session: &gateway_application::sessions::SessionId,
    owner: &gateway_application::sessions::OwnerBinding,
) -> Result<Receipt> {
    let profile = read_profile(path)?;
    let task = &profile.assignment;
    if &task.session != session || &task.owner != owner || profile.capture_admission.is_some() {
        return Err(SessionError::AuthorityDenied);
    }
    let prior = repo.development_history(task)?;
    if prior.repair().is_some() != profile.repair_grant.is_some() {
        return Err(SessionError::AuthorityDenied);
    }
    let receipt = profile.verify(Some(repo))?;
    if prior != receipt || repo.development_history(receipt.assignment())? != receipt {
        return Err(SessionError::StaleRevision);
    }
    Ok(receipt)
}

fn read_private<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    const LIMIT: u64 = 1_048_576;
    if !path.is_absolute() {
        return Err(SessionError::InvalidInput);
    }
    let file = trusted_file::open(path, trusted_file::Policy::Private)
        .map_err(|_| SessionError::AuthorityDenied)?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SessionError::Unavailable)?;
    if bytes.len() as u64 > LIMIT {
        return Err(SessionError::LimitExceeded);
    }

    serde_json::from_slice(&bytes).map_err(|_| SessionError::InvalidInput)
}

fn read_profile(path: &Path) -> Result<Profile> {
    read_private(path)
}

// Private #479 turn metrics are advisory. Project only bounded counters
// after checking their complete owner and task binding.
fn lookup(profile: &Profile) -> Option<Value> {
    use serde_json::json;
    let task = &profile.assignment;
    let row: Value = read_private(profile.consultation_receipt.as_deref()?).ok()?;
    let m = &row["metrics"];
    let hits = u8::from(m["hit"].as_bool()?);
    let elapsed = m["lookup_ms"].as_u64()?;
    let reuse = m["reuse"].as_u64()?;
    let lessons = u8::from(m["lesson"].as_bool()?);
    if m["owner"] != json!(task.owner)
        || m["scope"] != json!(task.scope)
        || m["workspace"] != json!(profile.workspace)
        || m["issue"] != json!(format!("#{}", task.issue))
        || elapsed > 5000
        || lessons > hits
    {
        return None;
    }
    Some(
        json!({"lookups":1,"hits":hits,"hit_rate":hits,"lookup_ms":elapsed,
        "reuse":reuse,"lessons_presented":lessons}),
    )
}

/// Inspect one authorized assignment without verifying, capturing or calling GitHub.
pub fn status_profile(path: &Path, window: Option<u64>) -> Result<Value> {
    let profile = read_profile(path)?;
    status(&profile, window)
}

fn status(profile: &Profile, window: Option<u64>) -> Result<Value> {
    use crate::{local_sessions::development_capture::Capture, session_store};
    let task = &profile.assignment;
    task.validate()?;
    if profile.account != task.reader_account
        || profile.verifier_app != task.verifier_app
        || profile.verifier_app != ACTIONS_APP
    {
        return Err(SessionError::AuthorityDenied);
    }
    let retention = profile
        .capture_admission
        .as_ref()
        .map(|admission| {
            Capture {
                admission,
                workspace: &profile.workspace,
                database: &profile.database,
            }
            .retention(task)
        })
        .transpose()?;
    let mut report = session_store::learning_status(
        &profile.database,
        task,
        retention,
        window,
        session_store::now_seconds()?,
    );
    if let Some(path) = profile.repair_grant.as_deref() {
        repair::report(path, task, &mut report);
    } else if report.get("repair").is_some_and(|v| !v.is_null()) {
        report = serde_json::json!({"status":"unknown","action":"Restore repair admission","repair":"missing_or_denied","counts":null,"alert":null});
    }
    report["lookup"] = lookup(profile).unwrap_or(Value::Null);
    Ok(report)
}
