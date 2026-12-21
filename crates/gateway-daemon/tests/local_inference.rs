use gateway_application::local_inference::{
    LocalInferenceError, LocalInferencePort, LocalInferenceRequest,
};
use gateway_daemon::local_inference::HttpLocalInferenceAdapter;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn request() -> LocalInferenceRequest {
    LocalInferenceRequest {
        schema_version: "1.0".into(),
        role: "semantic-interpreter".into(),
        input_contract: "local-inference/1.0".into(),
        output_contract: "semantic-proposal/1.0".into(),
        prompt: "Read README.md".into(),
        output_schema: json!({"type": "object"}),
    }
}

fn invoke(
    status: u16,
    body: String,
) -> Result<gateway_application::local_inference::LocalInferenceProposal, LocalInferenceError> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        write!(stream, "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let result = HttpLocalInferenceAdapter::new(endpoint, 2)
        .unwrap()
        .infer(&request());
    server.join().unwrap();
    result
}

fn valid_proposal() -> serde_json::Value {
    json!({"schema_version":"1.0", "kind":"proposal", "model_id":"replacement",
                      "artifact_digest":format!("sha256:{}", "a".repeat(64)),
                      "proposal":{"action":"read"}, "metrics":{},
                      "provenance": {"model_version":"1", "runtime":"replaceable", "runtime_version":"1",
                        "runtime_configuration":{"acceleration":"cpu"}, "prompt_version":"v1",
                        "template_digest":format!("sha256:{}", "b".repeat(64)),
                        "system_digest":format!("sha256:{}", "c".repeat(64)),
                        "input_contract":"local-inference/1.0", "output_contract":"semantic-proposal/1.0"}})
}

#[test]
fn provider_neutral_proposals_and_failures() {
    let valid = valid_proposal();
    assert_eq!(
        invoke(200, valid.to_string()).unwrap().model_id,
        "replacement"
    );
    assert_eq!(
        invoke(503, json!({"error":"runtime_unavailable"}).to_string()).unwrap_err(),
        LocalInferenceError::Unavailable
    );
    assert_eq!(
        invoke(200, "bad json".into()).unwrap_err(),
        LocalInferenceError::InvalidProposal
    );
    for (key, value) in [
        ("kind", json!("authoritative")),
        ("schema_version", json!("2.0")),
        ("model_id", json!("")),
        ("artifact_digest", json!("tag")),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert_eq!(
            invoke(200, bad.to_string()).unwrap_err(),
            LocalInferenceError::InvalidProposal
        );
    }
    for (key, value) in [
        ("model_version", json!("")),
        ("runtime", json!("")),
        ("runtime_version", json!("")),
        ("prompt_version", json!("")),
        ("template_digest", json!("mutable")),
        ("system_digest", json!("mutable")),
        ("runtime_configuration", json!(null)),
        ("input_contract", json!("foreign")),
        ("output_contract", json!("foreign")),
    ] {
        let mut bad = valid.clone();
        bad["provenance"][key] = value;
        assert_eq!(
            invoke(200, bad.to_string()).unwrap_err(),
            LocalInferenceError::InvalidProposal
        );
    }
    let mut missing = valid;
    missing.as_object_mut().unwrap().remove("provenance");
    assert_eq!(
        invoke(200, missing.to_string()).unwrap_err(),
        LocalInferenceError::InvalidProposal
    );
}

#[test]
fn unavailable_service_and_invalid_requests_are_bounded() {
    for endpoint in [
        "https://user:secret@localhost",
        "http://localhost/?token=secret",
        "http://localhost/\noutput = secret",
        "https:///missing-host",
    ] {
        assert!(matches!(
            HttpLocalInferenceAdapter::new(endpoint.into(), 1),
            Err(LocalInferenceError::InvalidRequest)
        ));
    }
    assert!(HttpLocalInferenceAdapter::new("file:///tmp/model".into(), 1).is_err());
    assert!(HttpLocalInferenceAdapter::new("https://localhost#fragment".into(), 1).is_err());
    assert!(HttpLocalInferenceAdapter::new("http://localhost".into(), 0).is_err());
    let adapter = HttpLocalInferenceAdapter::new("http://127.0.0.1:1".into(), 1).unwrap();
    assert_eq!(
        adapter.infer(&request()).unwrap_err(),
        LocalInferenceError::Unavailable
    );
    let mut invalid = request();
    invalid.prompt.clear();
    assert_eq!(
        adapter.infer(&invalid).unwrap_err(),
        LocalInferenceError::InvalidRequest
    );
    assert!(HttpLocalInferenceAdapter::from_environment().is_ok());
}

