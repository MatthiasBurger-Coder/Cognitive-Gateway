//! Opt-in local nl2code profile. The operator owns the loopback server and artifact.
use super::{MAX_FILE_BYTES, digest};
use gateway_application::codex::security::credential_free_payload;
use gateway_application::ports::outbound::EmbeddingPort;
use gateway_domain::{
    ContentDigest, ContextScopeId, EmbeddingModel, EmbeddingModelId, EmbeddingModelRequirement,
    EmbeddingModelVersion, EmbeddingRequest, EmbeddingResult, EmbeddingVector, RetrievalError,
    RetrievedFragment, SensitivityClass, SourceKind, TrustClass,
};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    net::SocketAddrV4,
    num::NonZeroU64,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const DIM: usize = 896;
const MAX_REPLY: u64 = 512 * 1024;
const QUERY: &str = "Find the most relevant code snippet given the following query:\n";
const PASSAGE: &str = "Candidate code snippet:\n";

/// Whole retained file, not a claim about the precise matching line.
#[derive(Debug, PartialEq)]
pub struct CodeExcerpt<'a> {
    pub path: &'a str,
    pub revision: &'a str,
    pub lines: std::ops::RangeInclusive<usize>,
    pub content: &'a str,
}

pub fn code_excerpt(fragment: &RetrievedFragment) -> Option<CodeExcerpt<'_>> {
    if !matches!(
        fragment.provenance.source_kind(),
        SourceKind::Git | SourceKind::Repository
    ) || fragment.quality.trust() != TrustClass::RetrievedContent
        || fragment.quality.sensitivity() != SensitivityClass::Public
    {
        return None;
    }
    let content = fragment.content.as_str();
    let (path, revision) = fragment.provenance.source_reference().rsplit_once('@')?;
    if path.is_empty()
        || revision.is_empty()
        || !allowed(content)
        || digest(content.as_bytes()) != fragment.snapshot
    {
        return None;
    }
    Some(CodeExcerpt {
        path,
        revision,
        lines: 1..=content.lines().count(),
        content,
    })
}

fn allowed(text: &str) -> bool {
    text.len() as u64 <= MAX_FILE_BYTES && credential_free_payload(text.as_bytes())
}

pub struct JinaCodeEmbeddings {
    address: SocketAddrV4,
    scope: ContextScopeId,
    model: EmbeddingModel,
    alias: String,
}

