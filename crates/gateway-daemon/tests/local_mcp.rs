use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const BINDING: [&str; 12] = [
    "--client-name",
    "codex",
    "--client-version",
    "1.0",
    "--principal",
    "operator",
    "--workspace",
    "workspace-example",
    "--project",
    "project-example",
    "--binding",
    "binding-example",
];

fn run(args: &[&str], input: &[u8]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cg-mcp"));
    command.env_clear();
    // Only LLVM instrumentation is allowlisted during coverage; no provider environment.
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    // Fixture is bounded; stdout is consumed while waiting, without a provider.
    child.wait_with_output().unwrap()
}

fn run_interactive(frames: &str) -> std::process::Output {
    interactive_with_args(&BINDING, frames)
}

fn interactive_with_args(args: &[&str], frames: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_cg-mcp"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut stdout = Vec::new();
    for frame in frames.lines() {
        writeln!(input, "{frame}").unwrap();
        if serde_json::from_str::<Value>(frame)
            .unwrap()
            .get("id")
            .is_some()
        {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            stdout.extend_from_slice(line.as_bytes());
        }
    }
    drop(input);
    let mut output = child.wait_with_output().unwrap();
    output.stdout = stdout;
    output
}

#[cfg(target_os = "linux")]
#[test]
fn trace_options_reject_relative_paths_and_incomplete_bindings() {
    for options in [
        &["--diagnostic-format", "arbitrary"][..],
        &[
            "--diagnostic-format",
            "json-v1",
            "--diagnostic-format",
            "console-v1",
        ],
        &["--method-log", "relative"][..],
        &["--method-assignment", "/assignment"],
        &["--method-log", "stderr", "--method-assignment", "relative"],
        &[
            "--method-log",
            "stderr",
            "--method-assignment",
            "/assignment",
        ],
    ] {
        let output = run(&[&BINDING[..], options].concat(), b"");
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("assignment"));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn private_method_trace_requires_matching_assignment_and_admission() {
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("cg-log-{}-{nonce}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let save = |name: &str, data: Value| {
        let path = root.join(name);
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        serde_json::to_writer(file, &data).unwrap();
        path
    };
    let admission = save(
        "admission",
        json!({"schema_version":1,"mappings":[{
            "repository":root,"canonical_scope":"scope","principal":"operator",
            "session_id":"owner","revision":"r1","resources":[],
            "scope":{"workspace_id":BINDING[7],"project_id":BINDING[9],"binding_id":BINDING[11]}
        }]}),
    );
    let mut task = json!({
        "owner":{"principal":"operator","workspace":BINDING[7],"project":BINDING[9],
                 "binding":BINDING[11],"client_owner":"owner"},
        "scope":"scope","session":"task","run":"run-task","revision":2,
        "policy":"a".repeat(64),"reader_account":7,"verifier_app":15368,
        "check_suite":99,"repository":11,"issue":522,"pull":12,
        "base":"1".repeat(40),"head":"2".repeat(40),"tree":"3".repeat(40),
        "merge":"6".repeat(40),"paths":["file"],"workflow":14,
        "workflow_path":".github/workflows/test.yml","workflow_blob":"4".repeat(40),
        "ci_run":15,"attempt":2,"jobs":["test","architecture","ci"]
    });
    let valid = save("valid", task.clone());
    task["scope"] = json!("foreign");
    let foreign = save("foreign", task);
    let frame = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"private-canary","arguments":{"scope":{
            "workspace_id":BINDING[7],"project_id":BINDING[9],"binding_id":BINDING[11]}}
    }})
    .to_string();
    let cwd = root.to_str().unwrap();
    for (name, assignment, bound) in [
        ("bound", Some(&valid), true),
        ("foreign-log", Some(&foreign), false),
        ("invalid-log", Some(&admission), false),
        ("unassigned", None, false),
    ] {
        let trace = root.join(name);
        let mut args = BINDING.to_vec();
        args.extend([
            "--admission",
            admission.to_str().unwrap(),
            "--cwd",
            cwd,
            "--repository",
            cwd,
            "--session",
            "owner",
            "--method-log",
            trace.to_str().unwrap(),
        ]);
        if let Some(path) = assignment {
            args.extend(["--method-assignment", path.to_str().unwrap()]);
        }
        let output = interactive_with_args(&args, &frame);
        assert!(output.status.success(), "{name}: {:?}", output.status);
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(response["error"].is_object());
        let events = fs::read_to_string(&trace).unwrap();
        assert!(!events.is_empty() && !events.contains("private-canary"));
        for line in events.lines() {
            let event: Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["context"]["binding"].is_string(), bound, "{name}");
            assert_eq!(event["context"]["attempt"], if bound { 2 } else { 1 });
        }
        fs::remove_file(trace).unwrap();
    }
    for path in [valid, foreign, admission] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn method_sampling_requires_explicit_unassigned_stderr() {
    for options in [
        vec!["--method-sample-every", "2"],
        vec!["--method-log", "stderr", "--method-sample-every", "0"],
        vec!["--method-log", "stderr", "--method-sample-every", "65536"],
        vec![
            "--method-log",
            "/private/mirror",
            "--method-sample-every",
            "2",
        ],
        vec![
            "--method-log",
            "stderr",
            "--method-assignment",
            "/assignment",
            "--method-sample-every",
            "2",
        ],
    ] {
        let output = run(&[&BINDING[..], &options].concat(), b"");
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    let args = [
        &BINDING[..],
        &["--method-log", "stderr", "--method-sample-every", "2"],
    ]
    .concat();
    let output = interactive_with_args(
        &args,
        include_str!("../../../tests/fixtures/local-mcp/lifecycle.jsonl"),
    );
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap().lines().count(), 6);
}

