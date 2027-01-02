//! Read-only projection of retained connector policy decisions for one session.
use super::{
    Failure, Request, Response, check_inspection, check_revision, response, session_cookie,
};
use crate::session_store::PostgresSessionStore;
use gateway_application::{
    policy_application::ResolvedStepPolicyInput,
    sessions::{CurrentAuthorityPort, OwnerBinding, Revision, SessionError, SessionId},
};
use gateway_domain::ContextScopeId;
use gateway_policy::PolicyAuthority;
use serde_json::json;

pub const ACTIVITY_READ: &str = "operator.session.activity.read";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub scope: ContextScopeId,
    pub session: SessionId,
}

/// These facts must come from the current host policy owner, never the URL.
pub struct Binding<'a> {
    pub store: &'a PostgresSessionStore,
    pub owner: OwnerBinding,
    pub target: Target,
    pub revision: Revision,
    pub authority: PolicyAuthority,
    pub step: ResolvedStepPolicyInput,
}

pub trait Authority: CurrentAuthorityPort {
    fn authenticate_owner(&self, cookie: &str) -> Result<OwnerBinding, Failure>;
    fn authorize_activity_read(
        &self,
        owner: &OwnerBinding,
        target: &Target,
    ) -> Result<Binding<'_>, Failure>;
    fn audit_activity_read(
        &self,
        owner: Option<&OwnerBinding>,
        target: Option<&Target>,
        outcome: Result<(), Failure>,
    ) -> Result<(), Failure>;
}

fn query(raw: &str) -> Result<(Target, u64, Option<bool>), Failure> {
    let path = raw
        .strip_prefix("/operator/v1/scopes/")
        .ok_or(Failure::Invalid)?;
    let mut parts = path.split('/');
    let scope = parts.next().ok_or(Failure::Invalid)?;
    if scope.is_empty()
        || scope.len() > 128
        || matches!(scope, "." | "..")
        || !scope
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || parts.next() != Some("sessions")
    {
        return Err(Failure::Invalid);
    }
    let session =
        SessionId::new(parts.next().ok_or(Failure::Invalid)?).map_err(|_| Failure::Invalid)?;
    if parts.next() != Some("activity") {
        return Err(Failure::Invalid);
    }
    let seconds = match parts.next() {
        Some("1h") => 3600,
        Some("24h") => 86400,
        Some("7d") => 604800,
        _ => return Err(Failure::Invalid),
    };
    let allowed = match parts.next() {
        Some("all") => None,
        Some("allowed") => Some(true),
        Some("denied") => Some(false),
        _ => return Err(Failure::Invalid),
    };
    if parts.next().is_some() {
        return Err(Failure::Invalid);
    }
    let scope = ContextScopeId::new(scope).map_err(|_| Failure::Invalid)?;
    Ok((Target { scope, session }, seconds, allowed))
}

fn refusal(error: SessionError) -> Failure {
    match error {
        SessionError::ScopeDenied
        | SessionError::AuthorityDenied
        | SessionError::ConsentRequired => Failure::Denied,
        SessionError::StaleRevision => Failure::Stale,
        _ => Failure::Unavailable,
    }
}

/// Route only session activity GETs here on the dedicated operator origin.
pub fn handle(port: u16, authority: &impl Authority, request: Request<'_>) -> Response {
    let mut principal = None;
    let mut selected = None;
    let result = (|| {
        let owner =
            principal.insert(authority.authenticate_owner(session_cookie(port, &request)?)?);
        let (target, seconds, allowed) = query(request.raw_target)?;
        let target = selected.insert(target);
        let binding = authority.authorize_activity_read(owner, target)?;
        if binding.owner != *owner || binding.target != *target {
            return Err(Failure::Denied);
        }
        check_inspection(&binding.authority, &binding.step, ACTIVITY_READ)?;
        authority
            .disclose(owner, &target.session)
            .map_err(refusal)?;
        let page = binding
            .store
            .retained_activity(
                &target.scope,
                owner,
                &target.session,
                binding.revision,
                seconds,
                allowed,
            )
            .map_err(refusal)?;
        let revision = binding.revision.value().to_string();
        check_revision(&revision, request.expected_revision)?;
        Ok(json!({
            "source": "session_policy_audit",
            "revision": revision,
            "observed_at": page.observed_at,
            "expires_at": page.observed_at + 15,
            "partial": page.partial,
            "events": page.events,
        }))
    })();
    let audited = authority.audit_activity_read(
        principal.as_ref(),
        selected.as_ref(),
        result.as_ref().map(|_| ()).map_err(|e| *e),
    );
    response(audited, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_closed_and_require_one_session() {
        let path = "/operator/v1/scopes/demo/sessions/demo:1/activity/";
        for (window, seconds) in [("1h", 3600), ("24h", 86400), ("7d", 604800)] {
            for (status, allowed) in [
                ("all", None),
                ("denied", Some(false)),
                ("allowed", Some(true)),
            ] {
                let (target, duration, filter) =
                    query(&format!("{path}{window}/{status}")).unwrap();
                assert_eq!(target.session.as_str(), "demo:1");
                assert_eq!((duration, filter), (seconds, allowed));
            }
        }
        for tail in [
            "",
            "8d/all",
            "1h/",
            "1h/other",
            "24h/all?x",
            "7d/all/export",
        ] {
            assert_eq!(query(&format!("{path}{tail}")), Err(Failure::Invalid));
        }
        for session in ["", "..", "%2F", "x/y"] {
            assert!(
                query(&format!(
                    "/operator/v1/scopes/demo/sessions/{session}/activity/1h/all"
                ))
                .is_err()
            );
        }
    }
}
