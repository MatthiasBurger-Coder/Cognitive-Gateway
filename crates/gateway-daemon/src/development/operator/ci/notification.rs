//! The private local notice is the channel record. No network or session dispatch.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn message(watch: &Watch, updated: i64, conclusion: &Value) -> Result<Value> {
    let task = &watch.assignment;
    let identity = serde_json::to_vec(&(
        "cg-ci-local-v1",
        task,
        watch.revision,
        watch.cutoff,
        watch.expires_at,
        &watch.goal_branch,
        watch.automation_actor,
        updated,
        conclusion,
    ))
    .map_err(|_| SessionError::InvalidInput)?;
    Ok(json!({
        "notification_id":format!("{:x}", Sha256::digest(identity)),
        "attempt_key":task.key()?, "watch_revision":watch.revision,
        "repository":task.repository, "pull":task.pull, "run":task.ci_run,
        "attempt":task.attempt, "updated_at":updated, "conclusion":conclusion,
        "message":"Required CI failed. Review the assigned attempt.",
        "task_dispatch":false
    }))
}

pub(super) fn publish(
    path: &Path,
    expected: &Watch,
    receipt: &Path,
    message: &Value,
    clock: impl Fn() -> Result<i64>,
) -> Result<&'static str> {
    let record: Value = read_private(receipt)?;
    if record["notice"] != *message || record["report"]["decision"] != "NOTIFY" {
        return Err(STALE);
    }
    let bytes = serde_json::to_vec(message).map_err(|_| SessionError::InvalidInput)?;
    let target = receipt.with_extension("notice");
    let now = clock()?;
    let profile = read_profile(&expected.profile)?;
    let current: Watch = read_private(path)?;
    if current != *expected || !current.local_notification {
        return Err(SessionError::AuthorityDenied);
    }
    current.admit(&profile, now)?;
    if record["report"]["observed_at"]
        .as_i64()
        .is_none_or(|observed| observed > now)
    {
        return Err(STALE);
    }

    // Exclusive create is also the claim. An uncertain write is never retried
    // over an existing entry, even when it contains only a partial message.
    let unknown = |_| SessionError::OutcomeUnknown;
    let (file, status) = match trusted_file::new_private_file(&target) {
        Ok(mut file) => {
            file.write_all(&bytes).map_err(unknown)?;
            (file, "PUBLISHED")
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let mut file =
                trusted_file::open(&target, trusted_file::Policy::Private).map_err(unknown)?;
            let mut saved = Vec::new();
            Read::by_ref(&mut file)
                .take(bytes.len() as u64 + 1)
                .read_to_end(&mut saved)
                .map_err(unknown)?;
            if saved != bytes {
                return Err(SessionError::OutcomeUnknown);
            }
            (file, "ALREADY_PRESENT")
        }
        Err(_) => return Err(SessionError::StorageUnavailable),
    };
    file.sync_all().map_err(unknown)?;
    std::fs::File::open(target.parent().ok_or(SessionError::InvalidInput)?)
        .and_then(|dir| dir.sync_all())
        .map_err(unknown)?;
    Ok(status)
}
