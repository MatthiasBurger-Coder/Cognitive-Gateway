use super::*;
use serde_json::{Value, json};
use std::process::Command;

#[test]
#[cfg(unix)]
fn postgres_handoff_restart_race_and_effect_fence() {
    let Some(repo) = repository() else { return };
    let root = std::env::temp_dir().join(repo.store.scope().as_str());
    crate::trusted_file::create_directory(&root).unwrap();
    let workspace = root.join("workspace");
    let (git, checkout) = crate::development::tests::git_fixture(&workspace);
    let initial = start_session(&repo, "handoff").unwrap();
    let session = &initial.checkpoint.snapshot.session;
    let plan = json!({"action":"checkpoint-development","session":session,"task":"github-11-580",
        "git":checkout.git,"head":git.head,"evidence_revision":"current","revision":1,"generation":0,
        "notes":{"verified":["check-42"],"decisions":["decision-1"],"questions":["question-1"],"next":"review-1"}});
    let call = |db: &PostgresSessionStore, owner: &OwnerBinding, value: &Value| {
        db.handoff(
            owner,
            session,
            value["action"].as_str().unwrap(),
            workspace.to_str().unwrap(),
            &serde_json::from_value(value.clone()).unwrap(),
        )
    };
    let owner = owner();
    let mut resume = plan.clone();
    resume["generation"] = json!(1);
    resume["action"] = json!("resume-development");
    assert_eq!(call(&repo, &owner, &plan).unwrap()["generation"], 1);
    assert_eq!(call(&repo, &owner, &plan), Err(SessionError::StaleRevision));
    let mut other = owner.clone();
    other.client_owner = ClientOwnerId::new("other").unwrap();
    assert!(call(&repo, &other, &resume).is_err());
    let mut changed = resume.clone();
    changed["evidence_revision"] = json!("newer");
    let report = call(&reconnect(&repo), &owner, &changed).unwrap();
    assert_eq!(report["changed"]["evidence"], true);
    assert!(report.get("notes").is_none());
    std::fs::write(workspace.join("unexpected"), "dirty").unwrap();
    assert_eq!(
        call(&repo, &owner, &resume),
        Err(SessionError::StaleRevision)
    );
    std::fs::remove_file(workspace.join("unexpected")).unwrap();
    let second = reconnect(&repo);
    let results = std::thread::scope(|s| {
        let first = s.spawn(|| call(&repo, &owner, &resume));
        let other = call(&second, &owner, &resume);
        [first.join().unwrap(), other]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let winner = results.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(winner["notes"], plan["notes"]);
    assert_eq!(winner["generation"], 2);
    assert_eq!(repo.load(&owner, session).unwrap().fence, initial.fence);
    // Exercise both CLI directions with one immutable client_owner.
    let store = root.join("store");
    crate::trusted_file::create_private(
        &store,
        std::env::var("CG_COGNITIVE_TEST_DATABASE")
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let profile = root.join("profile");
    let request = root.join("request");
    let cli = |client: &str, mut p: Value, generation: u64| {
        p["generation"] = json!(generation);
        let mapping = json!({"repository":workspace,"scope":{"workspace_id":"w","project_id":"p","binding_id":"b"},
            "canonical_scope":repo.store.scope(),"principal":"operator","session_id":"owner","revision":"r1","resources":[],
            "sessions":{"enabled":true,"issuers":["operator"],"store_file":store,"intent":initial.checkpoint.goal.intent(),
             "execution":initial.checkpoint.execution,"max_actions":3,"max_retries":1,"ttl_ms":60000,"consent_required":true,
             "handoff":p}});
        let config = json!({"schema_version":1,"mappings":[mapping]}).to_string();
        if profile.exists() {
            std::fs::write(&profile, config).unwrap()
        } else {
            crate::trusted_file::create_private(&profile, config.as_bytes()).unwrap()
        }
        std::fs::write(
            &request,
            json!({"session_id":session,"issuer":"operator","decision":p["action"]}).to_string(),
        )
        .unwrap();
        let out = Command::new(crate::local_sessions::qualification_bin_dir().join("cg-local"))
            .args([
                "--client-name",
                client,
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
            .arg(&profile)
            .arg("--cwd")
            .arg(&workspace)
            .arg("--repository")
            .arg(&workspace)
            .arg("--request")
            .arg(&request)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["result"].clone()
    };
    for (from, to, g) in [("pi", "codex", 2), ("codex", "pi", 4)] {
        assert_eq!(cli(from, plan.clone(), g)["status"], "paused");
        assert_eq!(cli(to, resume.clone(), g + 1)["status"], "resumed");
    }
    cli("pi", plan.clone(), 6);
    let mut forget = resume.clone();
    forget["action"] = json!("forget-development");
    assert_eq!(cli("pi", forget, 7)["status"], "forgotten");
    resume["generation"] = json!(8);
    assert!(call(&repo, &owner, &resume).is_err());
    cli("pi", plan, 8);
    let mut claim = append(&initial);
    claim.next.budget.reserve(1, false).unwrap();
    claim.next.snapshot.state = SessionState::Dispatching;
    claim.next.snapshot.dispatch = Some(DispatchId::new("reserved").unwrap());
    claim.next.snapshot.dispatch_knowledge = DispatchKnowledge::Reserved;
    claim.next.lease_until_ms = Some(100);
    let reserved = repo.append(&owner, claim).unwrap();
    resume["revision"] = json!(2);
    resume["generation"] = json!(9);
    std::thread::scope(|s| {
        for db in [&repo, &second] {
            s.spawn(|| assert_eq!(call(db, &owner, &resume), Err(SessionError::OutcomeUnknown)));
        }
    });
    assert_eq!(repo.load(&owner, session).unwrap().fence, reserved.fence);
    std::fs::remove_dir_all(root).unwrap();
}
