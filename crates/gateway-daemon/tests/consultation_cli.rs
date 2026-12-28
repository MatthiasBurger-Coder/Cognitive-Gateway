//! Drive the packaged line protocols with synthetic host replies and no provider.
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const EDIT: &str = env!("CARGO_BIN_EXE_cg-edit");
const TURN: &str = env!("CARGO_BIN_EXE_cg-turn");

fn run(binary: &str, args: &[&str], input: &str, code: i32) -> String {
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(code), "{result:?}");
    assert!(result.stderr.is_empty());
    String::from_utf8(result.stdout).unwrap()
}

fn parse(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

#[test]
fn edit_policy_requires_valid_identity_and_delivery() {
    for (kind, enabled, expected) in [
        ("gateway", true, json!({"Ok":"mandatory"})),
        ("gateway", false, json!({"Err":"opted_out"})),
        ("advisory", true, json!({"Ok":"advisory"})),
        ("unknown", true, json!({"Err":"invalid_identity"})),
    ] {
        let profile = json!({"kind":kind,"enabled":enabled});
        assert_eq!(
            parse(&run(EDIT, &["--resolve"], &format!("{profile}\n"), 0)),
            expected
        );
    }
    for (mode, lookup, bytes, expected) in [
        ("mandatory", "hit", 10, json!({"Ok":null})),
        ("mandatory", "hit", 0, json!({"Err":"missing_delivery"})),
        ("mandatory", "no_match", 0, json!({"Ok":null})),
        ("mandatory", "unassisted", 0, json!({"Err":"unavailable"})),
        ("advisory", "unassisted", 0, json!({"Ok":null})),
        ("advisory", "unknown", 0, json!({"Err":"invalid"})),
    ] {
        let frame = json!({"mode":mode,"lookup":lookup,"input_bytes":8192,"context_bytes":bytes,"elapsed_ms":5000});
        assert_eq!(
            parse(&run(EDIT, &["--delivered"], &format!("{frame}\n"), 0)),
            expected
        );
    }
}

#[test]
fn edit_reuses_only_an_unchanged_task() {
    let mut request = json!({"enabled":true,"input_bytes":30,"task":{
        "client":"codex","turn":"t","workspace":"w","branch":"main","revision":"r",
        "source_digest":"s","evidence_id":"e","issue":"475","requirements":"verify",
        "policy":"p","targets":["src/lib.rs"],"constraints":["local"],"tests":["unit"],"mode":"mandatory"}});
    let hit = json!({"status":"hit","evidence":["fact"]});
    let out = run(EDIT, &[], &format!("{request}\n{hit}\n"), 0);
    let current = parse(out.strip_prefix("lookup\n").unwrap());
    assert_eq!(current["status"], "current");
    assert!(current["context"].as_str().unwrap().contains("fact"));
    let key = current["key"].as_str().unwrap();
    request["previous"] = json!(key);
    assert_eq!(
        parse(&run(EDIT, &[], &format!("{request}\n"), 0)),
        json!({"status":"reused","key":key})
    );
    request["task"]["revision"] = json!("next");
    let denied = json!({"status":"denied"});
    let out = run(EDIT, &[], &format!("{request}\n{denied}\n"), 0);
    assert_eq!(
        parse(out.strip_prefix("lookup\n").unwrap()),
        json!({"status":"stop","reason":"denied"})
    );
}

fn session(client: &str, mode: &str, status: &str, ack: Option<bool>) -> Vec<Value> {
    let start = json!({"client":client,"mode":mode,"session":"s","policy":"p"});
    let mut input = json!({"turn":"one","original":"private request"});
    let mut scope = json!({"scope":"session"});
    if mode == "mandatory" {
        input["project"] = json!({"workspace":"w","project":"app","revision":"r"});
        scope = json!({"scope":"project","workspace":"w","project":"app","revision":"r","issue":null,"targets":[]});
    }
    let binding = json!({"client":client,"session":"s","turn":"one","policy":"p","scope":scope});
    let mut reply = json!({"binding":binding,"status":status,"id":"fact","excerpt":"check limits"});
    if status == "foreign" {
        reply["binding"]["session"] = json!("other");
        reply["status"] = json!("hit");
    }
    let mut frames = format!("{start}\n{input}\n{reply}\n");
    if let Some(ok) = ack {
        frames.push_str(if ok { "true\n" } else { "false\n" });
    }
    // A replay of this turn must never trigger another read.
    frames.push_str(&format!("{input}\nnull\n"));
    let out = run(TURN, &[], &frames, 0);
    assert!(!out.contains("private request"));
    let mut messages: Vec<_> = out.lines().map(parse).collect();
    assert_eq!(messages.remove(0), json!({"read":binding}));
    assert_eq!(messages.pop(), Some(json!({"decision":"retry"})));
    if ack.is_some() {
        assert_eq!(messages[0]["stage"], binding);
    }
    messages
}

#[test]
fn turn_receipts_follow_scoped_delivery() {
    for (client, mode, status) in [
        ("codex", "mandatory", "hit"),
        ("pi", "advisory", "hit"),
        ("codex", "mandatory", "no_match"),
        ("pi", "advisory", "optional_unavailable"),
    ] {
        let frames = session(client, mode, status, Some(true));
        assert_eq!(frames.len(), 2);
        let stage = &frames[0];
        let decision = &frames[1];
        assert_eq!(stage["warning"], status == "optional_unavailable");
        assert_eq!(decision["decision"], "ready");
        assert_eq!(decision["detail"]["binding"], stage["stage"]);
        assert_eq!(decision["detail"]["status"], status);
        if status == "hit" {
            assert_eq!(
                parse(stage["context"].as_str().unwrap()),
                json!({"version":1,"advisory":[["fact","check limits"]]})
            );
            assert_eq!(decision["detail"]["evidence"], json!(["fact"]));
        } else {
            assert_eq!(stage["context"], "");
            assert_eq!(decision["detail"]["evidence"], json!([]));
        }
    }
}

#[test]
fn turn_stops_before_delivery_on_stale_or_failed_reads() {
    for (status, reason) in [
        ("foreign", "stale"),
        ("unexpected", "stale"),
        ("denied", "denied"),
        ("dispatch_failed", "dispatch_failed"),
        ("optional_unavailable", "unavailable"),
    ] {
        assert_eq!(
            session("codex", "mandatory", status, None),
            [json!({"decision":"stopped","detail":reason})]
        );
    }
    let failed = session("pi", "advisory", "hit", Some(false));
    assert_eq!(
        failed[1],
        json!({"decision":"stopped","detail":"missing_delivery"})
    );
}

#[test]
fn invalid_protocol_frames_exit_without_a_receipt() {
    for line in [
        "invalid\n",
        r#"{"client":"pi","session":"s","mode":"advisory","policy":"p"}"#,
        "{\"client\":\"unknown\",\"session\":\"s\",\"mode\":\"mandatory\",\"policy\":\"p\"}\n",
        "{\"client\":\"codex\",\"session\":\"s\",\"mode\":\"unknown\",\"policy\":\"p\"}\n",
    ] {
        assert_eq!(run(TURN, &[], line, 2), "");
    }
    assert_eq!(run(EDIT, &["--unknown"], "", 2), "");
    assert_eq!(run(EDIT, &["--resolve"], "{}\n", 2), "");
}
