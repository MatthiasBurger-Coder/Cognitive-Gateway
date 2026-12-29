//! One bounded diagnostic adapter. Only host-derived typed method events reach the mirror.
use super::runtime::{FailureClass, failure_class};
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

const QUEUE: usize = 256;
const DRAIN: Duration = Duration::from_millis(50);

enum Record {
    Method(Event),
    TransportClosed,
    Diagnostic(Value),
    Drain(mpsc::Sender<()>),
}

#[derive(Clone, Default)]
pub(super) struct MethodLog {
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
    pub(super) fn diagnostic(&self, record: Value) {
        self.enqueue(Record::Diagnostic(record))
    }
    pub(super) fn transport_closed(&self) {
        self.enqueue(Record::TransportClosed);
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
        let trace = Trace(
            self.context.clone().map(|mut context| {
                context.request = request;
                Arc::new(Request {
                    context,
                    log: self.clone(),
                    sequence: AtomicU64::new(1),
                })
            }),
            None,
        );
        trace.enter(Operation::Delivery)
    }
}
impl ObservabilityPort for MethodLog {
    fn observe(&self, event: Event) {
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
            Record::Diagnostic(value) => (serde_json::to_vec(&value), false),
            Record::Method(event) => (serde_json::to_vec(&event), true),
        };
        let Ok(mut line) = line else {
            dropped.fetch_add(1, Relaxed);
            continue;
        };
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

struct Request {
    context: ObservationContext,
    log: MethodLog,
    sequence: AtomicU64,
}

#[derive(Clone, Default)]
pub(super) struct Trace(Option<Arc<Request>>, Option<u64>);
impl Trace {
    pub(super) fn enter(&self, operation: Operation) -> Span {
        let mut trace = self.clone();
        let started = self.0.as_ref().map(|request| {
            let sequence = request.sequence.fetch_add(1, Relaxed);
            trace.1 = Some(sequence);
            request.log.observe(Event {
                context: request.context.clone(),
                span: sequence,
                parent: self.1,
                operation,
                sequence,
                elapsed_us: None,
                outcome: None,
            });
            Instant::now()
        });
        Span {
            trace,
            parent: self.1,
            operation,
            started,
        }
    }
    pub(super) fn observe(&self, operation: Operation, call: impl FnOnce() -> Value) -> Value {
        let span = self.enter(operation);
        let response = call();
        span.response(Some(&response));
        response
    }
}

pub(super) struct Span {
    pub(super) trace: Trace,
    operation: Operation,
    parent: Option<u64>,
    started: Option<Instant>,
}
impl Span {
    fn complete(&mut self, outcome: Outcome) {
        if let (Some(request), Some(span), Some(started)) =
            (&self.trace.0, self.trace.1, self.started.take())
        {
            request.log.observe(Event {
                context: request.context.clone(),
                span,
                parent: self.parent,
                operation: self.operation,
                sequence: request.sequence.fetch_add(1, Relaxed),
                elapsed_us: Some(started.elapsed().as_micros().try_into().unwrap_or(u64::MAX)),
                outcome: Some(outcome),
            });
        }
    }
    pub(super) fn finish(mut self, outcome: Outcome) {
        self.complete(outcome)
    }
    pub(super) fn response(self, response: Option<&Value>) {
        if self.started.is_some() {
            self.finish(response.map_or(Outcome::Unknown, |v| classify(v, failure_class(v))));
        }
    }
}
impl Drop for Span {
    fn drop(&mut self) {
        self.complete(if std::thread::panicking() {
            Outcome::Panic
        } else {
            Outcome::Unknown
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn disabled_saturated_interrupted_and_disk_full_are_bounded() {
        assert!(MethodLog::default().request(1).started.is_none());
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
        let child = delivery.trace.enter(Operation::Worker);
        delivery.finish(Outcome::Timeout);
        child.response(Some(&json!({"result":"MODEL_SECRET"})));
        let failure = log.request(18);
        let panic = std::panic::catch_unwind(|| {
            failure
                .trace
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
        let directory = std::env::temp_dir().join(format!(
            "cg-log-{}-{}",
            std::process::id(),
            RandomState::new().hash_one(())
        ));
        crate::trusted_file::create_directory(&directory).unwrap();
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
