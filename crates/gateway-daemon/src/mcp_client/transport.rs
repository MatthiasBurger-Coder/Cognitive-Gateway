//! Bounded newline JSON-RPC transport. No inherited environment or stderr export.
use super::{CallContext, Error, Limits};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    runtime::{Builder, Runtime},
};

/// Infrastructure-only port: implementations must honor the context on every IO.
pub trait Transport: Send {
    fn send(&mut self, frame: &[u8], context: &CallContext) -> Result<(), Error>;
    fn receive(&mut self, context: &CallContext) -> Result<Vec<u8>, Error>;
    /// Only waiting for bytes uses this deadline. Active authority checks and
    /// decoding retain the original operation deadline; queued complete frames
    /// must still be drained after a short wait expires. Unknown transports
    /// refuse this contract rather than silently skipping invalidations.
    fn receive_with_wait_deadline(
        &mut self,
        _context: &CallContext,
        _wait_deadline: Instant,
    ) -> Result<Vec<u8>, Error> {
        Err(Error::Unsupported)
    }
    fn close(&mut self);
}
pub trait TransportFactory: Send + Sync {
    fn open(&self, context: &CallContext, limits: &Limits) -> Result<Box<dyn Transport>, Error>;
    fn contains_secret(&self, _candidate: &str) -> bool {
        false
    }
    fn connection_closed(&self) {}
    fn permits_tool(&self, _connector: &str, _server: &str, _tool: &str) -> Result<(), Error> {
        Ok(())
    }
}

/// Reloadable in-process secret store adapter. Production deployments can
/// implement ConnectorSecretResolver with an OS keyring or secret manager.
pub struct ReloadableCredentialResolver {
    profiles:
        std::sync::RwLock<BTreeMap<String, gateway_application::connectors::ResolvedCredential>>,
}
/// Explicit value redactor for adapters that must retain provider diagnostics.
/// It owns copies of secret values and exposes only the redacted projection.
pub struct SecretRedactor(Option<Vec<String>>);
impl SecretRedactor {
    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a str>) -> Self {
        let mut values = Vec::new();
        let mut remaining = 65_536usize;
        for secret in secrets.into_iter().filter(|s| !s.is_empty()) {
            let Some(budget) = remaining.checked_sub(secret.len()) else {
                return Self(None);
            };
            if values.len() == 64 {
                return Self(None);
            }
            values.push(secret.to_owned());
            remaining = budget;
        }
        Self(Some(values))
    }

    pub fn redact(&self, input: &str) -> String {
        use gateway_application::codex::security::{REDACTED, credential_text, redact_diagnostic};

        let Some(secrets) = &self.0 else {
            return REDACTED.to_owned();
        };
        if credential_text(input) {
            return REDACTED.to_owned();
        }
        let mut spans = Vec::new();
        for secret in secrets {
            for (start, _) in input.match_indices(secret) {
                if spans.len() == 8_192 {
                    return REDACTED.to_owned();
                }
                spans.push((start, start + secret.len()));
            }
        }
        spans.sort_unstable();
        let mut output = String::new();
        let mut end = 0;
        for (start, next_end) in spans {
            if start >= end {
                output.push_str(&input[end..start]);
                output.push_str(REDACTED);
            }
            end = end.max(next_end);
        }
        output.push_str(&input[end..]);
        redact_diagnostic(&output).to_owned()
    }
}
impl ReloadableCredentialResolver {
    pub fn new() -> Self {
        Self {
            profiles: std::sync::RwLock::new(BTreeMap::new()),
        }
    }
    pub fn replace(
        &self,
        profile: &gateway_application::connectors::CredentialProfileRef,
        credential: gateway_application::connectors::ResolvedCredential,
    ) {
        self.profiles
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(profile.as_str().to_owned(), credential);
    }
    pub fn remove(&self, profile: &gateway_application::connectors::CredentialProfileRef) {
        self.profiles
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(profile.as_str());
    }
}
impl Default for ReloadableCredentialResolver {
    fn default() -> Self {
        Self::new()
    }
}
impl gateway_application::connectors::ConnectorSecretResolver for ReloadableCredentialResolver {
    fn resolve(
        &self,
        profile: &gateway_application::connectors::CredentialProfileRef,
    ) -> Result<
        gateway_application::connectors::ResolvedCredential,
        gateway_application::connectors::ConnectorFailureCode,
    > {
        self.profiles
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(profile.as_str())
            .map(|c| {
                gateway_application::connectors::ResolvedCredential::new(
                    c.environment.clone(),
                    c.scope.clone(),
                    c.generation,
                )
            })
            .ok_or(gateway_application::connectors::ConnectorFailureCode::CredentialUnavailable)
    }
}

