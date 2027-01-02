//! Read-only operator API. The deployment owns TLS, sessions and policy facts.
//! This adapter starts no listener and supplies no default authority.
pub mod activity;

use crate::mcp_client::McpConnectorHost;
use gateway_application::policy_application::ResolvedStepPolicyInput;
use gateway_application::{connector_resilience::ConnectorHealth, connectors::ConnectorTarget};
use gateway_domain::{CapabilityClass, ContextScopeId, NonEmptyText, ReferenceId};
use gateway_policy::{PolicyAuthority, PolicyDecision, PolicyEngine, ProcessReadiness};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

/// Parsed HTTP fields. The listener must reject duplicate headers/cookies,
/// transfer encoding and bodies before dispatch. Never log the session cookie.
pub struct Request<'a> {
    pub method: &'a str,
    pub host: &'a str,
    pub origin: Option<&'a str>,
    pub operator_header: Option<&'a str>,
    pub session_cookie: Option<&'a str>,
    pub raw_target: &'a str,
    pub expected_revision: Option<&'a str>,
}

pub struct Response {
    pub status: u16,
    pub headers: &'static [(&'static str, &'static str)],
    pub body: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Invalid,
    Unauthenticated,
    Denied,
    Stale,
    Unavailable,
}

impl Failure {
    fn diagnostic(self) -> (u16, &'static str) {
        match self {
            Self::Invalid => (400, "invalid_request"),
            Self::Unauthenticated => (401, "unauthenticated"),
            Self::Denied => (403, "denied"),
            Self::Stale => (409, "stale_revision"),
            Self::Unavailable => (503, "unavailable"),
        }
    }
}

/// Required capability identifier. This contract registers no catalog entry.
pub const HEALTH_READ: &str = "operator.connector.health.read";
pub const LIMITS_READ: &str = "operator.connector.limits.read";

#[derive(Clone, Copy)]
enum Read {
    Health,
    Limits,
}

/// Fresh server-side inputs for the exact object. Never accept these from HTTP.
pub struct HealthPolicy {
    pub principal: ReferenceId,
    pub target: ConnectorTarget,
    pub authority: PolicyAuthority,
    pub step: ResolvedStepPolicyInput,
}

impl HealthPolicy {
    fn check(
        &self,
        principal: &ReferenceId,
        target: &ConnectorTarget,
        read: Read,
    ) -> Result<(), Failure> {
        let required = match read {
            Read::Health => HEALTH_READ,
            Read::Limits => LIMITS_READ,
        };
        if self.principal != *principal || self.target != *target {
            return Err(Failure::Denied);
        }
        check_inspection(&self.authority, &self.step, required)
    }
}

fn check_inspection(
    authority: &PolicyAuthority,
    step: &ResolvedStepPolicyInput,
    required: &str,
) -> Result<(), Failure> {
        if step.process != ProcessReadiness::Eligible
            || step.capabilities.len() != 1
            || !step.capabilities.iter().any(|(id, definition)| {
                id.as_str() == required
                    && definition.id() == id
                    && definition.class() == CapabilityClass::Inspect
            })
            || PolicyEngine::evaluate(authority, &step.as_input()).decision
                != PolicyDecision::Allow
        {
            return Err(Failure::Denied);
        }
        Ok(())
}

pub struct Binding<'a> {
    pub host: &'a McpConnectorHost,
    pub policy: HealthPolicy,
    /// Current public deployment revision of this binding.
    pub revision: u64,
}

/// Implementations resolve a live session, check current scoped permission
/// and persist content-free audit. Health-only deployments fail closed for limits.
/// A session token is never a principal and a dashboard token is never valid.
pub trait Authority {
    fn authenticate(&self, cookie: &str) -> Result<ReferenceId, Failure>;
    fn authorize_health_read(
        &self,
        principal: &ReferenceId,
        target: &ConnectorTarget,
    ) -> Result<Binding<'_>, Failure>;
    fn audit_health_read(
        &self,
        principal: Option<&ReferenceId>,
        target: Option<&ConnectorTarget>,
        outcome: Result<(), Failure>,
    ) -> Result<(), Failure>;

    fn authorize_limits_read(
        &self,
        _principal: &ReferenceId,
        _target: &ConnectorTarget,
    ) -> Result<Binding<'_>, Failure> {
        Err(Failure::Denied)
    }

    fn audit_limits_read(
        &self,
        _principal: Option<&ReferenceId>,
        _target: Option<&ConnectorTarget>,
        _outcome: Result<(), Failure>,
    ) -> Result<(), Failure> {
        Err(Failure::Unavailable)
    }
}

fn target(raw: &str) -> Result<ConnectorTarget, Failure> {
    let (scope, connector) = raw
        .strip_prefix("/operator/v1/scopes/")
        .and_then(|path| path.split_once("/connectors/"))
        .ok_or(Failure::Invalid)?;
    for segment in [scope, connector] {
        if matches!(segment, "" | "." | "..")
            || segment.len() > 128
            || !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(Failure::Invalid);
        }
    }
    Ok(ConnectorTarget {
        scope: ContextScopeId::new(scope).map_err(|_| Failure::Invalid)?,
        connector: NonEmptyText::new(connector).map_err(|_| Failure::Invalid)?,
    })
}

