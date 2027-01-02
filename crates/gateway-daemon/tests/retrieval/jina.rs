use super::*;
use gateway_daemon::retrieval::jina::{JinaCodeEmbeddings, code_excerpt};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddrV4, TcpListener};
use std::thread;
use std::time::{Duration, Instant};

fn profile(port: u16) -> JinaCodeEmbeddings {
    JinaCodeEmbeddings::new(
        scope(),
        SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port),
        ContentDigest::new("a".repeat(64)).unwrap(),
        "Q4_K_M",
    )
    .unwrap()
}

fn mock(count: usize, respond: fn(Value) -> Value) -> (JinaCodeEmbeddings, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let adapter = profile(listener.local_addr().unwrap().port());
    listener.set_nonblocking(true).unwrap();
    let worker = thread::spawn(move || {
        let start = Instant::now();
        for _ in 0..count {
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(12) =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("mock listener: {e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = reader.by_ref().lines().map(Result::unwrap);
            assert_eq!(headers.next().unwrap(), "POST /v1/embeddings HTTP/1.1");
            let mut length = None;
            for line in headers {
                if line.is_empty() {
                    break;
                }
                assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
                if let Some(size) = line.strip_prefix("Content-Length: ") {
                    length = Some(size.parse::<usize>().unwrap());
                }
            }
            let mut body = vec![0; length.unwrap()];
            reader.read_exact(&mut body).unwrap();
            let reply = respond(serde_json::from_slice(&body).unwrap()).to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            )
            .unwrap();
        }
    });
    (adapter, worker)
}

fn synthetic(request: Value) -> Value {
    assert_eq!(
        request["model"],
        format!("jina-code-0.5b-nl2code-v1-last-Q4_K_M-{}", "a".repeat(64))
    );
    let input = request["input"].as_array().unwrap();
    let rows: Vec<_> = input
        .iter()
        .enumerate()
        .rev()
        .map(|(index, item)| {
            let s = item.as_str().unwrap();
            let mut vector = vec![0.0; 896];
            let hit = if let Some(query) =
                s.strip_prefix("Find the most relevant code snippet given the following query:\n")
            {
                assert_eq!(input.len(), 1);
                assert!(matches!(
                    query,
                    "Wo wird gezÃ¤hlt?" | "Where is counting implemented?"
                ));
                true
            } else {
                s.strip_prefix("Candidate code snippet:\n")
                    .unwrap()
                    .contains("fn count")
            };
            vector[usize::from(!hit)] = 1.0;
            json!({"index":index,"embedding":vector})
        })
        .collect();
    json!({"model":request["model"],"data":rows})
}

fn index<'a>(
    repo: &'a RepositoryLexicalAdapter,
    adapter: &'a JinaCodeEmbeddings,
) -> VectorIndexAdapter<'a> {
    VectorIndexAdapter::new(
        RetrievalSourceId::new("vector").unwrap(),
        RetrievalStrategyId::new("semantic").unwrap(),
        repo,
        adapter,
        adapter.model().clone(),
    )
}

#[test]
fn scoped_nl2code_keeps_revision_and_lines_then_degrades_on_outage() {
    let fixture = Fixture::new();
    let code = "fn count() -> u32 {\n    42\n}\n";
    fs::write(fixture.0.join("z@count.rs"), code).unwrap();
    let repo = repository(&fixture.0);
    let (adapter, worker) = mock(3, synthetic);
    let vector = index(&repo, &adapter);
    vector.build().unwrap();
    let port = FederatedRetrievalPort {
        adapters: vec![&repo, &vector],
        fusion: fusion(),
        reranker: None,
    };
    for query in ["Wo wird gezÃ¤hlt?", "Where is counting implemented?"] {
        let batch = port
            .retrieve(&plan(query, true), RetrievalRound(n(1)), &usage())
            .unwrap();
        let fragment = &batch.input().results[0].fragment;
        let excerpt = code_excerpt(fragment).unwrap();
        assert_eq!(excerpt.path, "z@count.rs");
        assert_eq!(excerpt.revision, fragment.snapshot.as_str());
        assert_eq!(excerpt.lines, 1..=3);
        assert_eq!(excerpt.content, code);
    }
    worker.join().unwrap();
    let fallback = port
        .retrieve(&plan("ADR-011", true), RetrievalRound(n(1)), &usage())
        .unwrap();
    assert_eq!(fallback.input().status, RetrievalStatus::Degraded);
    assert_eq!(
        code_excerpt(&fallback.input().results[0].fragment)
            .unwrap()
            .path,
        "docs/ADR-011.md"
    );
    fs::write(fixture.0.join("z@count.rs"), "fn changed() {}").unwrap();
    assert_eq!(
        vector.retrieve(plan("ADR-011", true).request()),
        Err(RetrievalError::StaleIndex)
    );
}

