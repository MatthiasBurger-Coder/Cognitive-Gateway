use gateway_daemon::model_adapters::AdapterKind;
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

pub fn server(
    kind: AdapterKind,
    status: u16,
    response: String,
    delay: Duration,
    secret: bool,
) -> (String, thread::JoinHandle<Value>) {
    server_observed(kind, status, response, delay, secret, None)
}
pub fn server_observed(
    kind: AdapterKind,
    status: u16,
    response: String,
    delay: Duration,
    secret: bool,
    accepted: Option<std::sync::mpsc::Sender<()>>,
) -> (String, thread::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut stream, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(error) => panic!("fixture request missing: {error}"),
            }
        };
        // Accepted sockets inherit nonblocking mode on Windows.
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0; 8192];
        let (start, length) = loop {
            let n = stream.read(&mut chunk).unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&chunk[..n]);
            if let Some(i) = bytes.windows(4).position(|s| s == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..i]);
                let len: usize = headers
                    .lines()
                    .find_map(|s| {
                        s.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(str::to_owned)
                    })
                    .unwrap()
                    .parse()
                    .unwrap();
                if bytes.len() >= i + 4 + len {
                    break (i + 4, len);
                }
            }
        };
        let headers = String::from_utf8_lossy(&bytes[..start]);
        let path = if kind == AdapterKind::LocalServiceV1 {
            "/v1/invoke"
        } else {
            "/v1/chat/completions"
        };
        assert!(headers.starts_with(&format!("POST {path} HTTP/1.1")));
        assert_eq!(
            headers.contains("Authorization: Bearer runtime-secret"),
            secret
        );
        let body: Value = serde_json::from_slice(&bytes[start..start + length]).unwrap();
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["role"], "user");
        assert!(!body.to_string().contains("runtime-secret"));
        if let Some(accepted) = accepted {
            accepted.send(()).unwrap();
        }
        thread::sleep(delay);
        let _ = write!(
            stream,
            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
        body
    });
    (endpoint, handle)
}
