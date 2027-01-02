//! HARD-01 (#307, #394). Synthetic fixtures only, including opaque text that
//! the credential scanner deliberately cannot classify.
use super::{BINDING, run};
use gateway_application::{codex::security::credential_free_payload, observation::Event};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const PROJECTS: [&str; 2] = ["canary-east", "canary-west"];

fn corpus(project: &str) -> String {
    let ping = |id, params: Value| {
        json!({"jsonrpc":"2.0","id":id,"method":"ping","params":params}).to_string()
    };
    let pem = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\r\n{project}\r\n-----END OPENSSH PRIVATE KEY-----"
    );
    // Exceed the diagnostic line budget while staying inside the wire limit.
    let large = format!("{project}{}{project}", "x".repeat(2048));
    [
        ping(1, json!({"nested":[{"ＪＷＴ＿ＳＥＣＲＥＴ":project}]})),
        ping(2, json!({"note":pem})),
        ping(3, json!({"api_key":large})),
        ping(
            4,
            json!({"note":format!("ghp_{project}_01234567890123456789")}),
        )
        .replace("ghp_", r"\u0067hp_"),
        format!(r#"{{"broken":"{project}""#),
        // This opaque argument passes the credential filter and enters tracing.
        ping(6, json!({"note":format!("{project}\n\"{project}\"")})),
        ping(7, json!({})),
        String::new(),
    ]
    .join("\n")
}

fn checked(bytes: &[u8]) -> &str {
    let text = std::str::from_utf8(bytes).unwrap();
    for project in PROJECTS {
        assert!(!text.contains(project), "private fixture reached output");
    }
    for line in text.lines() {
        assert!(credential_free_payload(line.as_bytes()));
    }
    text
}

fn exercise(
    project: &str,
    format: Option<&str>,
    mirror: Option<&Path>,
) -> (Vec<Value>, Option<u64>) {
    let mut args = BINDING.to_vec();
    args[9] = project;
    if let Some(format) = format {
        args.extend(["--diagnostic-format", format]);
    }
    if let Some(path) = mirror {
        args.extend(["--method-log", path.to_str().unwrap()]);
    }
    let output = run(&args, corpus(project).as_bytes());
    assert!(output.status.success());
    let mut replies: Vec<Value> = checked(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 7);
    for rejected in &replies[..4] {
        assert_eq!(rejected["id"], Value::Null);
        assert_eq!(rejected["error"]["code"], -32600);
    }
    assert_eq!(replies[4]["error"]["code"], -32700);
    assert_eq!(replies[5]["id"], 6);
    assert_eq!(replies[5]["error"]["code"], -32602);
    assert_eq!(replies[6]["id"], 7);
    assert!(replies[6]["result"].is_object());

    let mut methods = String::new();
    let mut diagnostics = Vec::new();
    let mut instance = None;
    let mut requests = std::collections::BTreeSet::new();
    for line in checked(&output.stderr).lines() {
        assert!(line.len() <= 1024);
        if let Ok(event) = serde_json::from_str::<Event>(line) {
            assert_eq!(
                *instance.get_or_insert(event.context.instance),
                event.context.instance
            );
            requests.insert(event.context.request);
            methods.push_str(line);
            methods.push('\n');
        } else {
            assert!(line.contains("local_call_finished"));
            diagnostics.push(line);
        }
    }
    assert_eq!(diagnostics.len(), replies.len());
    for (reply, diagnostic) in replies.iter_mut().zip(diagnostics) {
        let correlation = if reply["result"].is_object() {
            &mut reply["result"]["_meta"]["cg/correlation_id"]
        } else {
            &mut reply["error"]["data"]["correlation_id"]
        };
        let id = correlation.as_str().unwrap();
        assert!(id.starts_with("cg-") && diagnostic.contains(id));
        *correlation = Value::Null;
    }
    if let Some(path) = mirror {
        assert_eq!(requests, [6, 7].into());
        assert_eq!(checked(&fs::read(path).unwrap()), methods);
        fs::remove_file(path).unwrap();
    } else {
        assert!(methods.is_empty());
    }
    (replies, instance)
}

#[test]
fn hostile_diagnostics_isolate_concurrent_projects_across_all_outputs() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("cg-disclosure-{}-{nonce}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let mut baseline = None;
    for format in [None, Some("json-v1"), Some("console-v1")] {
        for enabled in [false, true] {
            let [(east, a), (west, b)] = std::thread::scope(|scope| {
                let workers = PROJECTS.map(|project| {
                    let path = root.join(project);
                    scope.spawn(move || exercise(project, format, enabled.then_some(&path)))
                });
                workers.map(|worker| worker.join().unwrap())
            });
            assert_eq!(east, west);
            assert_eq!(*baseline.get_or_insert(east), west);
            if enabled {
                assert_ne!(a, b);
            }
        }
    }
    fs::remove_dir(root).unwrap();
}