#[test]
fn silent_server_hits_transport_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let adapter = HttpLocalInferenceAdapter::new(endpoint, 1).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let start = std::time::Instant::now();
    thread::spawn(move || tx.send(adapter.infer(&request())).unwrap());
    assert_eq!(
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap_err(),
        LocalInferenceError::Timeout
    );
    assert!(start.elapsed() >= std::time::Duration::from_millis(800));
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn read_request(stream: &mut std::net::TcpStream) {
    let mut data = vec![0; 4096];
    let mut used = 0;
    loop {
        let n = stream.read(&mut data[used..]).unwrap();
        assert_ne!(n, 0);
        used += n;
        if let Some(split) = data[..used].windows(4).position(|b| b == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&data[..split]);
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .unwrap()
                .parse()
                .unwrap();
            if used >= split + 4 + length {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&data[..used]);
    assert!(text.starts_with("POST /v1/infer HTTP/1.1"));
    assert!(text.contains("semantic-interpreter"));
}

fn peer(listener: &TcpListener) -> std::net::TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    listener.set_nonblocking(true).unwrap();
    let mut socket = loop {
        if let Ok((socket, _)) = listener.accept() {
            break socket;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    read_request(&mut socket);
    socket
}

#[test]
fn bounded_inference_under_load() {
    use LocalInferenceError::*;
    // Run in a private process so the process-wide cap is deterministic.
    if std::env::var_os("CG_BOUNDS_CHILD").is_none() {
        let address = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "bounded_inference_under_load"])
            .env("CG_BOUNDS_CHILD", "1")
            .env_remove("CG_LOCAL_INFERENCE_PROXY")
            .env_remove("CG_LOCAL_INFERENCE_CA_BUNDLE")
            .env("CG_LOCAL_INFERENCE_MAX_CONCURRENT", "2")
            .env("CG_LOCAL_INFERENCE_MAX_ENCODED_BYTES", "4096")
            .env("CG_LOCAL_INFERENCE_MAX_DECODED_BYTES", "8192")
            .env("CG_LOCAL_INFERENCE_READ_TIMEOUT", "1")
            .env("CG_LOCAL_INFERENCE_TIMEOUT", "6")
            .env("CG_LOCAL_INFERENCE_ENDPOINT", format!("http://{address}"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let endpoint = std::env::var("CG_LOCAL_INFERENCE_ENDPOINT").unwrap();
    let listener = TcpListener::bind(endpoint.strip_prefix("http://").unwrap()).unwrap();
    // Each adapter must share the same admission counter.
    let adapter = || HttpLocalInferenceAdapter::from_environment().unwrap();
    let cancel = AtomicBool::new(false);
    thread::scope(|scope| {
        let run = || adapter().infer_cancellable(&request(), &cancel);
        let first = scope.spawn(run);
        let mut a = peer(&listener);
        let second = scope.spawn(run);
        let mut b = peer(&listener);
        let excess: Vec<_> = (0..32).map(|_| scope.spawn(run)).collect();
        for job in excess {
            assert_eq!(job.join().unwrap().unwrap_err(), Busy);
        }
        let start = Instant::now();
        cancel.store(true, Ordering::Release);
        for job in [first, second] {
            assert_eq!(job.join().unwrap().unwrap_err(), Cancelled);
        }
        assert!(start.elapsed() < Duration::from_secs(1));
        for socket in [&mut a, &mut b] {
            assert_eq!(socket.read(&mut [0; 1]).unwrap(), 0);
        }
    });

    let exchange = |header: &str, body: &[u8]| {
        thread::scope(|scope| {
            let job = scope.spawn(|| adapter().infer(&request()));
            let mut socket = peer(&listener);
            write!(socket, "HTTP/1.1 200 OK\r\n{header}\r\n\r\n").unwrap();
            let _ = socket.write_all(body);
            drop(socket);
            job.join().unwrap()
        })
    };
    let json = "Content-Type: application/json; charset=utf-8";
    let mut data = valid_proposal().to_string().into_bytes();
    data.resize(4096, b' ');
    exchange(json, &data).unwrap();
    data.push(b' ');
    assert_eq!(exchange(json, &data).unwrap_err(), ResponseTooLarge);
    assert_eq!(
        exchange(&format!("{json}\r\nContent-Length: 4097"), &data).unwrap_err(),
        ResponseTooLarge
    );
    let large = format!("{json}\r\nX-Pad: {}", "x".repeat(32768));
    assert_eq!(exchange(&large, &[]).unwrap_err(), ResponseTooLarge);
    for header in [
        "Content-Type: text/plain",
        "X-Test: missing",
        "Content-Type: application/json\r\nContent-Type: text/plain",
        "Content-Type: application/json\r\nContent-Encoding: br",
    ] {
        assert_eq!(
            exchange(header, &data[..4096]).unwrap_err(),
            UnsupportedResponse
        );
    }
    let gzip = format!("{json}\r\nContent-Encoding: gzip");
    let compress = |bytes: &[u8]| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    };
    data.resize(8192, b' ');
    exchange(&gzip, &compress(&data)).unwrap();
    data.resize(256 * 1024, b' ');
    let bomb = compress(&data);
    assert!(bomb.len() < 4096);
    assert_eq!(exchange(&gzip, &bomb).unwrap_err(), ResponseTooLarge);
    assert_eq!(exchange(&gzip, b"broken").unwrap_err(), InvalidProposal);
    thread::scope(|scope| {
        let job = scope.spawn(|| adapter().infer(&request()));
        let mut socket = peer(&listener);
        write!(
            socket,
            "HTTP/1.1 200 OK\r\n{json}\r\nTransfer-Encoding: chunked\r\n\r\n"
        )
        .unwrap();
        let start = Instant::now();
        while socket.write_all(b"8\r\n12345678\r\n").is_ok() {
            assert!(start.elapsed() < Duration::from_secs(3));
        }
        assert_eq!(job.join().unwrap().unwrap_err(), ResponseTooLarge);
    });
    thread::scope(|scope| {
        let short = HttpLocalInferenceAdapter::new(endpoint, 1).unwrap();
        let job = scope.spawn(move || short.infer(&request()));
        let mut socket = peer(&listener);
        write!(socket, "HTTP/1.1 200 OK\r\n{json}\r\n\r\n").unwrap();
        let start = Instant::now();
        while !job.is_finished() {
            let _ = socket.write_all(b" ");
            thread::sleep(Duration::from_millis(50));
            assert!(start.elapsed() < Duration::from_secs(3));
        }
        assert_eq!(job.join().unwrap().unwrap_err(), Timeout);
    });
    let start = Instant::now();
    assert_eq!(adapter().infer(&request()).unwrap_err(), Timeout);
    assert!(start.elapsed() < Duration::from_secs(3));
}
