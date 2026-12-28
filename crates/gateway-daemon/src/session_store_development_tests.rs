use super::*;
use crate::development::tests::assignment;
use gateway_application::sessions::development::*;

#[path = "session_store_attempt_tests.rs"]
mod repair_attempts;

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
    named_task(repo, "task")
}

fn named_task(repo: &PostgresSessionStore, name: &str) -> Assignment {
    let mut task = assignment();
    task.session = SessionId::new(name).unwrap();
    task.run = RunId::new(format!("run-{name}")).unwrap();
    task.scope = repo.store.scope().clone();
    let mut end = append(&start_session(repo, name).unwrap());
    end.next.snapshot.state = SessionState::Completed;
    let bytes = b"{}".to_vec();
    let reference = content_reference(&format!("evidence-{name}"), &bytes).unwrap();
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
        let status = learning_status(
            &std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap(),
            &task,
            Some(60),
            Some(1),
            now_seconds().unwrap(),
        );
        assert_eq!(status["status"], "zero_eligible");
        assert!(status["alert"].is_null());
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
fn qualify_development_cli() -> bool {
    std::env::var("CG_TEST_DEVELOPMENT_CLI").as_deref() == Ok("1")
}

#[cfg(unix)]
fn status_binary() -> Option<std::path::PathBuf> {
    if qualify_development_cli() {
        Some(crate::local_sessions::qualification_bin_dir().join("cg-verify-development"))
    } else {
        std::env::var_os("CG_485_STATUS_BIN").map(Into::into)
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
        let receipt = verify_profile(&path);
        if qualify_development_cli() {
            let output = std::process::Command::new(status_binary().unwrap())
                .arg(&path)
                .output()
                .unwrap();
            if let Ok(stopped) = &receipt {
                assert_eq!(output.status.code(), Some(1));
                assert_eq!(
                    String::from_utf8(output.stdout).unwrap().trim(),
                    format!("{} {:?}", stopped.key(), stopped.outcome())
                );
            } else {
                assert_eq!(output.status.code(), Some(2));
                assert!(output.stdout.is_empty());
            }
        }
        receipt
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
    let status = |when, window| learning_status(&database, &task, Some(60), window, when);
    assert_eq!(status(now_seconds().unwrap(), Some(1))["status"], "idle");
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
    // A healthy verifier with no consumer at all. No failure event is needed.
    repo.assess_development(&task, &Source(3)).unwrap();
    let completion = repo.captured_development(&task).unwrap().1.unwrap();
    let waiting = status(completion + 9, Some(10));
    assert_eq!(waiting["status"], "awaiting_capture");
    assert!(waiting["alert"].is_null());
    let stopped = status(completion + 10, Some(10));
    assert_eq!(stopped["status"], "capture_stalled");
    assert_eq!(stopped["alert"], status(completion + 11, Some(10))["alert"]);
    assert_eq!(status(completion - 1, Some(1))["status"], "unknown");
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
    let t = observed.get();
    for window in [Some(0), None] {
        let missing = status(t + 20, window);
        assert_eq!(missing["status"], "unknown");
        assert!(missing["alert"].is_null());
    }
    let before = status(t + 9, Some(10));
    assert_eq!(before["status"], "capture_failed");
    assert!(before["alert"].is_null());
    let stuck = status(t + 10, Some(10));
    assert_eq!(stuck["status"], "capture_stalled");
    assert_eq!(stuck["alert"]["stage"], "capture");
    assert_eq!(stuck["alert"], status(t + 11, Some(10))["alert"]);
    assert_eq!(stuck["counts"]["verified"], 1);
    assert_eq!(stuck["counts"]["captured"], 0);
    assert_eq!(stuck["counts"]["capture_failures"], 10);
    assert_eq!(stuck["last_progress"], t);
    assert_eq!(stuck["last_verified_revision"], 2);
    let disabled = learning_status(&database, &task, None, Some(1), t + 20);
    assert_eq!(disabled["status"], "capture_disabled");
    assert!(disabled["alert"].is_null());
    let read_only = format!("{database} options='-c default_transaction_read_only=on'");
    assert_eq!(
        learning_status(&read_only, &task, Some(60), Some(1), t + 20)["status"],
        "writes_denied"
    );
    if let Ok(admin) = std::env::var("CG_TEST_ADMIN_DATABASE") {
        assert_eq!(
            learning_status(&admin, &task, Some(60), Some(1), t + 20)["status"],
            "wrong_schema"
        );
    }
    let outage = learning_status(
        "host=127.0.0.1 port=1 sslmode=disable",
        &task,
        Some(60),
        Some(1),
        t + 20,
    );
    assert_eq!(outage["status"], "store_unavailable");
    assert!(outage["counts"].is_null());
    let mut foreign_task = task.clone();
    foreign_task.owner.workspace = WorkspaceId::new("other").unwrap();
    assert_eq!(
        learning_status(&database, &foreign_task, Some(60), Some(1), t + 20)["status"],
        "idle"
    );

    let turn = root.join("turn");
    let profile = root.join("operator");
    let metrics = json!({"issue":"#480","scope":task.scope,"workspace":root,"owner":task.owner,
        "hit":true,"lookup_ms":37,"lesson":true,"reuse":2});
    let config = json!({"database":database,"account":task.reader_account,"verifier_app":task.verifier_app,
        "token":"private-token","git":"/missing","curl":"/missing","workspace":root,"checkout":root.join("other"),
        "assignment":task,"capture_admission":path,"consultation_receipt":turn});
    trusted_file::create_private(
        &turn,
        json!({"metrics":metrics,"context":"private prompt/code"})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    trusted_file::create_private(&profile, config.to_string().as_bytes()).unwrap();
    let probe = || {
        let report = crate::development::status_profile(&profile, Some(1)).unwrap();
        let data = report.to_string();
        for secret in [
            "private-token",
            "private prompt",
            "password",
            root.to_str().unwrap(),
            task.scope.as_str(),
        ] {
            assert!(!data.contains(secret));
        }
        if let Some(binary) = status_binary() {
            let output = std::process::Command::new(binary)
                .arg("--status")
                .arg(&profile)
                .arg("1")
                .output()
                .unwrap();
            assert!(output.status.success() && output.stderr.is_empty());
            let actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(actual, report);
        }
        report
    };
    let report = probe();
    assert_eq!(report["status"], "capture_stalled");
    assert_eq!(
        report["lookup"],
        json!({"lookups":1,"hits":1,"hit_rate":1,"lookup_ms":37,
        "reuse":2,"lessons_presented":1})
    );
    let mut unrelated = metrics.clone();
    let record = root.join("decision");
    let grants = root.join("grants");
    let receipt = "b".repeat(64);
    let decision = "c".repeat(64);
    let item = json!({"recommendation":"d".repeat(64),"source":"e".repeat(64),"revision":"f".repeat(64),"presentation":"1".repeat(64)});
    let record_value = json!({"task":task.key().unwrap(),"decision":decision,"receipt":receipt,"client":"pi",
        "observations":[item,item,{"recommendation":"2".repeat(64),"source":"e".repeat(64),"revision":"f".repeat(64),"presentation":"3".repeat(64)}],
        "changes":[{"decision":decision,"presentation":"1".repeat(64),"evidence":"4".repeat(64),"applied":true}]});
    let mut permission = json!({"task":task.key().unwrap(),"decision":decision,"expires_at":now_seconds().unwrap()+1000,
        "display":true,"export":true,"references":(["d","e","f","1","2","3","4"].map(|v|v.repeat(64)))});
    trusted_file::create_private(&record, record_value.to_string().as_bytes()).unwrap();
    trusted_file::create_private(&grants, permission.to_string().as_bytes()).unwrap();
    let mut selected = config.clone();
    selected["decision_record"] = json!(record);
    selected["decision_grants"] = json!(grants);
    fs::write(&profile, selected.to_string()).unwrap();
    fs::write(
        &turn,
        json!({"metrics":metrics,"key":receipt,"context":"private prompt"}).to_string(),
    )
    .unwrap();
    let read_decision = |export| crate::development::decision_profile(&profile, export);
    let view = read_decision(false).unwrap();
    assert_eq!(view["presented"], 2);
    assert_eq!(view["contributions"][0]["influence"], "unknown");
    assert_eq!(view["contributions"][1]["influence"], "applied");
    assert!(!view.to_string().contains("private"));
    if let Some(binary) = status_binary() {
        for flag in ["--explain", "--export-decision"] {
            let out = std::process::Command::new(&binary)
                .arg(flag)
                .arg(&profile)
                .output()
                .unwrap();
            assert!(out.status.success());
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
                view
            );
        }
    }
    let mut rejected = record_value.clone();
    rejected["client"] = json!("codex");
    rejected["changes"][0]["applied"] = json!(false);
    fs::write(&record, rejected.to_string()).unwrap();
    assert_eq!(
        read_decision(false).unwrap()["contributions"][1]["influence"],
        "rejected"
    );
    let mut no_match = metrics.clone();
    no_match["hit"] = json!(false);
    no_match["lesson"] = json!(false);
    fs::write(&turn, json!({"metrics":no_match,"key":receipt}).to_string()).unwrap();
    assert_eq!(read_decision(false).unwrap()["lookup"], "no_match");
    fs::write(&turn, "{}").unwrap();
    assert_eq!(read_decision(false).unwrap()["lookup"], "unavailable");
    fs::write(&turn, json!({"metrics":metrics,"key":receipt}).to_string()).unwrap();
    permission["references"] = json!([]);
    fs::write(&grants, permission.to_string()).unwrap();
    let redacted = read_decision(true).unwrap();
    assert_eq!(redacted["contributions"], json!([]));
    assert!(!redacted.to_string().contains(&"e".repeat(64)));
    permission["export"] = json!(false);
    fs::write(&grants, permission.to_string()).unwrap();
    assert_eq!(read_decision(true), Err(SessionError::AuthorityDenied));
    fs::write(&profile, config.to_string()).unwrap();
    unrelated["owner"]["project"] = json!("foreign");
    fs::write(&turn, json!({"metrics":unrelated}).to_string()).unwrap();
    assert!(probe()["lookup"].is_null());
    assert_eq!(counts(), (0, 0));
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(std::thread::current().name().unwrap())
        .env(CRASH, serde_json::to_string(&task).unwrap())
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(81), "{child:?}");
    assert_eq!(counts(), (1, 1));
    let lost = probe();
    assert_eq!(lost["status"], "acknowledgement_unconfirmed");
    assert_eq!(lost["counts"]["captured"], 1);
    assert_eq!(lost["counts"]["pending"], 1);
    assert!(lost["alert"].is_null());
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
    let recovered = probe();
    assert_eq!(recovered["status"], "pending_review");
    assert_eq!(recovered["counts"]["capture_failures"], 10);
    assert_eq!(recovered["memory_revision"], 1);
    assert!(status(t + 20, Some(10))["alert"].is_null());
    assert_eq!(probe(), recovered);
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
    // Retain a legacy, undated verification without inventing capture progress.
    let undated = named_task(&second, "legacy");
    let receipt = second.assess_development(&undated, &Source(3)).unwrap();
    second
        .store
        .transact(
            &format!("development-v1-{}", receipt.key()),
            &json!({}),
            |entry| -> Result<_, SessionError> {
                entry.as_object_mut().unwrap().remove("observed_at");
                Ok(())
            },
        )
        .unwrap();
    let missing = learning_status(&database, &undated, Some(60), Some(1), t + 20);
    assert_eq!(missing["status"], "unknown");
    assert!(missing["alert"].is_null());
    assert_eq!(counts(), (1, 1));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn postgres_development_review_conflict_restart_and_supersession() {
    review_fixture(false, false)
}

#[cfg(unix)]
#[test]
fn postgres_development_lesson_dependencies_survive_restart() {
    review_fixture(true, false)
}

#[cfg(unix)]
#[test]
fn postgres_development_learning_erasure() {
    if qualify_development_cli() {
        // The coverage gate must use the disposable host and the active Cargo build.
        std::env::var("CG_COGNITIVE_TEST_CONTAINER").expect("disposable PostgreSQL container");
        std::env::var("CG_COGNITIVE_TEST_DATABASE").expect("disposable PostgreSQL database");
        assert!(std::env::var_os("CG_QUALIFICATION_BIN_DIR").is_none());
    }
    if qualify_development_cli() || std::env::var("CG_TEST_ERASURE").as_deref() == Ok("1") {
        review_fixture(true, true);
    }
}

#[cfg(unix)]
fn capture_repair(repo: &PostgresSessionStore, fixed: &Assignment, root: &std::path::Path) {
    use crate::{
        development::{status_profile, verify_profile},
        trusted_file::create_private,
    };
    use gateway_application::observation::{Client, ObservationContext};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::fs;

    struct Failed;
    impl ChangeVerifier for Failed {
        fn observe(&self, _: &Assignment) -> Result<Checks, SessionError> {
            Ok(Checks {
                ids: [7, 8, 9],
                results: [Outcome::Failed; 3],
                workflow: Outcome::Failed,
            })
        }
    }

    let mut failed = fixed.clone();
    use crate::development::tests::run_git;
    let workspace = root.join("workspace");
    failed.head = run_git(&workspace, &["rev-parse", "HEAD^"]);
    failed.tree = run_git(&workspace, &["rev-parse", "HEAD^^{tree}"]);
    failed.ci_run += 1;
    failed.check_suite += 1;
    let responses = root.join("responses");
    let mut api: Value = serde_json::from_slice(&fs::read(&responses).unwrap()).unwrap();
    let step = "regression test";
    for (task, id, result) in [(&failed, 7, "failure"), (fixed, 1, "success")] {
        api[format!("actions/jobs/{id}")] = json!({"id":id,"run_id":task.ci_run,"run_attempt":task.attempt,
            "head_sha":task.head,"name":task.jobs[0],"status":"completed","conclusion":result,
            "steps":[{"name":step,"status":"completed","conclusion":result}]});
    }
    fs::write(&responses, api.to_string()).unwrap();
    let binding = ObservationContext::binding(&failed, Client::Pi).unwrap();
    let mut event = json!({"context":{"binding":binding,"instance":1,"request":1,"attempt":failed.attempt},
        "span":1,"operation":"delivery","sequence":1});
    let start = event.to_string();
    event["sequence"] = json!(2);
    event["elapsed_us"] = json!(10);
    event["outcome"] = json!("timeout");
    let bytes = format!("{start}\n{event}\n");
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let case = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&("cg.case.v1", binding, &digest)).unwrap())
    );
    let trace = root.join("trace");
    create_private(&trace, bytes.as_bytes()).unwrap();
    let trace_profile = root.join("trace-profile");
    let expires = now_seconds().unwrap() + 600;
    let admission = root.join("admission");
    let view = json!({"version":1,"assignment":failed,"client":"pi","admission":admission,
        "workspace":root.join("workspace"),"trace":trace,"trace_sha256":digest,"expires_at":expires,"revoked":false});
    create_private(&trace_profile, view.to_string().as_bytes()).unwrap();
    let id = |i: u32| format!("{i:064x}");
    let grant = root.join("grant");
    let mut value = json!({"trace_profile":trace_profile,"failed":failed,"fixed":fixed,"expires_at":expires,
        "decision":{"version":1,"client":"pi","trace_sha256":digest,"case_ref":case,
        "product":{"reviewer":1,"evidence":id(1)},"engineering":{"reviewer":2,"evidence":id(2)},
        "qa":{"reviewer":3,"evidence":id(3)},"hypotheses":[id(4),id(5)],"counterevidence":id(6),
        "regression":format!("{:x}",Sha256::digest(step)),"rca":id(8),"repair":id(9),"confirmed":true,"approved":true}});
    create_private(&grant, value.to_string().as_bytes()).unwrap();
    let review = root.join("first.json");
    let mut profile: Value = serde_json::from_slice(&fs::read(&review).unwrap()).unwrap();
    profile["repair_grant"] = json!(grant);
    fs::write(&review, profile.to_string()).unwrap();
    profile["capture_admission"] = json!(admission);
    let path = root.join("verify");
    create_private(&path, profile.to_string().as_bytes()).unwrap();
    assert!(verify_profile(&path).is_err());
    let report = || status_profile(&path, None).unwrap();
    assert!(report()["counts"].is_null());
    repo.assess_development(&failed, &Failed).unwrap();
    let receipt = verify_profile(&path).unwrap();
    assert_eq!(receipt.repair().unwrap().case, case);
    assert_eq!(verify_profile(&path).unwrap(), receipt);
    assert_eq!(report()["counts"]["captured"], 1);
    assert_eq!(report()["repair"], "linked");
    let current = value.to_string();
    value["expires_at"] = json!(0);
    fs::write(&grant, value.to_string()).unwrap();
    assert!(report()["counts"].is_null());
    assert!(verify_profile(&path).is_err());
    fs::write(&grant, current).unwrap();
}