/// Production composition wrapper: resolves on each connection, validates the
/// configured identity and enforces the resolved tool allowlist before dispatch.
pub struct CredentialedStdioFactory {
    config: StdioConfig,
    resolver: std::sync::Arc<dyn gateway_application::connectors::ConnectorSecretResolver>,
    profile: gateway_application::connectors::CredentialProfileRef,
    connector: String,
    server: String,
    active_scope: std::sync::Mutex<Option<gateway_application::connectors::CredentialScope>>,
    active_secrets: std::sync::Mutex<Vec<String>>,
}
impl CredentialedStdioFactory {
    pub fn new(
        config: StdioConfig,
        resolver: std::sync::Arc<dyn gateway_application::connectors::ConnectorSecretResolver>,
        profile: gateway_application::connectors::CredentialProfileRef,
        connector: impl Into<String>,
        server: impl Into<String>,
    ) -> Self {
        Self {
            config,
            resolver,
            profile,
            connector: connector.into(),
            server: server.into(),
            active_scope: std::sync::Mutex::new(None),
            active_secrets: std::sync::Mutex::new(Vec::new()),
        }
    }
}
impl TransportFactory for CredentialedStdioFactory {
    fn open(&self, context: &CallContext, limits: &Limits) -> Result<Box<dyn Transport>, Error> {
        use gateway_application::connectors::ConnectorFailureCode as C;
        self.connection_closed();
        if self
            .config
            .environment
            .keys()
            .any(|key| credential_like_key(key))
        {
            return Err(Error::Configuration);
        }
        let credential = self
            .resolver
            .resolve(&self.profile)
            .map_err(|code| match code {
                C::AuthenticationFailed => Error::Authentication,
                _ => Error::CredentialUnavailable,
            })?;
        if credential.scope.connector.as_str() != self.connector
            || credential.scope.server.as_str() != self.server
        {
            return Err(Error::CredentialScopeDenied);
        }
        let config = StdioConfig {
            policy: self.config.policy,
            executable: self.config.executable.clone(),
            arguments: self.config.arguments.clone(),
            directory: self.config.directory.clone(),
            environment: self.config.environment.clone(),
        }
        .with_credential_environment(&credential)?;
        let transport = config.open_resolved(context, limits)?;
        *self
            .active_secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = credential
            .environment
            .values()
            .filter(|v| !v.is_empty())
            .cloned()
            .collect();
        *self.active_scope.lock().unwrap_or_else(|e| e.into_inner()) = Some(credential.scope);
        Ok(transport)
    }
    fn permits_tool(&self, connector: &str, server: &str, tool: &str) -> Result<(), Error> {
        if connector != self.connector || server != self.server {
            return Err(Error::CredentialScopeDenied);
        }
        let scope = self.active_scope.lock().unwrap_or_else(|e| e.into_inner());
        if scope
            .as_ref()
            .is_some_and(|s| s.permits(connector, server, tool))
        {
            Ok(())
        } else {
            Err(Error::CredentialScopeDenied)
        }
    }
    fn contains_secret(&self, candidate: &str) -> bool {
        self.active_secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|secret| candidate.contains(secret))
    }
    fn connection_closed(&self) {
        self.active_secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.active_scope.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Trusted operator configuration; arguments/environment are never taken from proposals.
/// No Debug implementation: configuration may hold adapter-resolved credentials.
pub struct StdioConfig {
    pub policy: crate::sandbox::ProcessPolicy,
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub directory: PathBuf,
    pub environment: BTreeMap<String, String>,
}
impl StdioConfig {
    /// Build an effective launch configuration with only explicitly scoped
    /// credential variables. Credential keys may not replace operator config.
    pub fn with_credential_environment(
        mut self,
        credentials: &gateway_application::connectors::ResolvedCredential,
    ) -> Result<Self, Error> {
        for (key, value) in &credentials.environment {
            if !valid_credential_key(key) || value.is_empty() || self.environment.contains_key(key)
            {
                return Err(Error::Configuration);
            }
            self.environment.insert(key.clone(), value.clone());
        }
        Ok(self)
    }
}
pub(super) fn valid_credential_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && credential_like_key(key)
}
fn credential_like_key(key: &str) -> bool {
    [
        "TOKEN",
        "PASSWORD",
        "SECRET",
        "API_KEY",
        "AUTH",
        "CREDENTIAL",
        "PRIVATE_KEY",
    ]
    .iter()
    .any(|marker| key.contains(marker))
}
struct StdioTransport {
    executor: Runtime,
    child: Child,
    input: Option<ChildStdin>,
    output: ChildStdout,
    pending: Vec<u8>,
    inbound_overflow: bool,
    max_inbound_frame_bytes: usize,
    max_outbound_frame_bytes: usize,
    shutdown: Duration,
}
impl TransportFactory for StdioConfig {
    fn open(&self, context: &CallContext, limits: &Limits) -> Result<Box<dyn Transport>, Error> {
        if self.environment.keys().any(|key| credential_like_key(key)) {
            return Err(Error::Configuration);
        }
        self.open_resolved(context, limits)
    }
}
impl StdioConfig {
    fn launch_command(&self, limits: &Limits) -> Option<Command> {
        use crate::sandbox::{Budget, ProcessPolicy, offline};
        match self.policy {
            ProcessPolicy::TrustedHost => {
                eprintln!("sandbox stdio trusted_host launch");
                let mut command = Command::new(&self.executable);
                command
                    .args(&self.arguments)
                    .current_dir(&self.directory)
                    .env_clear()
                    .envs(&self.environment);
                Some(command)
            }
            ProcessPolicy::Offline => {
                if !self.environment.is_empty() {
                    return None;
                }
                let (script, arguments) = self.arguments.split_first()?;
                let command = offline(
                    &self.executable,
                    script.as_ref(),
                    arguments,
                    Budget {
                        wall: limits.call_timeout,
                        memory: 268_435_456,
                        cpu: limits.call_timeout.as_secs().max(1),
                        output: None,
                    },
                )?;
                eprintln!(
                    "sandbox stdio offline launch wall_ms={}",
                    limits.call_timeout.as_millis()
                );
                Some(command.into())
            }
        }
    }