#[test]
fn malformed_vectors_or_wrong_model_never_publish() {
    let fixture = Fixture::new();
    let repo = repository(&fixture.0);
    let cases: [fn(Value) -> Value; 5] = [
        |r| {
            let mut v = synthetic(r);
            v["model"] = json!("foreign");
            v
        },
        |r| {
            let mut v = synthetic(r);
            v["data"][0]["embedding"] = json!([1.0]);
            v
        },
        |r| {
            let mut v = synthetic(r);
            v["data"][0]["index"] = json!(0);
            v
        },
        |r| {
            let mut v = synthetic(r);
            v["data"][0]["index"] = json!(999);
            v
        },
        |r| {
            let mut v = synthetic(r);
            v["data"][0]["embedding"] = json!(vec![0; 896]);
            v
        },
    ];
    for case in cases {
        let (adapter, worker) = mock(1, case);
        let vector = index(&repo, &adapter);
        assert!(vector.build().is_err());
        assert_eq!(vector.metadata(), None);
        worker.join().unwrap();
    }
}

#[test]
fn scope_sensitivity_and_profile_rejected_before_io() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let adapter = profile(listener.local_addr().unwrap().port());
    let fixture = Fixture::new();
    let repo = repository(&fixture.0);
    let mut request = EmbeddingRequest {
        scope: scope(),
        model: EmbeddingModelRequirement::Exact(adapter.model().clone()),
        fragments: repo
            .collect_fragments()
            .unwrap()
            .into_iter()
            .map(|(f, _)| f)
            .collect(),
    };
    request.scope = ContextScopeId::new("other-project").unwrap();
    assert_eq!(adapter.embed(&request), Err(RetrievalError::ScopeMismatch));
    request.scope = scope();
    let mut different = adapter.model().clone();
    different.digest = Some(ContentDigest::new("b".repeat(64)).unwrap());
    request.model = EmbeddingModelRequirement::Exact(different);
    assert_eq!(
        adapter.embed(&request),
        Err(RetrievalError::IncompatibleEmbedding)
    );
    request.model = EmbeddingModelRequirement::Exact(adapter.model().clone());
    request.fragments[1].quality = QualityMetadata::new(
        TrustClass::RetrievedContent,
        SensitivityClass::Secret,
        Confidence::Unknown,
        FreshnessStatus::Fresh,
        Uncertainty::None,
    );
    assert_eq!(adapter.embed(&request), Err(RetrievalError::InvalidPlan));
    assert!(
        JinaCodeEmbeddings::new(
            scope(),
            "192.0.2.1:1234".parse().unwrap(),
            ContentDigest::new("a".repeat(64)).unwrap(),
            "Q4_K_M"
        )
        .is_err()
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn ninth_document_is_a_passage_even_in_a_singleton_batch() {
    let fixture = Fixture::new();
    for i in 0..7 {
        fs::write(fixture.0.join(format!("{i}.rs")), "fn count() {}").unwrap();
    }
    let repo = repository(&fixture.0);
    let (adapter, worker) = mock(2, synthetic);
    let vector = index(&repo, &adapter);
    vector.build().unwrap();
    worker.join().unwrap();
    let mut metadata = vector.metadata().unwrap();
    let old = metadata.clone();
    metadata.model.version = EmbeddingModelVersion::new("nl2code-v1-last-Q8_0").unwrap();
    assert_eq!(
        old.ensure_compatible(&metadata),
        Err(RetrievalError::IncompatibleEmbedding)
    );
}
