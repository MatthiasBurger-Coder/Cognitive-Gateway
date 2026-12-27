use super::*;
use crate::development::tests::assignment;
use gateway_application::sessions::development::*;

struct Source(u64);
impl ChangeVerifier for Source {
    fn observe(&self, _: &Assignment) -> Result<Checks, SessionError> {
        assert_ne!(self.0, 0, "stopped tasks must not consult CI");
        if self.0 == 1 {
            return Err(SessionError::StaleRevision);
        }
        Ok(Checks {
            ids: [1, 2, self.0],
            results: [Outcome::Verified; 3],
            workflow: Outcome::Verified,
        })
    }
}

fn completed_task(repo: &PostgresSessionStore) -> Assignment {
    let mut task = assignment();
    task.scope = repo.store.scope().clone();
    let mut end = append(&start_session(repo, "task").unwrap());
    end.next.snapshot.state = SessionState::Completed;
    let bytes = b"{}".to_vec();
    let reference = content_reference("evidence", &bytes).unwrap();
    end.next.snapshot.final_evidence = Some(reference.clone());
    end.records.push(RecordWrite {
        reference,
        kind: RecordKind::Evidence,
        bytes,
    });
    repo.append(&owner(), end).unwrap();
    task
}

#[test]
fn postgres_development_reopen_and_replay() {
    let Some(repo) = repository() else { return };
    let mut task = completed_task(&repo);
    let mut foreign = task.clone();
    foreign.owner.workspace = WorkspaceId::new("other").unwrap();
    assert!(repo.assess_development(&foreign, &Source(3)).is_err());
    assert_eq!(
        repo.assess_development(&task, &Source(1)),
        Err(SessionError::StaleRevision)
    );
    assert!(repo.development_history(&task).is_err());
    let receipt = repo.assess_development(&task, &Source(3)).unwrap();
    assert_eq!(receipt.outcome(), Outcome::Verified);
    assert_eq!(repo.archive_terminal().unwrap(), 1);
    let peer = reconnect(&repo);
    assert_eq!(peer.development_history(&task).unwrap(), receipt);
    assert_eq!(peer.assess_development(&task, &Source(3)).unwrap(), receipt);
    let row = repo
        .store
        .pool
        .get()
        .unwrap()
        .query_one(
            "SELECT revision FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
            &[
                &task.scope.as_str(),
                &format!("development-v1-{}", receipt.key()),
            ],
        )
        .unwrap();
    assert_eq!(row.get::<_, i64>(0), 1);
    assert_eq!(
        peer.assess_development(&task, &Source(4)),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(
        reconnect(&peer).development_history(&task),
        Err(SessionError::StaleRevision)
    );
    assert!(repo.assess_development(&task, &Source(3)).is_err());
    task.attempt += 1;
    repo.assess_development(&task, &Source(5)).unwrap();
    assert!(repo.assess_development(&task, &Source(1)).is_err());
    assert_eq!(
        peer.development_history(&task),
        Err(SessionError::StaleRevision)
    );
}

#[test]
fn postgres_development_stops_survive_archive_without_success() {
    const RECOVERY: &str = "CG_TEST_480_RECOVER";
    if let Ok(raw) = std::env::var(RECOVERY) {
        let expected: Receipt = serde_json::from_str(&raw).unwrap();
        let task = expected.assignment();
        let store = CognitiveStore::connect(
            &std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap(),
            task.scope.clone(),
        )
        .unwrap();
        let peer = PostgresSessionStore::new(store).unwrap();
        assert_eq!(peer.development_history(task).unwrap(), expected);
        return;
    }
    for (state, outcome) in [
        (SessionState::Cancelled, Outcome::Cancelled),
        (SessionState::Failed, Outcome::Failed),
    ] {
        let Some(repo) = repository() else { return };
        let mut task = assignment();
        task.scope = repo.store.scope().clone();
        let mut end = append(&start_session(&repo, "task").unwrap());
        end.next.snapshot.state = state;
        repo.append(&owner(), end).unwrap();
        let receipt = repo.assess_development(&task, &Source(0)).unwrap();
        assert_eq!(receipt.outcome(), outcome);
        assert!(receipt.checks().is_none());
        assert_eq!(repo.archive_terminal().unwrap(), 1);
        let child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "session_store::tests::development::postgres_development_stops_survive_archive_without_success"])
            .env(RECOVERY,serde_json::to_string(&receipt).unwrap()).output().unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{child:?}"
        );
        assert_eq!(
            reconnect(&repo).development_history(&task).unwrap(),
            receipt
        );
        assert!(
            repo.load(&task.owner, &task.session)
                .unwrap()
                .checkpoint
                .snapshot
                .final_evidence
                .is_none()
        );
    }
}

#[test]
fn postgres_development_changed_suite_cannot_reuse_a_verified_attempt() {
    let Some(repo) = repository() else { return };
    let task = completed_task(&repo);
    let original = repo.assess_development(&task, &Source(3)).unwrap();
    let mut disputed = task.clone();
    disputed.check_suite += 1;
    assert_eq!(disputed.key().unwrap(), original.key());
    assert_eq!(
        repo.assess_development(&disputed, &Source(3)),
        Err(SessionError::StaleRevision)
    );

    let peer = reconnect(&repo);
    for candidate in [&task, &disputed] {
        assert_eq!(
            peer.development_history(candidate),
            Err(SessionError::StaleRevision)
        );
    }
    // A replay of the original evidence cannot clear a disputed suite.
    assert_eq!(
        peer.assess_development(&task, &Source(3)),
        Err(SessionError::StaleRevision)
    );
    let row = peer
        .store
        .pool
        .get()
        .unwrap()
        .query_one(
            "SELECT revision, payload FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
            &[
                &task.scope.as_str(),
                &format!("development-v1-{}", original.key()),
            ],
        )
        .unwrap();
    assert_eq!(row.get::<_, i64>(0), 2);
    let entry: serde_json::Value = serde_json::from_str(row.get(1)).unwrap();
    assert_eq!(entry["quarantined"], true);
    assert_eq!(entry["receipt"], serde_json::to_value(original).unwrap());
}