    fn open_resolved(
        &self,
        context: &CallContext,
        limits: &Limits,
    ) -> Result<Box<dyn Transport>, Error> {
        context.check()?;
        limits.validate()?;
        if !self.executable.is_absolute() || !self.directory.is_absolute() {
            return Err(Error::Configuration);
        }
        let executor = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Error::Unavailable)?;
        let child = {
            let _entered = executor.enter();
            let mut command = self.launch_command(limits).ok_or_else(|| {
                eprintln!("sandbox stdio denied");
                Error::Configuration
            })?;
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| Error::Unavailable)?
        };
        let mut child = child;
        let pid = child.id().unwrap_or_default();
        eprintln!("sandbox stdio spawned pid={pid}");
        let input = child.stdin.take();
        let mut output = child.stdout.take().ok_or(Error::Unavailable)?;
        if matches!(self.policy, crate::sandbox::ProcessPolicy::Offline) {
            // The trusted bootstrap acknowledges seccomp installation before
            // any MCP frames or untrusted code can cross the boundary.
            loop {
                context.check()?;
                match executor.block_on(async {
                    tokio::time::timeout(context.slice(), output.read_u8()).await
                }) {
                    Err(_) => continue,
                    Ok(Ok(b'!')) => break,
                    _ => {
                        eprintln!("sandbox stdio offline unavailable pid={pid}");
                        return Err(Error::Unavailable);
                    }
                }
            }
            eprintln!(
                "sandbox stdio offline ready pid={}",
                child.id().unwrap_or_default()
            );
        }
        Ok(Box::new(StdioTransport {
            executor,
            child,
            input,
            output,
            pending: Vec::new(),
            inbound_overflow: false,
            max_inbound_frame_bytes: limits.inbound_bytes(),
            max_outbound_frame_bytes: limits.outbound_bytes(),
            shutdown: limits.shutdown,
        }))
    }
}
impl Transport for StdioTransport {
    fn send(&mut self, frame: &[u8], context: &CallContext) -> Result<(), Error> {
        if frame.len() > self.max_outbound_frame_bytes || frame.contains(&b'\n') {
            return Err(Error::Limit);
        }
        let input = self.input.as_mut().ok_or(Error::Unavailable)?;
        let mut bytes = Vec::with_capacity(frame.len() + 1);
        bytes.extend_from_slice(frame);
        bytes.push(b'\n');
        let mut offset = 0;
        while offset < bytes.len() {
            context.check()?;
            match self.executor.block_on(async {
                tokio::time::timeout(context.slice(), input.write(&bytes[offset..])).await
            }) {
                Ok(Ok(0)) | Ok(Err(_)) => return Err(Error::Unavailable),
                Ok(Ok(n)) => offset += n,
                Err(_) => (),
            }
        }
        Ok(())
    }
    fn receive(&mut self, context: &CallContext) -> Result<Vec<u8>, Error> {
        self.receive_with_wait_deadline(context, context.deadline)
    }
    fn receive_with_wait_deadline(
        &mut self,
        context: &CallContext,
        wait_deadline: Instant,
    ) -> Result<Vec<u8>, Error> {
        context.check()?;
        if self.inbound_overflow {
            return Err(Error::Limit);
        }
        if let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            if end > self.max_inbound_frame_bytes {
                self.pending.drain(..=end);
                return Err(Error::Limit);
            }
            let tail = self.pending.split_off(end + 1);
            self.pending.pop();
            return Ok(std::mem::replace(&mut self.pending, tail));
        }
        loop {
            let remaining_bytes = self
                .max_inbound_frame_bytes
                .checked_sub(self.pending.len())
                .ok_or(Error::Limit)?;
            let remaining = wait_deadline.saturating_duration_since(Instant::now());
            let mut chunk = [0; 4096];
            // One extra byte distinguishes a legal delimiter from overflow.
            let size = chunk.len().min(remaining_bytes + 1);
            match self.executor.block_on(async {
                // Tokio polls the read before the timeout, including at zero:
                // already-ready pipe bytes are drained even after a slow live
                // guard consumed the polling interval. No fresh wait is added.
                tokio::time::timeout(
                    context.slice().min(remaining),
                    self.output.read(&mut chunk[..size]),
                )
                .await
            }) {
                Ok(Ok(0)) | Ok(Err(_)) => return Err(Error::Unavailable),
                Ok(Ok(n)) => {
                    if let Some(end) = chunk[..n].iter().position(|b| *b == b'\n') {
                        self.pending.extend_from_slice(&chunk[..end]);
                        let tail = chunk[end + 1..n].to_vec();
                        return Ok(std::mem::replace(&mut self.pending, tail));
                    }
                    if n > remaining_bytes {
                        // The delimiter is still unread. Never decode a suffix on retry.
                        self.inbound_overflow = true;
                        return Err(Error::Limit);
                    }
                    self.pending.extend_from_slice(&chunk[..n]);
                }
                Err(_) if Instant::now() >= wait_deadline => return Err(Error::Timeout),
                Err(_) => (),
            }
            context.check()?;
        }
    }
    fn close(&mut self) {
        self.input.take();
        if let Some(pid) = self.child.id() {
            eprintln!("sandbox stdio closing pid={pid}");
        }
        self.executor.block_on(async {
            if tokio::time::timeout(self.shutdown, self.child.wait())
                .await
                .is_err()
            {
                let _ = self.child.start_kill();
                let _ = tokio::time::timeout(self.shutdown, self.child.wait()).await;
            }
        });
    }
}
impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
#[path = "transport_credential_tests.rs"]
mod credential_tests;

#[cfg(all(test, unix))]
#[path = "transport_polling_tests.rs"]
mod polling_tests;
