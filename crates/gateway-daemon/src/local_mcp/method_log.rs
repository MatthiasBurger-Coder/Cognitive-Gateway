//! One bounded diagnostic adapter. Only host-derived typed method events reach the mirror.
use super::runtime::{FailureClass, failure_class};
use super::telemetry::{Diagnostic, DiagnosticFormat};
use super::transport::TransportError;
use gateway_application::observation::{
    Event, ObservabilityPort, ObservationContext, Operation, Outcome,
};
use serde_json::Value;
use std::{
    hash::{BuildHasher, RandomState},
    io::{self, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

// One qualification burst (406 method records, 103 diagnostics and a drain)
// fits even while the private mirror rechecks file identity before each write.
const QUEUE: usize = 512;
const DRAIN: Duration = Duration::from_millis(50);

enum Record {
    Method(Event),
    TransportClosed,
    Diagnostic(Diagnostic, DiagnosticFormat),
    Drain(mpsc::Sender<()>),
}

#[derive(Clone, Default)]
pub(super) struct MethodLog {
    pub(super) format: DiagnosticFormat,
    pub(super) sample_every: Option<std::num::NonZeroU16>,
    tx: Option<mpsc::SyncSender<Record>>,
    dropped: Arc<AtomicU64>,
    context: Option<ObservationContext>,
}

impl MethodLog {
    pub(super) fn enabled(mirror: Option<&Path>, binding: Option<String>, attempt: u32) -> Self {
        let mut log = Self {
            context: Some(ObservationContext {
                binding,
                instance: RandomState::new().hash_one(()).max(1),
                request: 0,
                attempt,
            }),
            ..Self::default()
        };
        log.start(mirror);
        log
    }
    pub(super) fn start(&mut self, mirror: Option<&Path>) {
        if self.tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let path = mirror.map(Path::to_owned);
        let dropped = self.dropped.clone();
        let _ = std::thread::Builder::new()
            .name("cg-observation".into())
            .spawn(move || {
                let mut mirror = path.and_then(|path| {
                    let result = crate::trusted_file::PrivateMirror::new(path);
                    if result.is_err() {
                        dropped.fetch_add(1, Relaxed);
                    }
                    result.ok()
                });
                drain(rx, &mut io::stderr(), &mut mirror, &dropped);
            });
        self.tx = Some(tx);
    }
    fn enqueue(&self, record: Record) {
        if !self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(record).is_ok())
        {
            self.dropped.fetch_add(1, Relaxed);
        }
    }
    pub(super) fn diagnostic(&self, record: Option<Diagnostic>) {
        if let Some(record) = record {
            self.enqueue(Record::Diagnostic(record, self.format));
        } else {
            self.dropped.fetch_add(1, Relaxed);
        }
    }
    pub(super) fn transport_failure(&self, error: TransportError) {
        self.enqueue(Record::Diagnostic(Diagnostic::closed(error), self.format))
    }
    pub(super) fn transport_closed(&self) {
        if self.format == DiagnosticFormat::Legacy {
            self.enqueue(Record::TransportClosed);
        }
    }
    pub(super) fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        self.enqueue(Record::Drain(tx));
        if rx.recv_timeout(DRAIN).is_err() {
            self.dropped.fetch_add(1, Relaxed);
        }
    }
    pub(super) fn dropped(&self) -> u64 {
        self.dropped.load(Relaxed)
    }
    pub(super) fn request(&self, request: u64) -> Span {
        if self
            .sample_every
            .is_some_and(|n| !request.is_multiple_of(u64::from(n.get())))
        {
            return Trace::default().enter(Operation::Delivery);
        }
        let trace = self
            .context
            .clone()
            .map_or_else(Trace::default, |mut context| {
                context.request = request;
                // A worker can outlive delivery. Pin its own request instead
                // of accepting any request from the same host instance.
                let mut sink = self.clone();
                sink.context = Some(context.clone());
                Trace::admitted(context, sink, Instant::now)
            });
        trace.enter(Operation::Delivery)
    }
}
impl ObservabilityPort for MethodLog {
    fn observe(&self, event: Event) {
        let context = &event.context;
        if context.request == 0 || self.context.as_ref() != Some(context) {
            self.dropped.fetch_add(1, Relaxed);
            return;
        }
        self.enqueue(Record::Method(event))
    }
}

