use super::*;
use gateway_application::invocation_qualification::solver::{
    Identity, Observation, Reason, Runner,
};
use gateway_daemon::solver_profiles::{patch::Challenge, qwen::*};
use solver_fixture::{identity, observation, qualify_test};

struct Exact;
impl TokenizerPort for Exact {
    fn count(&self, r: &TokenCountRequest<'_>) -> Result<TokenCountResult, RenderDiagnostic> {
        let mut count = Counter.count(r)?;
        count.mode = CountMode::Exact;
        count.provenance = pin("fixture-whitespace");
        count.usage.framing_tokens = r.payload.split_whitespace().count() as u64;
        Ok(count)
    }
}
struct Resident(Identity);
impl Supervisor for Resident {
    fn observe(&self, _: u16) -> (u64, Result<Observation, Reason>) {
        (101, Ok(observation(&self.0)))
    }
}

#[test]
fn solver_local_proposal_checks_exact_usage_identity_and_bound_edit() {
    let kind = AdapterKind::LocalServiceV1;
    let (ir, rendered, binding) = fixture_with_counter(
        kind,
        |d, p| {
            d.permitted_capabilities.clear();
            p.adapter.id = id("ollama");
        },
        None,
        &Exact,
        true,
    );
    let mut i = identity();
    let t = &binding.profile;
    let p = &mut i.provenance;
    p.model = t.model.clone();
    p.runtime = ir.prepared().provider().data().adapter.clone();
    p.tokenizer.id = t.tokenizer.clone();
    p.tokenizer.revision = t.tokenizer_version.clone();
    p.renderer.id = t.renderer.clone();
    p.renderer.revision = t.template_version.clone();
    p.generation_profile = t.generation_profile.clone();
    i.runner = Runner::Local {
        artifact: p.model.digest.clone(),
        variant: id("1.7b"),
    };
    let resident = Resident(i);
    let before = context_content_digest(b"old");
    let challenge = Challenge {
        base: "a".repeat(40),
        binding: context_content_digest(b"ticket"),
        allowed: [("a.rs".into(), before.clone())].into(),
    };
    let cx = context();
    let request = || BoundedInvocationRequest {
        ir: &ir,
        rendered: &rendered,
        binding: &binding,
        context: &cx,
        max_output_bytes: 8192,
        reserved_cost_microunits: 7,
    };
    let mut qualified = qualify_test(&resident.0);
    assert!(LocalProposal::new(0, &resident, &mut qualified, &challenge).is_err());
    for mode in ["valid", "changed", "usage", "unavailable"] {
        let mut response = success(kind);
        let path = if mode == "changed" {
            "other.rs"
        } else {
            "a.rs"
        };
        response["content"]=json!(json!({"schema":"patch/v1","base":challenge.base,"binding":challenge.binding,
        "edits":[{"path":path,"before":before,"after":context_content_digest(b"new"),"content":"new"}]}).to_string());
        response["usage"]["prompt_tokens"] =
            json!(rendered.rendered().accounting().total_input_tokens + u64::from(mode == "usage"));
        let (endpoint, handle) = server(
            kind,
            if mode == "unavailable" { 503 } else { 200 },
            response.to_string(),
            Duration::ZERO,
            false,
        );
        let port = endpoint.rsplit_once(':').unwrap().1.parse().unwrap();
        let adapter = LocalProposal::new(port, &resident, &mut qualified, &challenge).unwrap();
        let result = adapter.invoke(request());

        assert_eq!(
            result.output.is_ok(),
            mode == "valid",
            "{mode}: {:?}",
            result.output
        );
        handle.join().unwrap();
        assert_eq!(
            adapter.receipt().is_some(),
            matches!(mode, "valid" | "changed")
        );
        assert!(adapter.invoke(request()).output.is_err());
    }
}

#[test]
fn solver_cpu_rejects_mismatched_runtime_before_dispatch() {
    let mut i = identity();
    let cx = context();
    let template = context_content_digest(b"template");
    let size = id("2.0b");
    let observe = |i: &Identity, port| {
        CpuSupervisor {
            port: 1,
            identity: i,
            template: &template,
            parameter_size: &size,
            context: &cx,
        }
        .observe(port)
        .1
        .err()
    };
    assert_eq!(observe(&i, 2), Some(Reason::IdentityDrift));
    i.concurrency = 2;
    assert_eq!(observe(&i, 1), Some(Reason::IdentityDrift));
    i.concurrency = 1;
    assert_eq!(observe(&i, 1), Some(Reason::Unhealthy));
}

#[test]
fn solver_authenticated_observation_and_operator_probe_agree() {
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
        process::Command,
    };
    let identity = identity();
    let p = &identity.provenance;
    let template = context_content_digest(b"template");
    let size = id("2.0b");
    let context = context();
    if let Ok(value) = std::env::var("CG_TEST_SOLVER_OBSERVATION_PORT") {
        let port = value.parse().unwrap();
        let supervisor = CpuSupervisor {
            port,
            identity: &identity,
            template: &template,
            parameter_size: &size,
            context: &context,
        };
        let (now, observed) = supervisor.observe(port);
        assert!(now > 0);
        assert_eq!(observed.unwrap().identity, identity);
        return;
    }
    let model = p.model.id.as_str();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let secret = "d".repeat(64);
    let response=json!({"schema":"solver-observation/v1","model_id":model,
        "model_version":p.model.revision,"variant":"1.7b","parameter_size":size,
        "artifact_digest":format!("sha256:{}",p.model.digest.as_str()),"runtime_version":p.runtime.revision,
        "template_digest":format!("sha256:{}",template.as_str()),"quantization":p.quantization,"context_tokens":identity.context_tokens}).to_string();
    let dir = std::env::temp_dir().join(format!("cg-test-probe-{}-{port}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let path = dir.join("token");
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .unwrap()
        .write_all(secret.as_bytes())
        .unwrap();
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        for _ in 0..3 {
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("missing authenticated probe: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"}") {
                let mut buf = [0; 1024];
                let count = socket.read(&mut buf).unwrap();
                assert!(count > 0 && bytes.len() < 8192);
                bytes.extend_from_slice(&buf[..count]);
            }
            let request = String::from_utf8(bytes).unwrap();
            assert!(request.contains(&format!("Authorization: Bearer {secret}")));
            assert!(request.contains("solver-observation/v1"));
            assert!(!request.contains("messages"));
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        }
    });
    let run = |cmd: &mut Command| {
        cmd.env("CG_MODEL_TOKEN_FILE", &path)
            .env(
                "CG_MODEL_TRUSTED_ORIGIN",
                format!("http://127.0.0.1:{port}"),
            )
            .output()
            .unwrap()
    };
    let child = run(Command::new(std::env::current_exe().unwrap())
        .env("CG_TEST_SOLVER_OBSERVATION_PORT", port.to_string())
        .args([
            "--exact",
            "solver_qwen::solver_authenticated_observation_and_operator_probe_agree",
        ]));
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stdout)
    );
    for (pin, ok) in [(p.model.digest.as_str(), true), (&"f".repeat(64), false)] {
        let output = run(Command::new(env!("CARGO_BIN_EXE_cg-solver-profile")).args([
            "probe-qwen",
            &port.to_string(),
            model,
            pin,
        ]));
        assert_eq!(output.status.success(), ok, "{output:?}");
    }
    handle.join().unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
