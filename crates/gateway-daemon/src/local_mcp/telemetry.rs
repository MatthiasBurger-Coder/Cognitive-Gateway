//! Private, output-only diagnostics. Always serialize the legacy projection on stderr.
use super::{runtime::FailureClass, transport::TransportError};
use gateway_application::codex::FacadeError;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DiagnosticFormat {
    #[default]
    Legacy,
    JsonV1,
    ConsoleV1,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Delivery {
    Accepted,
    Unknown,
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Legacy {
    LocalCallFinished {
        correlation_id: String,
        delivery: Delivery,
        failure_class: FailureClass,
        elapsed_ms: u64,
    },
    LocalTransportClosed {
        code: &'static str,
        failure_class: FailureClass,
    },
}

#[derive(Serialize)]
pub(super) struct Diagnostic {
    schema_version: u8,
    severity: Severity,
    diagnostic_code: Option<&'static str>,
    #[serde(flatten)]
    legacy: Legacy,
}

// Only the adapter's own pid, clock, request counter and optional busy counter.
fn host_id(value: &str) -> bool {
    if value.len() > 104 {
        return false;
    }
    let mut parts = value.split('-');
    let numeric = |part: Option<&str>| {
        part.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    };
    parts.next() == Some("cg")
        && (0..3).all(|_| numeric(parts.next()))
        && match parts.next() {
            None => true,
            Some("busy") => numeric(parts.next()) && parts.next().is_none(),
            _ => false,
        }
}

fn approved_code(response: &Value) -> Option<&'static str> {
    let raw = if response.get("error").is_some() {
        response["error"]["data"]["code"].as_str()?
    } else {
        response["result"]["structuredContent"]["diagnostics"][0]["code"].as_str()?
    };
    use FacadeError::*;
    [
        PolicyDenied,
        ConsentRequired,
        EvidenceRequired,
        ScopeDenied,
        SensitivityDenied,
        Cancelled,
        Timeout,
        LimitExceeded,
        Internal,
        InvalidInput,
        UnsupportedVersion,
        UnsupportedCapability,
        ReferenceUnavailable,
        StaleRevision,
        ProcessBlocked,
        DuplicateCommand,
        InvalidSessionState,
        OutcomeUnknown,
    ]
    .into_iter()
    .map(FacadeError::code)
    .chain([
        "CONNECTOR_RATE_LIMITED",
        "CG_OVERLOADED",
        "CG_PARSE_ERROR",
        "CG_INVALID_REQUEST",
        "CG_UNKNOWN_METHOD",
        "CG_INVALID_PARAMS",
        "CG_SESSION_UNAVAILABLE",
        "CG_UNKNOWN_OPERATION",
    ])
    .find(|&code| code == raw)
}

impl Diagnostic {
    pub(super) fn finished(
        correlation: &str,
        class: FailureClass,
        failure: Option<TransportError>,
        elapsed: Duration,
        response: &Value,
    ) -> Option<Self> {
        if !host_id(correlation) {
            return None;
        }
        let code = failure
            .map(TransportError::code)
            .or_else(|| approved_code(response));
        let severity = match class {
            FailureClass::None => Severity::Info,
            FailureClass::Validation | FailureClass::Policy | FailureClass::Runtime => {
                Severity::Warning
            }
            _ if failure.is_none()
                && matches!(code, Some("CG_TIMEOUT" | "CONNECTOR_RATE_LIMITED")) =>
            {
                Severity::Warning
            }
            FailureClass::Application | FailureClass::Transport => Severity::Error,
        };
        Some(Self {
            schema_version: 1,
            severity,
            diagnostic_code: code,
            legacy: Legacy::LocalCallFinished {
                correlation_id: correlation.to_owned(),
                delivery: if failure.is_none() {
                    Delivery::Accepted
                } else {
                    Delivery::Unknown
                },
                failure_class: class,
                elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
            },
        })
    }

    pub(super) fn closed(error: TransportError) -> Self {
        Self {
            schema_version: 1,
            severity: Severity::Error,
            diagnostic_code: Some(error.code()),
            legacy: Legacy::LocalTransportClosed {
                code: error.code(),
                failure_class: FailureClass::Transport,
            },
        }
    }

    pub(super) fn stderr(&self, format: DiagnosticFormat) -> serde_json::Result<Vec<u8>> {
        match format {
            DiagnosticFormat::Legacy => serde_json::to_vec(&self.legacy),
            DiagnosticFormat::JsonV1 => serde_json::to_vec(self),
            DiagnosticFormat::ConsoleV1 => {
                let fields = serde_json::to_value(self)?;
                let fields = fields.as_object().ok_or_else(|| {
                    <serde_json::Error as serde::ser::Error>::custom("invalid diagnostic shape")
                })?;
                let mut line = Vec::new();
                for (key, value) in fields {
                    if !line.is_empty() {
                        line.push(b' ');
                    }
                    line.extend_from_slice(key.as_bytes());
                    line.push(b'=');
                    serde_json::to_writer(&mut line, value)?;
                }
                Ok(line)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_mcp::runtime::failure_class;
    use serde_json::json;

    fn project(response: Value) -> Value {
        let diagnostic = Diagnostic::finished(
            "cg-10-20-30",
            failure_class(&response),
            None,
            Duration::from_millis(5),
            &response,
        )
        .unwrap();
        serde_json::to_value(diagnostic).unwrap()
    }

    #[test]
    fn only_known_codes_reach_the_versioned_event() {
        for (code, class, severity) in [
            ("CG_POLICY_DENIED", "policy", "warning"),
            ("CG_CONSENT_REQUIRED", "policy", "warning"),
            ("CG_TIMEOUT", "runtime", "warning"),
            ("CG_INTERNAL_ERROR", "application", "error"),
            ("CG_INVALID_PARAMS", "validation", "warning"),
        ] {
            let event = project(json!({"error":{"data":{"code":code},"message":"PRIVATE"}}));
            assert_eq!(
                event,
                json!({"schema_version":1,"severity":severity,"diagnostic_code":code,
                "event":"local_call_finished","correlation_id":"cg-10-20-30",
                "failure_class":class,"elapsed_ms":5,"delivery":"accepted"})
            );
        }
        let limited = project(json!({"result":{"structuredContent":{"diagnostics":[
            {"code":"CONNECTOR_RATE_LIMITED","reason":"PRIVATE"}]}}}));
        assert_eq!(limited["diagnostic_code"], "CONNECTOR_RATE_LIMITED");
        assert_eq!(limited["severity"], "warning");
        assert_eq!(limited["failure_class"], "application");
        let timeout = project(
            json!({"result":{"structuredContent":{"diagnostics":[{"code":"CG_TIMEOUT"}]}}}),
        );
        assert_eq!(timeout["diagnostic_code"], "CG_TIMEOUT");
        assert_eq!(timeout["severity"], "warning");
        assert_eq!(timeout["failure_class"], "application");
        assert!(!limited.to_string().contains("PRIVATE"));
        let unknown = project(json!({"error":{"data":{"code":"PRIVATE"}}}));
        assert!(unknown["diagnostic_code"].is_null());
        assert!(!unknown.to_string().contains("PRIVATE"));
        assert_eq!(project(json!({"result":{}}))["severity"], "info");
    }

    #[test]
    fn stderr_preserves_exact_fields_and_delivery_uncertainty() {
        let response = json!({"error":{"data":{"code":"CG_TIMEOUT"}}});
        let diagnostic = Diagnostic::finished(
            "cg-1-2-3-busy-4",
            FailureClass::Transport,
            Some(TransportError::Io),
            Duration::ZERO,
            &response,
        )
        .unwrap();
        let stderr: Value =
            serde_json::from_slice(&diagnostic.stderr(DiagnosticFormat::Legacy).unwrap()).unwrap();
        assert_eq!(
            stderr,
            json!({"event":"local_call_finished","correlation_id":"cg-1-2-3-busy-4",
            "failure_class":"transport","elapsed_ms":0,"delivery":"unknown"})
        );
        assert_eq!(
            serde_json::to_value(diagnostic).unwrap()["diagnostic_code"],
            "CG_TRANSPORT_IO"
        );
        let closed = Diagnostic::closed(TransportError::Timeout);
        assert_eq!(
            serde_json::from_slice::<Value>(&closed.stderr(DiagnosticFormat::Legacy).unwrap())
                .unwrap(),
            json!({"event":"local_transport_closed","code":"CG_TRANSPORT_TIMEOUT","failure_class":"transport"})
        );
        for raw in [
            "PRIVATE",
            "cg-1-2-3-extra",
            "cg--2-3",
            "cg-1-2-3-busy-4-5",
            "cg-1-2-3\n",
            &"1".repeat(105),
        ] {
            assert!(
                Diagnostic::finished(raw, FailureClass::None, None, Duration::ZERO, &response)
                    .is_none()
            );
        }
    }
}