fn drain(
    rx: mpsc::Receiver<Record>,
    stderr: &mut impl Write,
    mirror: &mut Option<crate::trusted_file::PrivateMirror>,
    dropped: &AtomicU64,
) {
    for record in rx {
        let (line, method) = match record {
            Record::Drain(tx) => {
                let _ = tx.send(());
                continue;
            }
            Record::TransportClosed => (Ok(b"Local MCP transport terminated.".to_vec()), false),
            Record::Diagnostic(value, format) => (value.stderr(format), false),
            Record::Method(event) => (serde_json::to_vec(&event), true),
        };
        let Ok(mut line) = line else {
            dropped.fetch_add(1, Relaxed);
            continue;
        };
        // Check the final bytes once for both destinations. Never log the rejection.
        if line.len() > 1024
            || !gateway_application::codex::security::credential_free_payload(&line)
        {
            dropped.fetch_add(1, Relaxed);
            continue;
        }
        line.push(b'\n');
        if method
            && mirror
                .as_mut()
                .is_some_and(|file| file.append(&line).is_err())
        {
            *mirror = None;
            dropped.fetch_add(1, Relaxed);
        }
        if stderr.write_all(&line).is_err() {
            dropped.fetch_add(1, Relaxed);
        }
    }
}

pub(super) fn classify(response: &Value, class: FailureClass) -> Outcome {
    match class {
        FailureClass::None => Outcome::Returned,
        FailureClass::Policy => Outcome::Denied,
        FailureClass::Validation => Outcome::Validation,
        FailureClass::Transport => Outcome::Transport,
        FailureClass::Runtime => match response["error"]["data"]["code"].as_str() {
            Some("CG_CANCELLED") => Outcome::Cancelled,
            Some("CG_TIMEOUT") => Outcome::Timeout,
            _ => Outcome::Failed,
        },
        FailureClass::Application => Outcome::Failed,
    }
}

pub(super) type Trace = gateway_application::observation::OperationTrace<MethodLog>;
pub(super) type Span = gateway_application::observation::OperationGuard<MethodLog>;

pub(super) trait ObserveResponse {
    fn observe(&self, operation: Operation, call: impl FnOnce() -> Value) -> Value;
}

impl ObserveResponse for Trace {
    fn observe(&self, operation: Operation, call: impl FnOnce() -> Value) -> Value {
        let span = self.enter(operation);
        let response = call();
        span.response(Some(&response));
        response
    }
}

pub(super) trait FinishResponse {
    fn response(self, response: Option<&Value>);
}