fn snapshot(binding: Binding<'_>, expected: Option<&str>, read: Read) -> Result<Value, Failure> {
    let limits = match read {
        Read::Limits => Some(
            binding
                .host
                .admitted_limits()
                .map_err(|_| Failure::Denied)?,
        ),
        Read::Health => {
            binding
                .host
                .check_target_admission()
                .map_err(|_| Failure::Denied)?;
            None
        }
    };
    let revision = binding.revision.to_string();
    check_revision(&revision, expected)?;
    let observed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::Unavailable)?
        .as_secs();
    if let Some(limits) = limits {
        return Ok(json!({
            "source": "mcp_host",
            "revision": revision,
            "observed_at": observed,
            "expires_at": observed + 15,
            "limits": {
                "inbound_frame_bytes": limits.max_inbound_frame_bytes,
                "outbound_frame_bytes": limits.max_outbound_frame_bytes,
                "message_bytes": limits.max_message_bytes,
                "inventory_bytes": limits.inventory_bytes,
                "items": limits.items,
                "pages": limits.pages,
                "events_per_request": limits.events_per_request,
                "call_timeout_ns": limits.call_timeout.as_nanos(),
                "shutdown_ns": limits.shutdown.as_nanos(),
            }
        }));
    }
    let sample = binding.host.health_snapshot();
    let state = match sample.health {
        ConnectorHealth::Healthy if sample.succeeded == 0 => "unknown",
        ConnectorHealth::Healthy => "healthy",
        ConnectorHealth::Degraded => "degraded",
        ConnectorHealth::Unavailable => "unavailable",
    };
    Ok(json!({
        "source": "mcp_host",
        "revision": revision,
        "observed_at": observed,
        "expires_at": observed + 15,
        "partial": state == "unknown",
        "state": state,
    }))
}

fn check_revision(revision: &str, expected: Option<&str>) -> Result<(), Failure> {
    if let Some(value) = expected {
        if value.parse::<u64>().map(|n| n.to_string()).as_deref() != Ok(value) {
            return Err(Failure::Invalid);
        }
        if value != revision {
            return Err(Failure::Stale);
        }
    }
    Ok(())
}

fn session_cookie<'a>(port: u16, request: &Request<'a>) -> Result<&'a str, Failure> {
        let host = format!("127.0.0.1:{port}");
        if request.host != host
            || request
                .origin
                .is_some_and(|o| o != format!("https://{host}"))
            || request.operator_header != Some("1")
        {
            return Err(Failure::Denied);
        }
        if request.method != "GET" {
            return Err(Failure::Invalid);
        }
        request
            .session_cookie
            .filter(|value| !value.is_empty() && value.len() <= 4096)
            .ok_or(Failure::Unauthenticated)
}

/// Dispatch one parsed request from the dedicated loopback HTTPS listener.
/// The configured port is trusted deployment input, never a request field.
pub fn handle(port: u16, authority: &impl Authority, request: Request<'_>) -> Response {
    let mut principal = None;
    let mut selected = None;
    // Choose the audit operation even when authentication or origin checks fail.
    let (read, path) = match request.raw_target.strip_suffix("/limits") {
        Some(path) => (Read::Limits, Some(path)),
        None => (Read::Health, request.raw_target.strip_suffix("/health")),
    };
    let result = (|| {
        let cookie = session_cookie(port, &request)?;
        let identity = principal.insert(authority.authenticate(cookie)?);
        let object = selected.insert(target(path.ok_or(Failure::Invalid)?)?);
        let binding = match read {
            Read::Health => authority.authorize_health_read(identity, object)?,
            Read::Limits => authority.authorize_limits_read(identity, object)?,
        };
        if binding.host.configured_target() != object {
            return Err(Failure::Denied);
        }
        binding.policy.check(identity, object, read)?;
        snapshot(binding, request.expected_revision, read)
    })();
    let outcome = result.as_ref().map(|_| ()).map_err(|e| *e);
    let audited = match read {
        Read::Health => authority.audit_health_read(principal.as_ref(), selected.as_ref(), outcome),
        Read::Limits => authority.audit_limits_read(principal.as_ref(), selected.as_ref(), outcome),
    };
    response(audited, result)
}

fn response(audited: Result<(), Failure>, result: Result<Value, Failure>) -> Response {
    let (status, body) = match audited.map_err(|_| Failure::Unavailable).and(result) {
        Ok(value) => (200, value),
        Err(error) => {
            let (status, code) = error.diagnostic();
            (status, json!({"code": code}))
        }
    };
    Response {
        status,
        headers: &[
            ("Cache-Control", "no-store"),
            ("Content-Type", "application/json"),
            ("X-Content-Type-Options", "nosniff"),
            (
                "Content-Security-Policy",
                "default-src 'none'; frame-ancestors 'none'",
            ),
        ],
        body,
    }
}
