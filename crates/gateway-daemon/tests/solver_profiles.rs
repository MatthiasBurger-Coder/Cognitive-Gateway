use gateway_daemon::{
    cognitive_store::CognitiveStore,
    solver_profiles::{Denial, Limits, Origin, snapshot},
};
use gateway_domain::ContextScopeId;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn invoke(action: &str, input: &str, rev: Option<&str>) -> (bool, Value) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cg-solver-profile"));
    cmd.args([action, "solver-test"])
        .args(rev)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    if let Ok(db) = std::env::var("CG_COGNITIVE_TEST_DATABASE") {
        cmd.env("CG_SOLVER_DATABASE", db);
    }
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(matches!(output.status.code(), Some(0 | 1)));
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}
fn submit(action: &str, p: &Value, ok: bool) -> Value {
    let (accepted, result) = invoke(action, &p.to_string(), None);
    assert_eq!(accepted, ok, "{result}");
    result
}
#[test]
fn operator_errors_are_distinct_from_rejections_and_do_not_echo_inputs() {
    let check = |args: &[&str], input: &[u8], message: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cg-solver-profile"))
            .args(args)
            .env_remove("CG_SOLVER_DATABASE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let reply = child.wait_with_output().unwrap();
        assert_eq!(reply.status.code(), Some(2));
        assert!(reply.stdout.is_empty());
        assert_eq!(String::from_utf8(reply.stderr).unwrap().trim(), message);
    };
    check(&[], b"", "usage: cg-solver-profile ACTION SCOPE [REVISION]");
    check(
        &["inspect", "solver-test"],
        b"",
        "missing CG_SOLVER_DATABASE",
    );
    check(
        &["revoke", "solver-test", "private"],
        b"",
        "invalid revision",
    );
    check(
        &["activate", "solver-test"],
        &vec![b'x'; gateway_daemon::solver_profiles::MAX_BYTES + 1],
        "profile too large",
    );
    check(
        &["private", "solver-test"],
        b"",
        "expected template, validate, activate, inspect, history or revoke",
    );
    #[cfg(target_os = "linux")]
    {
        check(
            &["probe-qwen", "65536", "local", "private"],
            b"",
            "invalid port",
        );
        check(
            &["probe-qwen", "1", "local", "private"],
            b"",
            "invalid digest",
        );
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    check(
        &["probe-codex", "/missing/private", "private"],
        b"",
        "CLI identity unavailable or confinement failed",
    );
}

#[test]
fn template_is_opt_in() {
    let p = invoke("template", "", None).1;
    assert_eq!(p["enabled"], false);
    assert_eq!(p["candidates"][0]["binding"]["family"], "qwen3");
    assert_eq!(p["attempts"], 1);
    assert_eq!(p["allow_external"], false);
}
#[test]
#[ignore = "requires disposable PostgreSQL via cognitive-test-host.py"]
fn concurrent_activation_restart_rejection_revocation_and_disable() {
    let db = std::env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    let store = CognitiveStore::connect(&db, ContextScopeId::new("solver-test").unwrap()).unwrap();
    assert_eq!(invoke("inspect", "", None).1["state"], "legacy");
    let mut p = invoke("template", "", None).1;
    p["enabled"] = json!(true);
    submit("activate", &p, false);
    p["candidates"][0]["binding"] = json!({"kind":"local","family":"qwen3","variant":"1.7b","runtime":"ollama","quantization":"q4_k_m","memory_mib":4096,"artifact_sha256":"a".repeat(64)});
    let mut policy = p.clone();
    for (field, invalid) in [
        ("attempts", json!(2)),
        ("timeout_seconds", json!(301)),
        ("spend_micros", json!(1)),
        ("origins", json!(["pi", "pi"])),
        ("unknown", json!(true)),
    ] {
        let mut bad = policy.clone();
        bad[field] = invalid;
        submit("validate", &bad, false);
    }
    policy["candidates"].as_array_mut().unwrap().push(json!({
        "id":"cloud", "context_tokens":10240,
        "binding":{"kind":"codex_cli","provider":"openai","model":"test",
                   "secret_ref":431,"executable_sha256":"c".repeat(64)}
    }));
    submit("validate", &policy, false);
    policy["allow_external"] = json!(true);
    policy["attempts"] = json!(2);
    policy["fallback"] = json!(true);
    let canonical = submit("validate", &policy, true);
    policy["candidates"].as_array_mut().unwrap().reverse();
    policy["origins"].as_array_mut().unwrap().reverse();
    assert_eq!(submit("validate", &policy, true), canonical);
    policy["default_mode"] = json!("manual");
    submit("validate", &policy, false);
    let preview = submit("validate", &p, true);
    let a = submit("activate", &p, true);
    assert_eq!(preview["digest"], a["digest"]);
    let digest = a["digest"].as_str().unwrap();
    let mut limits = Limits {
        origin: Origin::Pi,
        candidates: ["local".into(), "cloud".into()].into(),
        allow_external: false,
        spend_micros: 500,
        attempts: 2,
        timeout_seconds: 10,
    };
    let first = snapshot(&store, &limits, None).unwrap().unwrap().unwrap();
    assert_eq!(first.digest, digest);
    assert_eq!(
        (first.spend_micros, first.attempts, first.timeout_seconds),
        (0, 1, 10)
    );
    limits.timeout_seconds = 30;
    assert_eq!(
        snapshot(&store, &limits, Some(&first))
            .unwrap()
            .unwrap()
            .unwrap()
            .timeout_seconds,
        10
    );
    p["expected_revision"] = json!(1);
    let writers = ["b", "c"].map(|id| {
        let mut next = p.clone();
        next["candidates"][0]["binding"]["artifact_sha256"] = json!(id.repeat(64));
        std::thread::spawn(move || invoke("activate", &next.to_string(), None))
    });
    let results = writers.map(|w| w.join().unwrap());
    assert_eq!(results.iter().filter(|r| r.0).count(), 1);
    let b = invoke("inspect", "", None).1;
    assert_eq!(b, results.iter().find(|r| r.0).unwrap().1);
    assert_eq!(
        snapshot(&store, &limits, Some(&first))
            .unwrap()
            .unwrap_err(),
        Denial::Superseded
    );
    let second = snapshot(&store, &limits, None).unwrap().unwrap().unwrap();
    assert_eq!(second.digest, b["digest"]);
    assert!(invoke("revoke", "", Some("1")).0);
    p["expected_revision"] = json!(2);
    for path in [
        "/scope",
        "/candidates/0/binding/runtime",
        "/candidates/0/id",
    ] {
        let mut bad = p.clone();
        *bad.pointer_mut(path).unwrap() = json!("sk-test-leak");
        submit("activate", &bad, false);
    }
    let mut bad = p.clone();
    bad["candidates"][0]["binding"]["unknown"] = json!(true);
    submit("activate", &bad, false);
    let mut bad = p.clone();
    bad["candidates"] = json!([p["candidates"][0], p["candidates"][0]]);
    submit("activate", &bad, false);
    assert!(!invoke("activate", "{", None).0);
    assert_eq!(invoke("inspect", "", None).1, b);
    let history = invoke("history", "", None).1;
    assert_eq!(history["revisions"][0]["digest"], digest);
    assert_eq!(history["revisions"][0]["revoked"], true);
    assert!(!history.to_string().contains("sk-test-leak"));
    assert_eq!(history["rejections"][1]["reason"], "stale_revision");
    assert!(invoke("revoke", "", Some("2")).0);
    assert_eq!(
        snapshot(&store, &limits, Some(&second))
            .unwrap()
            .unwrap_err(),
        Denial::Revoked
    );
    p["enabled"] = json!(false);
    assert_eq!(submit("activate", &p, true)["state"], "legacy");
    assert!(snapshot(&store, &limits, None).unwrap().unwrap().is_none());
    p["expected_revision"] = json!(3);
    p["allow_external"] = json!(true);
    p["enabled"] = json!(true);
    p["candidates"][0]["id"] = json!("cloud");
    p["candidates"][0]["binding"] = json!({"kind":"codex_cli","provider":"openai","model":"test","secret_ref":431,"executable_sha256":"c".repeat(64)});
    assert!(
        !submit("activate", &p, true)
            .to_string()
            .contains("secret_ref")
    );
    assert_eq!(
        snapshot(&store, &limits, None).unwrap().unwrap_err(),
        Denial::Candidate
    );
    assert!(
        !invoke("history", "", None)
            .1
            .to_string()
            .contains("secret_ref")
    );
}
