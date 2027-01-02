use super::*;
use crate::development::tests::{RUN, api, assignment};

fn watch() -> Watch {
    Watch {
        profile: "/private/profile".into(),
        assignment: assignment(),
        revision: 1,
        cutoff: 1_704_067_200,
        expires_at: 1_704_067_500,
        goal_branch: Some("main".into()),
        automation_actor: 7,
    }
}

fn failure() -> Value {
    json!({"status":"completed","conclusion":"failure","triggering_actor":{"id":8},
        "head_branch":"main", "actor":{"id":8}, "updated_at":"2024-01-01T00:00:00Z"})
}

#[test]
fn revocation_during_read_prevents_checkpoint_and_subsequent_reads() {
    let w = watch();
    let root = std::env::temp_dir().join(format!("cg659-watch-{}", std::process::id()));
    trusted_file::create_directory(&root).unwrap();
    let profile = root.join("profile");
    let path = root.join("watch");
    let private = |p: &Path, value: Value| {
        trusted_file::create_private(p, &serde_json::to_vec(&value).unwrap()).unwrap()
    };
    private(
        &profile,
        json!({"database":"","account":7,"verifier_app":ACTIONS_APP,"token":"","curl":"",
            "git":"","checkout":"","workspace":"","assignment":w.assignment}),
    );
    private(
        &path,
        json!({"profile":profile,"assignment":w.assignment,"revision":1,"goal_branch":"main",
            "cutoff":w.cutoff,"expires_at":w.expires_at,"automation_actor":7}),
    );
    let clock = || Ok(w.cutoff);
    let result = observe(&path, clock, |_, _| {
        std::fs::remove_file(&path).unwrap();
        Ok(failure())
    });
    assert!(result.is_err());
    assert!(!path.exists());
    assert!(observe(&path, clock, |_, _| panic!("revoked")).is_err());
    std::fs::remove_file(profile).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn scoped_attempt_requires_profile_origin_and_current_source() {
    let w = watch();
    let t = &w.assignment;
    let mut profile: Profile = serde_json::from_value(json!({"database":"","account":7,
        "verifier_app":ACTIONS_APP,"token":"","curl":"","git":"","checkout":"","workspace":"",
        "assignment":t}))
    .unwrap();
    w.admit(&profile, w.cutoff).unwrap();
    assert!(w.admit(&profile, w.expires_at).is_err());
    profile.assignment.owner.project =
        gateway_application::sessions::ProjectId::new("other").unwrap();
    assert!(w.admit(&profile, w.cutoff).is_err());

    let mut source = api(t);
    source.0["pulls/12"]["head"]["ref"] = json!("main");
    source.0[RUN]["workflow_runs"][0]["head_branch"] = json!("main");
    source.0[RUN]["workflow_runs"][0]["head_repository"] = json!({"id":11});
    current_run(&source, t).unwrap();
    for (pointer, value) in [
        ("/user/id", json!(6)),
        ("/pulls~112/head/repo/id", json!(12)),
        ("/check-suites~199/app/id", json!(1)),
    ] {
        let field = source.0.pointer_mut(pointer).unwrap();
        let original = std::mem::replace(field, value);
        assert!(current_run(&source, t).is_err());
        *source.0.pointer_mut(pointer).unwrap() = original;
    }
    source.0[RUN]["workflow_runs"][0]["run_attempt"] = json!(3);
    assert!(current_run(&source, t).is_err());
}

#[test]
fn terminal_receipt_survives_reopen_conflicts_and_regression() {
    let w = watch();
    let now = w.cutoff + 1;
    let root = std::env::temp_dir().join(format!("cg659-{}", std::process::id()));
    trusted_file::create_directory(&root).unwrap();
    let path = root.join("receipt");
    let mut pending = failure();
    pending["status"] = json!("in_progress");
    pending["conclusion"] = Value::Null;
    assert_eq!(
        assess(&w, &pending, now, &path).unwrap()["decision"],
        "MONITOR"
    );
    let report = assess(&w, &failure(), now, &path).unwrap();
    assert_eq!(report["decision"], "NOTIFY");
    assert_eq!(report["dispatch"], false);
    let bytes = std::fs::read(&path).unwrap();
    let replay = assess(&watch(), &failure(), now + 1, &path).unwrap();
    assert_eq!(replay["decision"], "NO_ACTION");
    assert_eq!(replay["reason"], "replay");
    assert!(assess(&w, &pending, now, &path).is_err());
    let mut changed = failure();
    changed["conclusion"] = json!("success");
    assert!(assess(&w, &changed, now, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn bounded_freshness_and_deterministic_relevance() {
    assert_eq!(timestamp("2024-02-29T00:00:00Z"), Some(1_709_164_800));
    assert!(timestamp("2100-02-29T00:00:00Z").is_none());
    let mut w = watch();
    let now = w.cutoff;
    let root = std::env::temp_dir().join(format!("cg659-goal-{}", std::process::id()));
    trusted_file::create_directory(&root).unwrap();
    let path = root.join("receipt");
    for date in ["2023-12-31T23:59:59Z", "2024-01-01T00:00:01Z", "unknown"] {
        let mut run = failure();
        run["updated_at"] = json!(date);
        assert!(assess(&w, &run, now, &path).is_err());
    }
    for (branch, actor, reason) in [
        (None, 8, "missing_goal"),
        (Some("other"), 8, "unrelated"),
        (Some("main"), 7, "self"),
    ] {
        w.goal_branch = branch.map(str::to_owned);
        let mut run = failure();
        run["triggering_actor"]["id"] = json!(actor);
        assert_eq!(assess(&w, &run, now, &path).unwrap()["reason"], reason);
        std::fs::remove_file(&path).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}