#[test]
fn diagnostic_formats_agree_without_changing_protocol_or_leaking_wire_ids() {
    let collect = |format| {
        let args = [&BINDING[..], &["--diagnostic-format", format]].concat();
        let frames = include_str!("../../../tests/fixtures/local-mcp/lifecycle.jsonl");
        let output = interactive_with_args(&args, frames);
        assert!(output.status.success());
        let replies = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| {
                let mut reply = serde_json::from_str::<Value>(line).unwrap();
                let field = &mut reply["result"]["_meta"]["cg/correlation_id"];
                assert!(field.as_str().unwrap().starts_with("cg-"));
                *field = Value::Null;
                reply
            })
            .collect::<Vec<_>>();
        assert_eq!(replies.len(), 6);
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("discovery"));
        let mut events = Vec::new();
        for line in text.lines() {
            let mut value: Value = if format == "json-v1" {
                serde_json::from_str(line).unwrap()
            } else {
                let mut fields = serde_json::Map::new();
                for field in line.split_ascii_whitespace() {
                    let (key, raw) = field.split_once('=').unwrap();
                    assert!(
                        fields
                            .insert(key.into(), serde_json::from_str(raw).unwrap())
                            .is_none()
                    );
                }
                Value::Object(fields)
            };
            assert_eq!(value["event"], "local_call_finished");
            assert_eq!(value["schema_version"], 1);
            assert_eq!(value["delivery"], "accepted");
            assert!(value["correlation_id"].as_str().unwrap().starts_with("cg-"));
            assert!(value["elapsed_ms"].is_u64());
            let fields = value.as_object_mut().unwrap();
            fields.remove("correlation_id");
            fields.remove("elapsed_ms");
            events.push(value);
        }
        assert_eq!(events.len(), replies.len());
        (replies, events)
    };
    assert_eq!(collect("json-v1"), collect("console-v1"));
}

