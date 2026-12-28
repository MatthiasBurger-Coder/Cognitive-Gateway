//! The host supplies a private decision, never client claims or raw traces.
use super::*;
use gateway_application::forensics::RepairDecision;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    trace_profile: PathBuf,
    failed: Assignment,
    fixed: Assignment,
    decision: RepairDecision,
    expires_at: i64,
}

impl Grant {
    fn link(&self, task: &Assignment, now: i64) -> Result<RepairLink> {
        let failed = &self.failed;
        if now >= self.expires_at || &self.fixed != task || !same_regression(failed, task) {
            return Err(SessionError::AuthorityDenied);
        }
        let [case, decision] =
            crate::local_sessions::forensic::review(&self.trace_profile, failed, &self.decision)
                .map_err(|_| SessionError::AuthorityDenied)?;
        Ok(RepairLink {
            failed_receipt: failed.key()?,
            case,
            decision,
        })
    }
}

pub(super) struct Verifier<'a> {
    pub source: IndependentVerifier,
    pub repository: &'a PostgresSessionStore,
    pub grant: Option<&'a Path>,
}

impl ChangeVerifier for Verifier<'_> {
    fn observe(&self, task: &Assignment) -> Result<Checks> {
        self.source.observe(task)
    }

    fn repair(&self, task: &Assignment) -> Result<Option<RepairLink>> {
        let Some(path) = self.grant else {
            return Ok(None);
        };
        let grant: Grant = read_private(path)?;
        let link = grant.link(task, crate::session_store::now_seconds()?)?;
        let (receipt, time) = self.repository.captured_development(&grant.failed)?;
        if time.is_none() || !link.matches(task, &receipt) {
            return Err(SessionError::InvalidState);
        }
        Ok(Some(link))
    }
}

impl Verifier<'_> {
    pub(super) fn recheck(&self, receipt: &Receipt) -> Result<()> {
        if let Some(path) = self.grant {
            let grant: Grant = read_private(path)?;
            let link = grant.link(receipt.assignment(), crate::session_store::now_seconds()?)?;
            if receipt.repair() != Some(&link) {
                return Err(SessionError::AuthorityDenied);
            }
        }
        Ok(())
    }
}

pub(super) fn report(path: &Path, task: &Assignment, report: &mut Value) {
    let current = read_private::<Grant>(path)
        .and_then(|grant| grant.link(task, crate::session_store::now_seconds()?));
    if report["counts"].is_null() {
        report["repair"] = Value::from("unknown");
    } else if current.is_ok_and(|link| report["repair"] == serde_json::json!(link)) {
        report["repair"] = Value::from("linked");
    } else {
        *report = serde_json::json!({"status":"unknown","action":"Check repair admission and linked receipts","repair":"missing_or_denied","counts":null,"alert":null});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::development::tests::assignment;
    use gateway_application::sessions::SessionState;

    struct Red(Outcome);
    impl ChangeVerifier for Red {
        fn observe(&self, _: &Assignment) -> Result<Checks> {
            Ok(Checks {
                ids: [1, 2, 3],
                results: [self.0, Outcome::Failed, Outcome::Failed],
                workflow: Outcome::Failed,
            })
        }
    }

    #[test]
    fn only_a_failed_test_in_the_same_repair_run_can_back_a_lesson() {
        let before = assignment();
        let mut after = before.clone();
        after.head = "a".repeat(40);
        after.tree = "b".repeat(40);
        after.ci_run += 1;
        after.check_suite += 1;
        let link = RepairLink {
            failed_receipt: before.key().unwrap(),
            case: "a".repeat(64),
            decision: "b".repeat(64),
        };
        let failed = |test| assess(&before, SessionState::Completed, &Red(test)).unwrap();
        assert!(!link.matches(&after, &failed(Outcome::Cancelled)));
        assert!(!link.matches(&after, &failed(Outcome::Verified)));
        let failure = failed(Outcome::Failed);
        assert!(link.matches(&after, &failure));
        assert!(!link.matches(&before, &failure));
        let mut other = after.clone();
        other.jobs[0] = "unrelated".to_owned();
        assert!(!link.matches(&other, &failure));
        after.repository += 1;
        assert!(!link.matches(&after, &failure));
        let mut raw = serde_json::to_value(failure).unwrap();
        assert!(raw.get("repair").is_none());
        raw["repair"] = serde_json::json!(link);
        assert!(
            serde_json::from_value::<Receipt>(raw)
                .unwrap()
                .validate(SessionState::Completed)
                .is_err()
        );
    }
}