#[cfg(unix)]
fn review_fixture(chain: bool, erase: bool) {
    use crate::{
        codex_workspace::admit_local, local_sessions::development_capture::Capture, trusted_file,
    };
    use serde_json::{Value, json};
    let Some(repo) = repository() else { return };
    let database = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let root = std::env::temp_dir().join(repo.store.scope().as_str());
    trusted_file::create_directory(&root).unwrap();
    let workspace = root.join("workspace");
    let checkout = root.join("checkout");
    let (mut git, _) = crate::development::tests::git_fixture(&workspace);
    git.jobs[0] = "quality (application)".into();
    if chain && !erase {
        use crate::development::tests::run_git;
        let regression = || std::fs::read_to_string(workspace.join("file")).unwrap() == "fixed";
        assert!(!regression());
        std::fs::write(workspace.join("file"), "fixed").unwrap();
        run_git(&workspace, &["commit", "-am", "fix regression"]);
        assert!(regression());
        git.head = run_git(&workspace, &["rev-parse", "HEAD"]);
        git.tree = run_git(&workspace, &["rev-parse", "HEAD^{tree}"]);
    }
    assert!(
        Command::new("git")
            .args(["clone", "--quiet"])
            .arg(&workspace)
            .arg(&checkout)
            .status()
            .unwrap()
            .success()
    );
    let curl = root.join("fixture-curl");
    std::fs::write(
        root.join("responses"),
        crate::development::tests::github_fixture(&git).to_string(),
    )
    .unwrap();
    std::fs::write(
        &curl,
        r#"#!/usr/bin/python3
import json,sys,os
sys.stdin.read()
key=sys.argv[-1].removeprefix('https://api.github.com/').removeprefix('repos/team/project/')
with open(os.path.join(os.path.dirname(__file__),'responses')) as f:
    print(json.dumps(json.load(f)[key]))
print('200',end='')
"#,
    )
    .unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut profiles = json!({});
    let names = ["first", "second", "third", "fourth", "replacement"];
    let tasks: Vec<_> = names.into_iter().take(if chain {5} else {4}).map(|name|{
        let mut t=named_task(&repo,name);
        t.base=git.base.clone();
        t.head=git.head.clone();
        t.tree=git.tree.clone();
        t.workflow_blob=git.workflow_blob.clone();
        t.jobs=git.jobs.clone();
        let profile=root.join(format!("{name}.json"));
        let value=json!({"assignment":t,"database":database,"git":"/usr/bin/git","curl":curl,"account":t.reader_account,
            "token":"test-only","verifier_app":t.verifier_app,"workspace":workspace,"checkout":checkout});
        trusted_file::create_private(&profile,value.to_string().as_bytes()).unwrap();
        profiles[name]=json!(profile);
        t
    }).collect();
    let task = &tasks[0];
    let db = root.join("store");
    trusted_file::create_private(&db, database.as_bytes()).unwrap();
    let signer = root.join("review.pem");
    assert!(
        Command::new("openssl")
            .args(["genpkey", "-algorithm", "ED25519", "-out"])
            .arg(&signer)
            .status()
            .unwrap()
            .success()
    );
    let public = Command::new("openssl")
        .args(["pkey", "-in"])
        .arg(&signer)
        .args(["-pubout", "-outform", "DER"])
        .output()
        .unwrap();
    assert!(public.status.success());
    let public_key = &public.stdout[public.stdout.len() - 32..];
    let cp = checkpoint(&repo, "first");
    let binding = json!({"workspace_id":"w","project_id":"p","binding_id":"b"});
    let mut config = json!({"schema_version":1,"mappings":[{"repository":workspace,"scope":binding,
        "canonical_scope":task.scope,"principal":"operator","session_id":"owner","revision":"r1","resources":[],
        "sessions":{"enabled":true,"issuers":["operator"],"store_file":db,"intent":cp.goal.intent(),
        "execution":cp.execution,"max_actions":3,"max_retries":1,"ttl_ms":60000,"consent_required":true,
        "experience_retention_seconds":600,"experience_review":{"policy":task.policy,"reviewer":"curator",
        "public_key":public_key,"reviews":[],"development_profiles":profiles,"recall":true}}}]});
    let path = root.join("admission");
    trusted_file::create_private(&path, config.to_string().as_bytes()).unwrap();
    let capture = Capture {
        admission: &path,
        workspace: &workspace,
        database: &database,
    };
    for task in &tasks {
        if chain && !erase && task == &tasks[0] {
            capture_repair(&repo, task, &root);
            continue;
        }
        repo.verify_and_capture(task, &Source(3), |r, t| capture.record(r, t, now_seconds))
            .unwrap();
    }
    repair_attempts::bind_repair(&repo, &tasks[1]);
    let pair = json!({"worktree":format!("{:064x}",10),"failed":format!("{:064x}",1),
        "repaired":format!("{:064x}",2),"risk":"missing_validation"});
    config["mappings"][0]["sessions"]["experience_review"]["current_repairs"] =
        json!({"second":pair});
    let invoke = |path: &std::path::Path, index: usize, decision: &str| {
        let root = workspace.to_str().unwrap();
        let (_, app) = admit_local(
            path.to_str().unwrap(),
            root,
            root,
            "owner",
            "operator",
            &binding,
        )
        .unwrap();
        app.operator(&tasks[index].session, &task.owner.principal, decision, None)
    };
    let installed = |i: usize| {
        let request = root.join("request.json");
        std::fs::write(&request,json!({"session_id":tasks[i].session,"issuer":"operator","decision":"inspect-experience"}).to_string()).unwrap();
        let output = Command::new(crate::local_sessions::qualification_bin_dir().join("cg-local"))
            .args([
                "--client-name",
                "codex",
                "--client-version",
                "1.0",
                "--principal",
                "operator",
                "--workspace",
                "w",
                "--project",
                "p",
                "--binding",
                "b",
                "--session",
                "owner",
                "--operation",
                "session.authority",
                "--admission",
            ])
            .arg(&path)
            .arg("--cwd")
            .arg(&workspace)
            .arg("--repository")
            .arg(&workspace)
            .arg("--request")
            .arg(request)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
    };
    let run = |i, decision: &str| invoke(&path, i, decision);
    let recall = |expected: bool| {
        let probe = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/scripts/lesson_reuse.py");
        let status = Command::new("python3")
            .args(["-IB"])
            .arg(probe)
            .arg(&path)
            .arg(crate::local_sessions::qualification_bin_dir())
            .arg(expected.to_string())
            .status()
            .unwrap();
        assert!(status.success());
    };
    let inspect = |i| run(i, "inspect-experience").unwrap();
    let apply = |i| run(i, "curate-experience");
    let review = |config: &mut Value, i: usize, action: &str, next: Value, parents: Vec<Value>| {
        let alternative = if chain {
            "same-job"
        } else {
            tasks[i].session.as_str()
        };
        let mut statement = json!({"target":inspect(i)["target"],"task":"github-11-480","alternative":alternative,"action":action,"successor":next});
        if !parents.is_empty() {
            statement["depends_on"] = json!(parents);
        }
        if (chain || i == 1) && action == "Validate" {
            use sha2::{Digest, Sha256};
            let constraints = if chain && i != 1 {
                format!("{:x}", Sha256::digest(format!("constraint-{i}")))
            } else {
                format!("{:x}", Sha256::digest(br#"["No push"]"#))
            };
            if i == 1 {
                statement["prevention"] = pair.clone();
            }
            statement["lesson"] = json!({"module":"file","constraints_digest":constraints,
                "test":tasks[i].jobs[0],"checks":[1,2,3]});
        }
        let input = root.join("statement.json");
        std::fs::write(&input, statement.to_string()).unwrap();
        let signature = Command::new("openssl")
            .args(["pkeyutl", "-sign", "-rawin", "-inkey"])
            .arg(&signer)
            .arg("-in")
            .arg(input)
            .output()
            .unwrap();
        assert!(signature.status.success());
        config["mappings"][0]["sessions"]["experience_review"]["reviews"]
            .as_array_mut()
            .unwrap()
            .push(json!({"statement":statement,"signature":signature.stdout}));
        std::fs::write(&path, config.to_string()).unwrap();
    };
    let sign = |config: &mut Value, i, action: &str, next| review(config, i, action, next, vec![]);
    if chain {
        // first -> second -> third, plus an independent control.
        sign(&mut config, 0, "Validate", Value::Null);
        apply(0).unwrap();
        let original = installed(0)["lesson_reference"].clone();
        if !erase {
            let grant = root.join("grant");
            let previous = std::fs::read(&grant).unwrap();
            std::fs::write(&grant, b"{}").unwrap();
            assert!(installed(0).get("lesson").is_none());
            std::fs::write(&grant, previous).unwrap();
            assert!(installed(0)["lesson"].is_object());
        }
        assert_eq!(original["pin"]["revision"], 2);
        let mut stale = original.clone();
        stale["pin"]["eligibility_version"] = json!(999);
        review(&mut config, 1, "Validate", Value::Null, vec![stale]);
        assert_eq!(apply(1), Err(SessionError::StaleRevision));
        let mut foreign = original.clone();
        foreign["pin"]["scope"] = json!("foreign");
        review(&mut config, 1, "Validate", Value::Null, vec![foreign]);
        assert_eq!(apply(1), Err(SessionError::ScopeDenied));
        let mut missing = original.clone();
        missing["session"] = json!("missing-session");
        review(&mut config, 1, "Validate", Value::Null, vec![missing]);
        assert!(apply(1).is_err());
        assert_eq!(inspect(1)["state"], "Pending");
        review(
            &mut config,
            1,
            "Validate",
            Value::Null,
            vec![original.clone()],
        );
        apply(1).unwrap();
        let second = installed(1);
        assert_eq!(second["lesson"]["risk"], "missing_validation");
        let middle = second["lesson_reference"].clone();
        review(&mut config, 2, "Validate", Value::Null, vec![middle]);
        apply(2).unwrap();
        sign(&mut config, 3, "Validate", Value::Null);
        apply(3).unwrap();
        assert!(installed(2)["lesson"].is_object());
        if erase {
            let other = repository().unwrap();
            let control = named_task(&other, "first");
            let mut unrelated = config.clone();
            unrelated["mappings"][0]["canonical_scope"] = json!(control.scope);
            let second = root.join("other");
            trusted_file::create_private(&second, unrelated.to_string().as_bytes()).unwrap();
            let other_capture = Capture {
                admission: &second,
                ..capture
            };
            other
                .verify_and_capture(&control, &Source(3), |r, t| {
                    other_capture.record(r, t, now_seconds)
                })
                .unwrap();
            let phase = |name: &str| {
                let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tests/scripts/learning_erasure.py");
                assert!(
                    Command::new("python3")
                        .arg("-IB")
                        .arg(script)
                        .arg(&path)
                        .arg(crate::local_sessions::qualification_bin_dir())
                        .arg(name)
                        .status()
                        .unwrap()
                        .success()
                );
            };
            let mut client = repo.database().get().unwrap();
            let tables = ["cg_memory_entries", "cg_verified_executions"];
            let backup = |client: &mut postgres::Client, scope: &str| {
                tables.map(|table| {
                    let sql = format!(
                        "SELECT coalesce(json_agg(t ORDER BY row_to_json(t)::text)::text,'[]')
                         FROM {table} t WHERE scope=$1"
                    );
                    client
                        .query_one(&sql, &[&scope])
                        .unwrap()
                        .get::<_, String>(0)
                })
            };
            let before = backup(&mut client, task.scope.as_str());
            let retained = backup(&mut client, control.scope.as_str());
            assert_ne!(retained[0], "[]");
            phase("interrupt");
            let denied = || {
                assert!(run(1, "inspect-experience").is_err());
                assert!(apply(1).is_err());
                assert!(
                    repo.verify_and_capture(task, &Source(3), |r, t| capture.record(
                        r,
                        t,
                        now_seconds
                    ))
                    .is_err()
                );
            };
            denied();
            assert_eq!(backup(&mut client, task.scope.as_str()), before);
            phase("resume");
            assert_eq!(backup(&mut client, task.scope.as_str()), ["[]", "[]"]);
            for (table, data) in tables.into_iter().zip(&before) {
                let sql = format!(
                    "INSERT INTO {table} SELECT * FROM
                    json_populate_recordset(NULL::{table},$1::text::json)"
                );
                client.execute(&sql, &[data]).unwrap();
            }
            assert_eq!(backup(&mut client, task.scope.as_str()), before);
            denied();
            phase("restore");
            denied();
            assert_eq!(backup(&mut client, task.scope.as_str()), ["[]", "[]"]);
            assert_eq!(backup(&mut client, control.scope.as_str()), retained);
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        recall(true);
        let previous = root.join("previous");
        trusted_file::create_private(&previous, config.to_string().as_bytes()).unwrap();
        // Expire only the root in this disposable projection. Keep every
        // signed approval and both descendants unchanged across a restart.
        let mut client = repo.database().get().unwrap();
        let id = original["pin"]["id"].as_str().unwrap();
        let raw: String = client
            .query_one(
                "SELECT record_json FROM cg_memory_entries WHERE scope=$1 AND id=$2",
                &[&task.scope.as_str(), &id],
            )
            .unwrap()
            .get(0);
        let mut expired = gateway_domain::memory::ExperienceRecord::from_json(&raw).unwrap();
        let past = gateway_domain::UnixTimestamp::new(now_seconds().unwrap() - 1);
        expired.valid_from = past;
        expired.expires_at = past;
        let mut set_record = |record: &str| {
            assert_eq!(
                client
                    .execute(
                        "UPDATE cg_memory_entries SET record_json=$3 WHERE scope=$1 AND id=$2",
                        &[&task.scope.as_str(), &id, &record],
                    )
                    .unwrap(),
                1
            );
        };
        set_record(&expired.to_json().unwrap());
        for i in [1, 2] {
            let check = installed(i);
            assert!(check["dependency_error"].is_string());
            assert!(check.get("lesson").is_none());
        }
        assert!(installed(3)["lesson"].is_object());
        set_record(&raw);

        // Access to the root's independent evidence is withdrawn.
        let mut restricted = config.clone();
        restricted["mappings"][0]["sessions"]["experience_review"]["development_profiles"]
            .as_object_mut()
            .unwrap()
            .remove("first");
        std::fs::write(&path, restricted.to_string()).unwrap();
        assert_eq!(installed(2)["dependency_error"], "CG_POLICY_DENIED");
        assert!(installed(3)["lesson"].is_object());
        std::fs::write(&path, config.to_string()).unwrap();
        // A changed generation alone invalidates the signed parent pin.
        client.execute(
            "UPDATE cg_memory_entries SET eligibility_version=eligibility_version+1 WHERE scope=$1 AND id=$2",
            &[&task.scope.as_str(), &id],
        ).unwrap();
        assert_eq!(installed(2)["dependency_error"], "CG_STALE_REVISION");
        sign(&mut config, 0, "Invalidate", Value::Null);
        apply(0).unwrap();
        let revoked = installed(0);
        assert_eq!(revoked["state"], "Invalidated");
        assert_eq!(
            revoked["target"]["snapshot"],
            original["pin"]["source_snapshot"]
        );
        for i in [1, 2] {
            let stale = installed(i);
            assert_eq!(stale["state"], "Validated");
            assert_eq!(stale["eligible"], false);
            assert!(stale["dependency_error"].is_string());
            assert!(stale.get("lesson").is_none());
            assert!(stale.get("lesson_reference").is_none());
            assert!(invoke(&previous, i, "curate-experience").is_err());
            let replay = invoke(&previous, i, "inspect-experience").unwrap();
            assert_eq!(replay["eligible"], false);
            assert!(replay.get("lesson").is_none());
        }
        assert!(invoke(&previous, 0, "curate-experience").is_err());
        recall(false);
        assert!(installed(3)["lesson"].is_object());
        // Fresh evidence requires its own independent review and cannot
        // silently retarget existing descendants.
        assert!(installed(4).get("lesson").is_none());
        sign(&mut config, 4, "Validate", Value::Null);
        apply(4).unwrap();
        assert!(installed(4)["lesson"].is_object());
        assert!(installed(2).get("lesson").is_none());
        std::fs::remove_dir_all(root).unwrap();
        return;
    }
    assert_eq!(
        run(0, "list-experience").unwrap()["pending"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(repo.archive_terminal().unwrap() > 0);
    assert_eq!(
        run(0, "list-experience").unwrap()["pending"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(apply(0), Err(SessionError::AuthorityDenied));
    sign(&mut config, 2, "Reject", Value::Null);
    assert_eq!(apply(2).unwrap()["state"], "Rejected");
    assert_eq!(inspect(2)["eligible"], false);
    assert!(installed(1).get("lesson").is_none());
    recall(false);
    for i in [1, 0] {
        sign(&mut config, i, "Validate", Value::Null);
        apply(i).unwrap();
        apply(i).unwrap();
        if i == 1 {
            let single = installed(i);
            assert_eq!(single["lesson"]["run"], "run-second");
            assert_eq!(single["lesson"]["risk"], "missing_validation");
            let mut revoked = config.clone();
            revoked["mappings"][0]["sessions"]["experience_review"]["current_repairs"] = json!({});
            std::fs::write(&path, revoked.to_string()).unwrap();
            let suppressed = installed(i);
            assert!(suppressed["lesson"].get("risk").is_none());
            assert_eq!(suppressed["lesson"]["run"], "run-second");
            std::fs::write(&path, config.to_string()).unwrap();
            assert_eq!(single["lesson"]["add_test"]["checks"], json!([1, 2, 3]));
            recall(true);
            let mut disabled = config.clone();
            disabled["mappings"][0]["sessions"]["experience_review"]["recall"] = json!(false);
            std::fs::write(&path, disabled.to_string()).unwrap();
            assert!(installed(i).get("lesson").is_none());
            std::fs::write(&path, config.to_string()).unwrap();
        }
    }
    for i in [0, 1] {
        let report = installed(i);
        assert!(report.get("lesson").is_none());
        assert_eq!(report["eligible"], false);
        assert_eq!(report["conflicts"][0]["peer_verified"], true, "{report}");
    }
    recall(false);
    sign(&mut config, 0, "Supersede", inspect(1)["target"].clone());
    apply(0).unwrap();
    assert_eq!(inspect(0)["eligible"], false);
    assert_eq!(installed(1)["eligible"], true);
    let status = learning_status(
        &database,
        &tasks[1],
        Some(600),
        Some(1),
        now_seconds().unwrap(),
    );
    assert_eq!(status["curation"], "Validated");
    assert_eq!(status["counts"]["reviewed"], 1);
    assert!(status["alert"].is_null());
    assert_eq!(installed(1)["lesson"]["revision"], 2);
    recall(true);
    let count = |table: &str| {
        repo.database()
            .get()
            .unwrap()
            .query_one(
                &format!("SELECT count(*) FROM {table} WHERE scope=$1"),
                &[&task.scope.as_str()],
            )
            .unwrap()
            .get::<_, i64>(0)
    };
    assert_eq!(count("cg_verified_executions"), 2);
    assert_eq!(count("cg_memory_decisions"), 8);
    let approval = root.join("previous");
    trusted_file::create_private(&approval, config.to_string().as_bytes()).unwrap();
    // Policy changes and tampered statements cannot reuse a stored validation.
    let mut changed = config.clone();
    changed["mappings"][0]["sessions"]["experience_review"]["policy"] = json!("new-policy");
    std::fs::write(&path, changed.to_string()).unwrap();
    assert_eq!(inspect(1)["eligible"], false);
    let mut changed = config.clone();
    changed["mappings"][0]["sessions"]["experience_review"]["reviews"][1]["statement"]["lesson"]
        ["test"] = json!("changed");
    std::fs::write(&path, changed.to_string()).unwrap();
    assert_eq!(apply(1), Err(SessionError::AuthorityDenied));
    std::fs::write(&path, config.to_string()).unwrap();
    sign(&mut config, 1, "Invalidate", Value::Null);
    std::thread::scope(|scope| {
        let replay = scope.spawn(|| invoke(&approval, 1, "curate-experience"));
        apply(1).unwrap();
        // An earlier serialization point may return the existing validation.
        if let Ok(receipt) = replay.join().unwrap() {
            assert_eq!(receipt["revision"], 2);
        }
    });
    assert!(invoke(&approval, 1, "curate-experience").is_err());
    assert_eq!(inspect(1)["state"], "Invalidated");
    assert!(installed(1).get("lesson").is_none());
    recall(false);
    assert_eq!(count("cg_memory_decisions"), 9);
    assert_eq!(count("cg_verified_executions"), 2);
    sign(&mut config, 3, "Validate", Value::Null);
    apply(3).unwrap();
    assert_eq!(inspect(3)["eligible"], true);
    assert!(installed(3).get("lesson").is_none());
    assert_eq!(
        repo.assess_development(&tasks[3], &Source(1)),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(inspect(3)["eligible"], false);
    std::fs::remove_dir_all(root).unwrap();
}
