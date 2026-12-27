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
        let receipt = repo
            .verify_and_capture(&task, &Source(0), |_, _| panic!("stopped session captured"))
            .unwrap();
        assert_eq!(receipt.outcome(), outcome);
        assert!(receipt.checks().is_none());
        #[cfg(unix)]
        verify_stopped_profile(&receipt);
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

#[cfg(unix)]
fn verify_stopped_profile(expected: &Receipt) {
    use crate::{development::verify_profile, trusted_file};
    use serde_json::json;

    let task = expected.assignment();
    let root = std::env::temp_dir().join(task.scope.as_str());
    trusted_file::create_directory(&root).unwrap();
    let workspace = root.join("workspace");
    let checkout = root.join("checkout");
    trusted_file::create_directory(&workspace).unwrap();
    trusted_file::create_directory(&checkout).unwrap();
    // Neither the external verifier nor capture admission may be needed for a stop.
    let mut profile = json!({
        "database": std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap(),
        "account": task.reader_account, "verifier_app": task.verifier_app,
        "assignment": task, "workspace": workspace, "checkout": checkout,
        "token": "test-only", "git": root.join("absent-git"), "curl": root.join("absent-curl")
    });
    let check = |name: &str, value: &serde_json::Value| {
        let path = root.join(name);
        trusted_file::create_private(&path, value.to_string().as_bytes()).unwrap();
        verify_profile(&path)
    };
    assert_eq!(&check("legacy", &profile).unwrap(), expected);
    profile["capture_admission"] = json!(root.join("absent-admission"));
    assert_eq!(&check("enabled", &profile).unwrap(), expected);
    profile["checkout"] = json!(workspace);
    assert_eq!(
        check("same-root", &profile),
        Err(SessionError::AuthorityDenied)
    );
    std::fs::remove_dir_all(root).unwrap();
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

#[cfg(unix)]
#[test]
fn postgres_development_capture_is_pending_and_replay_safe() {
    use crate::{
        local_sessions::development_capture::Capture, postgres_memory::PostgresMemoryStore,
        trusted_file,
    };
    use gateway_application::memory::{MemoryApplication, MemoryError, MemoryStore};
    use gateway_domain::{ReferenceId, memory::CurationState};
    use serde_json::json;
    use std::{cell::Cell, fs};

    const CRASH: &str = "CG481_TEST_CRASH";
    let Ok(database) = std::env::var("CG_COGNITIVE_TEST_DATABASE") else {
        return;
    };
    if let Ok(raw) = std::env::var(CRASH) {
        let task: Assignment = serde_json::from_str(&raw).unwrap();
        let root = std::env::temp_dir().join(task.scope.as_str());
        let repo = PostgresSessionStore::new(
            CognitiveStore::connect(&database, task.scope.clone()).unwrap(),
        )
        .unwrap();
        repo.verify_and_capture(&task, &Source(3), |r, t| {
            Capture {
                admission: &root.join("allowed"),
                workspace: &root,
                database: &database,
            }
            .record(r, t, now_seconds)?;
            // Lose the acknowledgement while the journal guard is still held.
            std::process::exit(81)
        })
        .unwrap();
        panic!("no capture");
    }
    let repo = repository().unwrap();
    let task = completed_task(&repo);
    let root = std::env::temp_dir().join(task.scope.as_str());
    trusted_file::create_directory(&root).unwrap();
    let selector = root.join("selector");
    trusted_file::create_private(&selector, database.as_bytes()).unwrap();
    let cp = checkpoint(&repo, "task");
    let admission = |name: &str, issuer: &str, retention: Option<u32>| {
        let mut mapping = json!({
            "repository":root, "scope":{"workspace_id":"w","project_id":"p","binding_id":"b"},
            "canonical_scope":task.scope, "principal":"operator", "session_id":"owner",
            "revision":"r1","resources":[],
            "sessions":{"enabled":true, "issuers":[issuer],"store_file":selector,
                "intent":cp.goal.intent(),"execution":cp.execution,"max_actions":3,
                "max_retries":1,"ttl_ms":60000,"consent_required":true}
        });
        if let Some(value) = retention {
            mapping["sessions"]["experience_retention_seconds"] = json!(value);
        }
        let path = root.join(name);
        let definition = json!({"schema_version":1,"mappings":[mapping]});
        trusted_file::create_private(&path, definition.to_string().as_bytes()).unwrap();
        path
    };
    let counts = || {
        let row = repo
            .database()
            .get()
            .unwrap()
            .query_one(
                "SELECT (SELECT count(*) FROM cg_memory_entries WHERE scope=$1),
                    (SELECT count(*) FROM cg_memory_decisions WHERE scope=$1)",
                &[&task.scope.as_str()],
            )
            .unwrap();
        (row.get::<_, i64>(0), row.get::<_, i64>(1))
    };
    assert_eq!(counts(), (0, 0));
    for (name, issuer, retention, expected) in [
        (
            "missing",
            "operator",
            None,
            SessionError::UnsupportedCapability,
        ),
        (
            "zero",
            "operator",
            Some(0),
            SessionError::UnsupportedCapability,
        ),
        ("denied", "other", Some(60), SessionError::AuthorityDenied),
    ] {
        let path = admission(name, issuer, retention);
        let capture = Capture {
            admission: &path,
            workspace: &root,
            database: &database,
        };
        assert_eq!(
            repo.verify_and_capture(&task, &Source(3), |r, t| capture.record(r, t, now_seconds)),
            Err(expected)
        );
    }
    let path = admission("allowed", "operator", Some(60));
    let capture = Capture {
        admission: &path,
        workspace: &root,
        database: &database,
    };
    let foreign = Capture {
        database: "foreign",
        ..capture
    };
    assert_eq!(
        repo.verify_and_capture(&task, &Source(3), |r, t| foreign.record(r, t, now_seconds)),
        Err(SessionError::ScopeDenied)
    );
    let observed = Cell::new(0);
    for offset in [-1, 60] {
        assert_eq!(
            repo.verify_and_capture(&task, &Source(3), |r, t| {
                observed.set(t);
                capture.record(r, t, || Ok(t + offset))
            }),
            Err(SessionError::StaleRevision)
        );
    }
    // Simulate the handoff clock diverging from the time at the database lock.
    for offset in [-3600, 3600] {
        assert_eq!(
            repo.verify_and_capture(&task, &Source(3), |r, t| {
                capture.record(r, t + offset, || Ok(t + offset))
            }),
            Err(SessionError::StaleRevision)
        );
    }
    let tries = Cell::new(0);
    assert_eq!(
        repo.verify_and_capture(&task, &Source(3), |_, _| {
            tries.set(tries.get() + 1);
            Err(SessionError::StorageUnavailable)
        }),
        Err(SessionError::StorageUnavailable)
    );
    assert_eq!(tries.get(), 2);
    assert_eq!(counts(), (0, 0));
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(std::thread::current().name().unwrap())
        .env(CRASH, serde_json::to_string(&task).unwrap())
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(81), "{child:?}");
    assert_eq!(counts(), (1, 1));
    let first = observed.get();
    let replay = || {
        reconnect(&repo)
            .verify_and_capture(&task, &Source(3), |r, t| {
                assert_eq!(first, t);
                capture.record(r, t, || Ok(t + 59))
            })
            .unwrap()
    };
    std::thread::scope(|s| {
        let worker = s.spawn(replay);
        assert_eq!(replay(), worker.join().unwrap());
    });
    assert_eq!(counts(), (1, 1));
    let attempts = Cell::new(0);
    let receipt = repo
        .verify_and_capture(&task, &Source(3), |r, t| {
            attempts.set(attempts.get() + 1);
            capture.record(r, t, now_seconds)?;
            if attempts.get() == 1 {
                Err(SessionError::StorageUnavailable)
            } else {
                Ok(())
            }
        })
        .unwrap();
    assert_eq!(attempts.get(), 2);
    let mut other = task.clone();
    other.attempt += 1;
    assert_eq!(
        repo.verify_and_capture(&other, &Source(4), |r, t| capture.record(r, t, now_seconds)),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(counts(), (1, 1));
    let memory = MemoryApplication::new(PostgresMemoryStore::connect(&database).unwrap());
    let id = ReferenceId::new("experience-run-task").unwrap();
    let entry = memory.store().get(&task.scope, &id).unwrap().unwrap();
    assert_eq!(entry.state, CurationState::Pending);
    assert_eq!(
        entry.record.provenance.as_str(),
        format!("development-v1-{}", receipt.key())
    );
    assert!(matches!(
        memory.eligibility_reference(&task.scope, &id, entry.record.created_at),
        Err(MemoryError::Ineligible(_))
    ));
    // Race the initial insert in another isolated scope using the same run ID.
    let second = repository().unwrap();
    let second_task = completed_task(&second);
    let mut definition: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    definition["mappings"][0]["canonical_scope"] = json!(second_task.scope);
    let second_path = root.join("second");
    trusted_file::create_private(&second_path, definition.to_string().as_bytes()).unwrap();
    let other_capture = Capture {
        admission: &second_path,
        ..capture
    };
    let barrier = std::sync::Barrier::new(2);
    let insert = || {
        let peer = reconnect(&second);
        barrier.wait();
        peer.verify_and_capture(&second_task, &Source(3), |r, t| {
            other_capture.record(r, t, now_seconds)
        })
        .unwrap()
    };
    std::thread::scope(|s| {
        let worker = s.spawn(insert);
        assert_eq!(insert(), worker.join().unwrap());
    });
    assert_eq!(memory.store().list(&second_task.scope).unwrap().len(), 1);
    assert_eq!(counts(), (1, 1));
    fs::remove_dir_all(root).unwrap();
}