#[test]
fn local_mcp_subprocess_conformance_without_provider_credentials() {
    let output = run_interactive(include_str!(
        "../../../tests/fixtures/local-mcp/lifecycle.jsonl"
    ));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for line in String::from_utf8(output.stderr.clone()).unwrap().lines() {
        let event: Value = serde_json::from_str(line).unwrap();
        assert_eq!(event["event"], "local_call_finished");
        assert_eq!(event["delivery"], "accepted");
    }
    let messages: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(messages.len(), 6);
    assert_eq!(messages[0]["id"], 1);
    assert_eq!(messages[1]["id"], "discovery");
    assert_eq!(messages[2]["id"], 2);
    assert_eq!(messages[3]["result"]["tools"].as_array().unwrap().len(), 13);
    assert_eq!(
        messages[4]["result"]["structuredContent"]["diagnostics"][0]["code"],
        "CG_UNSUPPORTED_CAPABILITY"
    );
    assert!(messages[5]["result"]["_meta"]["cg/correlation_id"].is_string());
}

#[test]
fn local_mcp_launch_errors_help_and_truncated_transport_are_sanitized() {
    assert!(run(&["--help"], b"").status.success());
    for args in [
        vec![],
        vec!["--client-name"],
        vec!["--api-key", "secret"],
        BINDING[..10].to_vec(),
        BINDING
            .iter()
            .copied()
            .chain(["--extra", "secret"])
            .collect(),
        {
            let mut args = BINDING.to_vec();
            args[1] = "../secret";
            args
        },
        {
            let mut args = BINDING.to_vec();
            args[2] = "--client-name";
            args
        },
    ] {
        let output = run(&args, b"");
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8(output.stderr).unwrap().contains("secret"));
    }
    let output = run(&BINDING, b"{\"secret\":1}");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("CG_TRANSPORT_FRAME"));
    assert!(stderr.ends_with("Local MCP transport terminated.\n"));
    assert!(run(&BINDING, b"").status.success());
}

#[test]
fn inherited_credential_environment_is_denied_without_echoing_values() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/codex-security/credentials.json"
    ))
    .unwrap();
    for name in fixture["names"].as_array().unwrap() {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cg-mcp"));
        command.env_clear();
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        let output = command
            .args(BINDING)
            .env(name.as_str().unwrap(), "OPAQUE_FAKE_CREDENTIAL")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "Local MCP credential environment denied; launch with a clean environment.\n"
        );
    }
    // An authentication store in HOME is neither opened nor relayed.
    let root = std::env::temp_dir().join(format!("cg-auth-store-{}", std::process::id()));
    std::fs::create_dir_all(root.join(".codex")).unwrap();
    std::fs::write(
        root.join(".codex/auth.json"),
        r#"{"access_token":"OPAQUE_FAKE_CREDENTIAL"}"#,
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_cg-mcp"));
    command.env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    let output = command
        .env("HOME", &root)
        .env("CODEX_HOME", root.join(".codex"))
        .args(BINDING)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn real_stdio_credentials_in_requests_and_auth_failures_never_reach_output() {
    let mut frames: Vec<Value> = include_str!("../../../tests/fixtures/local-mcp/lifecycle.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    frames.extend([
        serde_json::json!({"jsonrpc":"2.0","id":"sk-proj-FAKE_CREDENTIAL_0123456789","method":"ping"}),
        serde_json::json!({"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"cg_situation_inspect_v1","arguments":{"api_key":"OPAQUE_FAKE_CREDENTIAL"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":21,"method":"resources/read","params":{"uri":"cg://contracts/1.0/catalog","_meta":{"access_token":"OPAQUE_FAKE_CREDENTIAL"}}}),
        serde_json::json!({"jsonrpc":"2.0","id":23,"method":"ping","params":{"nested":[{"ＪＷＴ＿ＳＥＣＲＥＴ":"OPAQUE_FAKE_CREDENTIAL"}]}}),
        serde_json::json!({"jsonrpc":"2.0","id":"ghp_FAKE_CREDENTIAL_012345678901","method":"ping"}),
        serde_json::json!({"jsonrpc":"2.0","id":22,"method":"ping"}),
    ]);
    let input: String = frames.iter().map(|v| format!("{v}\n")).collect();
    let output = run_interactive(&input);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("FAKE_CREDENTIAL"));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("FAKE_CREDENTIAL"));
    let messages: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for response in &messages[6..11] {
        assert!(response["id"].is_null());
        assert_eq!(response["error"]["message"], "Invalid Request");
    }
    assert_eq!(messages[11]["id"], 22);
    assert!(messages[11]["result"]["_meta"]["cg/correlation_id"].is_string());
    let frame = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"OPAQUE_FAKE_CREDENTIAL","version":"1.0"}}});
    let output = run(&BINDING, format!("{frame}\n").as_bytes());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("FAKE_CREDENTIAL"));
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["error"]["message"], "Client admission denied");
    assert!(!response.to_string().contains("FAKE_CREDENTIAL"));
}