impl JinaCodeEmbeddings {
    pub fn new(
        scope: ContextScopeId,
        address: SocketAddrV4,
        artifact: ContentDigest,
        quantization: &str,
    ) -> Result<Self, RetrievalError> {
        if !address.ip().is_loopback()
            || address.port() == 0
            || !(1..=32).contains(&quantization.len())
            || !quantization
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(RetrievalError::InvalidPlan);
        }
        let profile = format!("nl2code-v1-last-{quantization}");
        let alias = format!("jina-code-0.5b-{profile}-{}", artifact.as_str());
        let model = EmbeddingModel {
            id: EmbeddingModelId::new("jina-code-embeddings-0.5b")
                .map_err(|_| RetrievalError::InvalidPlan)?,
            version: EmbeddingModelVersion::new(profile)
                .map_err(|_| RetrievalError::InvalidPlan)?,
            digest: Some(artifact),
            dimensions: NonZeroU64::new(DIM as u64).expect("fixed nonzero dimension"),
        };
        Ok(Self {
            address,
            scope,
            model,
            alias,
        })
    }

    pub fn model(&self) -> &EmbeddingModel {
        &self.model
    }

    fn validate(&self, request: &EmbeddingRequest) -> Result<(), RetrievalError> {
        if request.scope != self.scope {
            return Err(RetrievalError::ScopeMismatch);
        }
        if request.model != EmbeddingModelRequirement::Exact(self.model.clone()) {
            return Err(RetrievalError::IncompatibleEmbedding);
        }
        if request.fragments.len() > super::MAX_FILES {
            return Err(RetrievalError::BudgetExceeded);
        }
        request.validate()?;
        // Check the entire request before the first byte leaves this process.
        for f in &request.fragments {
            if f.quality.sensitivity() != SensitivityClass::Public
                || !allowed(f.content.as_str())
                || digest(f.content.as_str().as_bytes()) != f.snapshot
            {
                return Err(RetrievalError::InvalidPlan);
            }
            match (f.provenance.source_kind(), f.quality.trust()) {
                (SourceKind::Caller, TrustClass::CallerInput) if request.fragments.len() == 1 => (),
                (SourceKind::Repository | SourceKind::Git, TrustClass::RetrievedContent) => (),
                _ => return Err(RetrievalError::InvalidPlan),
            }
        }
        Ok(())
    }

    fn batch(
        &self,
        sources: &[RetrievedFragment],
        remaining: Duration,
    ) -> Result<Vec<EmbeddingVector>, RetrievalError> {
        let input: Vec<_> = sources
            .iter()
            .map(|f| {
                let prefix = if f.provenance.source_kind() == SourceKind::Caller {
                    QUERY
                } else {
                    PASSAGE
                };
                format!("{prefix}{}", f.content.as_str())
            })
            .collect();
        let body =
            serde_json::json!({"model": self.alias, "input": input, "encoding_format":"float"});
        let bytes = post(self.address, &body.to_string(), remaining)?;
        let reply: Reply =
            serde_json::from_slice(&bytes).map_err(|_| RetrievalError::InvalidResult)?;
        if reply.model != self.alias || reply.data.len() != sources.len() {
            return Err(RetrievalError::IncompatibleEmbedding);
        }
        reply
            .data
            .into_iter()
            .map(|row| {
                let source = sources
                    .get(row.index)
                    .ok_or(RetrievalError::InvalidResult)?;
                if row.embedding.len() != DIM || row.embedding.iter().all(|v| *v == 0.0) {
                    return Err(RetrievalError::IncompatibleEmbedding);
                }
                Ok(EmbeddingVector {
                    fragment: source.id.clone(),
                    values: row.embedding,
                })
            })
            .collect()
    }
}

impl EmbeddingPort for JinaCodeEmbeddings {
    fn embed(&self, request: &EmbeddingRequest) -> Result<EmbeddingResult, RetrievalError> {
        let started = Instant::now();
        self.validate(request)?;
        let mut vectors = Vec::new();
        for sources in request.fragments.chunks(8) {
            let remaining = Duration::from_secs(8).saturating_sub(started.elapsed());
            if remaining.as_millis() == 0 {
                return Err(RetrievalError::TimedOut);
            }
            vectors.extend(self.batch(sources, remaining)?);
        }
        EmbeddingResult::new(request, self.model.clone(), vectors)
    }
}

#[derive(Deserialize)]
struct Reply {
    model: String,
    data: Vec<Row>,
}
#[derive(Deserialize)]
struct Row {
    index: usize,
    embedding: Vec<f32>,
}

fn post(address: SocketAddrV4, body: &str, remaining: Duration) -> Result<Vec<u8>, RetrievalError> {
    let unavailable = |_| RetrievalError::ServiceUnavailable;
    let mut child = Command::new(crate::curl::EXECUTABLE)
        .env_clear()
        .args([
            "-q",
            "--silent",
            "--noproxy",
            "*",
            "--proto",
            "=http",
            "--max-time",
            &format!("{:.3}", remaining.as_secs_f64()),
            "--max-filesize",
            &MAX_REPLY.to_string(),
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--write-out",
            "%{http_code}",
            &format!("http://{address}/v1/embeddings"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(unavailable)?;
    let mut bytes = Vec::new();
    let input = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(body.as_bytes());
    let output = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(MAX_REPLY + 4)
        .read_to_end(&mut bytes);
    let status = child.wait().map_err(unavailable)?;
    if status.code() == Some(28) {
        return Err(RetrievalError::TimedOut);
    }
    if input.is_err()
        || output.is_err()
        || !status.success()
        || !bytes.ends_with(b"200")
        || bytes.len() as u64 > MAX_REPLY + 3
    {
        return Err(RetrievalError::ServiceUnavailable);
    }
    bytes.truncate(bytes.len() - 3);
    Ok(bytes)
}