impl FinishResponse for Span {
    fn response(self, response: Option<&Value>) {
        if self.enabled() {
            self.finish(response.map_or(Outcome::Unknown, |v| classify(v, failure_class(v))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    include!("method_log_fault_tests.rs");

    #[test]
    fn sampling_keeps_whole_requests_and_does_not_count_exclusions_as_loss() {
        let (mut log, rx) = fixture();
        log.sample_every = std::num::NonZeroU16::new(3);
        for request in 1..=6 {
            let span = log.request(request);
            assert_eq!(span.enabled(), request % 3 == 0);
            span.finish(Outcome::Returned);
        }
        let ids = rx
            .try_iter()
            .map(|record| match record {
                Record::Method(event) => event.context.request,
                _ => panic!("unexpected diagnostic"),
            })
            .collect::<Vec<_>>();
        assert_eq!(ids, [3, 3, 6, 6]);
        assert_eq!(log.dropped(), 0);
    }

    fn fixture() -> (MethodLog, mpsc::Receiver<Record>) {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        (
            MethodLog {
                tx: Some(tx),
                context: Some(ObservationContext {
                    binding: None,
                    instance: 1,
                    request: 0,
                    attempt: 1,
                }),
                ..MethodLog::default()
            },
            rx,
        )
    }

    #[cfg(unix)]
    fn private_log_directory() -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "cg-log-{}-{}",
            std::process::id(),
            RandomState::new().hash_one(())
        ));
        crate::trusted_file::create_directory(&directory).unwrap();
        directory
    }

    #[cfg(unix)]
    #[test]
    fn foreign_events_and_credential_canaries_never_reach_either_sink() {
        let (mut log, rx) = fixture();
        let mut context = log.context.clone().unwrap();
        context.request = 9;
        log.context = Some(context.clone());
        let event = Event {
            context,
            span: 1,
            parent: None,
            sequence: 1,
            operation: Operation::Delivery,
            elapsed_us: None,
            outcome: None,
        };
        for value in [
            "prompt\nPRIVATE".to_owned(),
            "connector-body-秘密".to_owned(),
            "UFJJVkFURQ==".to_owned(),
            "a".repeat(64),
            "x".repeat(1025),
        ] {
            let mut foreign = event.clone();
            foreign.context.binding = Some(value);
            log.observe(foreign);
        }
        let mut sibling = event.clone();
        sibling.context.request += 1;
        log.observe(sibling);
        assert_eq!(log.dropped(), 6);
        assert!(rx.try_recv().is_err());
        // Inject behind admission to exercise the final byte check independently.
        for value in [
            r#"{"nested":{"api_key":"PRIVATE"}}"#.to_owned(),
            "-----BEGIN PRIVATE KEY-----\nPRIVATE".to_owned(),
            "OPENAI_API_KEY=PRIVATE".to_owned(),
            "Bearer synthetic_token_1234567890".to_owned(),
            "x".repeat(1025),
        ] {
            let mut invalid = event.clone();
            invalid.context.binding = Some(value);
            log.enqueue(Record::Method(invalid));
        }
        log.observe(event.clone());
        let dropped = log.dropped.clone();
        drop(log);
        let mut output = Vec::new();
        let directory = private_log_directory();
        let path = directory.join("mirror");
        let mut mirror = Some(crate::trusted_file::PrivateMirror::new(path.clone()).unwrap());
        drain(rx, &mut output, &mut mirror, &dropped);
        drop(mirror);
        assert_eq!(dropped.load(Relaxed), 11);
        assert_eq!(serde_json::from_slice::<Event>(&output).unwrap(), event);
        assert_eq!(std::fs::read(&path).unwrap(), output);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn disabled_saturated_interrupted_and_disk_full_are_bounded() {
        assert!(!MethodLog::default().request(1).enabled());
        let (log, rx) = fixture();
        let start = Instant::now();
        for n in 1..=QUEUE as u64 {
            log.request(n).finish(Outcome::Returned);
        }
        assert_eq!(log.dropped(), QUEUE as u64);
        log.flush();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(rx.try_iter().count(), QUEUE);
        drop(rx);
        let before = log.dropped();
        log.request(42).finish(Outcome::Unknown);
        assert_eq!(log.dropped(), before + 2);
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (log, rx) = fixture();
        log.request(3).finish(Outcome::Returned);
        let drops = log.dropped.clone();
        drop(log);
        drain(rx, &mut Full, &mut None, &drops);
        assert_eq!(drops.load(Relaxed), 2);
    }

    #[test]
    fn late_result_does_not_override_delivery_or_expose_canaries() {
        let (log, rx) = fixture();
        let delivery = log.request(17);
        let child = delivery.trace().enter(Operation::Worker);
        delivery.finish(Outcome::Timeout);
        child.response(Some(&json!({"result":"MODEL_SECRET"})));
        let failure = log.request(18);
        let panic = std::panic::catch_unwind(|| {
            failure
                .trace()
                .observe(Operation::Tool, || panic!("PANIC_SECRET"))
        });
        assert!(panic.is_err());
        failure.response(Some(
            &json!({"error":{"message":"INPUT_SECRET","data":{"code":"CG_POLICY_DENIED"}}}),
        ));
        let drops = log.dropped.clone();
        drop(log);
        let mut bytes = Vec::new();
        drain(rx, &mut bytes, &mut None, &drops);
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("SECRET"));
        let events: Vec<Event> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 8);
        assert_eq!(events[2].outcome, Some(Outcome::Timeout));
        assert_eq!(events[3].outcome, Some(Outcome::Returned));
        assert_eq!(events[6].outcome, Some(Outcome::Panic));
        assert_eq!(events[7].outcome, Some(Outcome::Denied));
        assert_eq!(drops.load(Relaxed), 0);
    }

    #[cfg(unix)]
    #[test]
    fn mirror_does_not_follow_rotation_reuse_or_permission_changes() {
        use crate::trusted_file::PrivateMirror;
        use std::{fs, os::unix::fs::PermissionsExt};
        let directory = private_log_directory();
        let temp = directory.join("trace");
        let rotated = temp.with_extension("rotated");
        let mut file = PrivateMirror::new(temp.clone()).unwrap();
        file.append(b"safe\n").unwrap();
        assert_eq!(
            fs::metadata(&temp).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(PrivateMirror::new(temp.clone()).is_err());
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(file.append(b"unsafe").is_err());
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&temp, &rotated).unwrap();
        let mut fresh = PrivateMirror::new(temp.clone()).unwrap();
        assert!(file.append(b"unsafe").is_err());
        fresh.append(b"fresh").unwrap();
        assert_eq!(fs::read(&temp).unwrap(), b"fresh");
        assert_eq!(fs::read(&rotated).unwrap(), b"safe\n");
        assert!(fresh.append(&vec![1; 1024 * 1024]).is_err());
        for _ in 1..4096 {
            fresh.append(b"x\n").unwrap();
        }
        assert!(fresh.append(b"excess").is_err());
        assert_eq!(fs::metadata(&temp).unwrap().len(), 5 + 4095 * 2);
        fs::remove_file(temp).unwrap();
        fs::remove_file(rotated).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