#[test]
fn runtime_configuration_and_diagnostics_are_bounded() {
    let diagnostics = run(&["--diagnostics"], b"");
    assert!(diagnostics.status.success());
    let value: Value = serde_json::from_slice(&diagnostics.stderr).unwrap();
    assert_eq!(value["max_in_flight"], 1);
    assert_eq!(value["automatic_retry"], false);
    let path = std::env::temp_dir().join(format!("cg-runtime-limits-{}.json", std::process::id()));
    let path_text = path.to_str().unwrap();
    let args: Vec<_> = BINDING
        .into_iter()
        .chain(["--runtime-limits", path_text])
        .collect();
    for configuration in [
        serde_json::json!({"input_bytes":1024,"output_bytes":1024,"requests":20,"request_timeout_ms":20,"idle_timeout_ms":20,"write_timeout_ms":20}).to_string(),
        "{\"api_key\":\"secret\"}".into(),
        "{".into(),
        " ".repeat(4097),
        serde_json::json!({"input_bytes":0,"output_bytes":1024,"requests":20,"request_timeout_ms":20,"idle_timeout_ms":20,"write_timeout_ms":20}).to_string(),
    ] {
        std::fs::write(&path, &configuration).unwrap();
        let output = run(&args, b"");
        assert_eq!(output.status.success(), serde_json::from_str::<Value>(&configuration).ok().is_some_and(|value| value["input_bytes"] == 1024));
        assert!(!String::from_utf8(output.stderr).unwrap().contains("secret"));
    }
    std::fs::write(&path, [0xff]).unwrap();
    assert_eq!(run(&args, b"").status.code(), Some(2));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(run(&args, b"").status.code(), Some(2));
    assert_eq!(run(&["--runtime-limits"], b"").status.code(), Some(2));
    assert_eq!(
        run(&["bad", "--runtime-limits", "file"], b"").status.code(),
        Some(2)
    );
}

#[test]
fn asymmetric_stdio_limits_include_lf_and_reject_compression() {
    let path = std::env::temp_dir().join(format!("cg-directional-{}.json", std::process::id()));
    let mut args = BINDING.to_vec();
    args.extend(["--runtime-limits", path.to_str().unwrap()]);
    let mut config = serde_json::json!({"max_inbound_frame_bytes":1024,"max_outbound_frame_bytes":4096,
        "max_message_bytes":2048,"requests":20,"request_timeout_ms":1000,"idle_timeout_ms":1000,"write_timeout_ms":1000});
    for rx in [1024, 4096] {
        config["max_inbound_frame_bytes"] = rx.into();
        std::fs::write(&path, config.to_string()).unwrap();
        let mut frame = b"{}".to_vec();
        frame.resize(rx.min(2048) - 1, b' ');
        frame.push(b'\n');
        assert!(run(&args, &frame).status.success());
        frame.insert(2, b' ');
        let result = run(&args, &frame);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&b"SECRET".repeat(8192)).unwrap();
    let mut compressed = encoder.finish().unwrap();
    assert!(compressed.len() < 2048);
    compressed.push(b'\n');
    let result = run(&args, &compressed);
    assert!(!String::from_utf8_lossy(&result.stderr).contains("SECRET"));
    let response: Value =
        serde_json::from_slice(result.stdout.split(|b| *b == b'\n').next().unwrap()).unwrap();
    assert_eq!(response["error"]["code"], -32700);
    std::fs::remove_file(path).unwrap();
}

#[cfg(target_os = "linux")]
#[path = "support/diagnostic_disclosure.rs"]
mod diagnostic_disclosure;
