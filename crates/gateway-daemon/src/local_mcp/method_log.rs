//! Opt-in synchronous MCP spans. Only static targets and classified outcomes
//! reach the sinks. The request owner supplies the same ID across worker hops.
use super::runtime::{FailureClass, failure_class};
use serde_json::{Value, json};
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub(super) struct MethodLog(Option<Arc<Sinks>>);

struct Sinks {
    mirror: Option<std::fs::File>,
}

impl MethodLog {
    pub(super) fn enabled(path: Option<&Path>) -> Self {
        let mirror = path.and_then(|path| {
            #[cfg(unix)]
            if let Ok(file) = crate::trusted_file::new_private_file(path) {
                return Some(file);
            }
            #[cfg(not(unix))]
            let _ = path;
            let _ = writeln!(io::stderr(), "CG_METHOD_LOG_MIRROR_UNAVAILABLE");
            None
        });
        Self(Some(Arc::new(Sinks { mirror })))
    }

    pub(super) fn trace<'a>(&'a self, correlation: &'a str) -> Trace<'a> {
        Trace {
            sinks: self.0.as_deref(),
            correlation,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Trace<'a> {
    sinks: Option<&'a Sinks>,
    correlation: &'a str,
}

impl<'a> Trace<'a> {
    pub(super) fn enter(self, target: &'static str) -> Span<'a> {
        let span = Span {
            trace: self,
            target,
            started: self.sinks.map(|_| Instant::now()),
        };
        span.emit("method_enter", FailureClass::None, None);
        span
    }

    pub(super) fn observe(self, target: &'static str, call: impl FnOnce() -> Value) -> Value {
        let span = self.enter(target);
        let response = call();
        span.finish(Some(&response));
        response
    }
}

#[must_use]
pub(super) struct Span<'a> {
    trace: Trace<'a>,
    target: &'static str,
    started: Option<Instant>,
}

impl Span<'_> {
    fn emit(&self, event: &str, class: FailureClass, elapsed: Option<u64>) {
        let Some(sinks) = self.trace.sinks else {
            return;
        };
        let record = json!({
            "event": event, "target": self.target,
            "level": if class == FailureClass::None { "INFO" } else { "ERROR" },
            "correlation_id": self.trace.correlation,
            "timestamp_ms": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
            "elapsed_us": elapsed, "failure_class": class
        });
        let mut line = record.to_string();
        line.push('\n');
        let _ = io::stderr().write_all(line.as_bytes());
        if let Some(mut file) = sinks.mirror.as_ref() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    pub(super) fn finish(mut self, response: Option<&Value>) {
        if let Some(started) = self.started.take() {
            let class = response.map_or(FailureClass::None, failure_class);
            let event = match class {
                FailureClass::None => "method_return",
                _ => "method_error",
            };
            self.emit(event, class, Some(micros(started)));
        }
    }
}

fn micros(started: Instant) -> u64 {
    started.elapsed().as_micros().try_into().unwrap_or(u64::MAX)
}

impl Drop for Span<'_> {
    fn drop(&mut self) {
        if let Some(started) = self.started.take() {
            self.emit(
                "method_unwind",
                FailureClass::Runtime,
                Some(micros(started)),
            );
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn nested_and_panicking_calls_are_balanced_and_payload_free() {
        let path = std::env::temp_dir().join(format!(
            "cg-log-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let log = MethodLog::enabled(Some(&path));
        let trace = log.trace("cg-test");
        let value = trace.observe("outer", || {
            let error = trace.observe("inner", || json!({"error":{"message":"private input"}}));
            assert_eq!(error["error"]["message"], "private input");
            json!({"result":"private output"})
        });
        assert_eq!(value["result"], "private output");
        let unwind = std::panic::catch_unwind(|| {
            log.trace("cg-next")
                .observe("worker", || panic!("private panic"))
        });
        assert!(unwind.is_err());
        let content = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(!content.contains("private"));
        let events: Vec<Value> = content
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 6);
        for (row, (target, event)) in events.iter().zip([
            ("outer", "method_enter"),
            ("inner", "method_enter"),
            ("inner", "method_error"),
            ("outer", "method_return"),
            ("worker", "method_enter"),
            ("worker", "method_unwind"),
        ]) {
            assert_eq!(row["target"], target);
            assert_eq!(row["event"], event);
            assert_eq!(
                row["correlation_id"],
                if target == "worker" {
                    "cg-next"
                } else {
                    "cg-test"
                }
            );
            assert_eq!(row["elapsed_us"].is_u64(), event != "method_enter");
        }
        assert_eq!(events[2]["failure_class"], "validation");
    }

    #[test]
    fn existing_mirror_is_preserved_and_dispatch_continues() {
        let path = std::env::current_exe().unwrap();
        let log = MethodLog::enabled(Some(&path));
        assert!(log.0.as_ref().unwrap().mirror.is_none());
        assert_eq!(log.trace("cg-test").observe("dispatch", || json!(42)), 42);
        assert!(
            MethodLog::default()
                .trace("off")
                .enter("hidden")
                .started
                .is_none()
        );
    }
}
