use super::{Event, ObservabilityPort, ObservationContext, Operation, Outcome};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

struct Request<P> {
    context: ObservationContext,
    port: P,
    clock: fn() -> Instant,
    sequence: AtomicU64,
}

/// A disabled trace carries no port. Clones share a request-local sequence.
pub struct OperationTrace<P>(Option<Arc<Request<P>>>, Option<u64>);

impl<P> Default for OperationTrace<P> {
    fn default() -> Self {
        Self(None, None)
    }
}

impl<P> Clone for OperationTrace<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), self.1)
    }
}

impl<P: ObservabilityPort> OperationTrace<P> {
    /// Only call after host admission. Shape validation cannot authenticate a binding.
    pub fn admitted(context: ObservationContext, port: P, clock: fn() -> Instant) -> Self {
        if context.instance == 0
            || context.request == 0
            || context.attempt == 0
            || context.binding.as_ref().is_some_and(|s| {
                s.len() != 64 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
        {
            return Self::default();
        }
        Self(
            Some(Arc::new(Request {
                context,
                port,
                clock,
                sequence: AtomicU64::new(1),
            })),
            None,
        )
    }

    /// For operations with no richer outcome contract. Dropping a pending
    /// future cannot establish whether the underlying effect completed.
    pub async fn observe_result<T, E>(
        &self,
        operation: Operation,
        call: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let guard = self.enter(operation);
        let result = call.await;
        guard.finish(if result.is_ok() {
            Outcome::Returned
        } else {
            Outcome::Failed
        });
        result
    }

    pub fn enter(&self, operation: Operation) -> OperationGuard<P> {
        let mut trace = self.clone();
        let started = self.0.as_ref().map(|request| {
            let sequence = request.sequence.fetch_add(1, Relaxed);
            trace.1 = Some(sequence);
            request.port.observe(Event {
                context: request.context.clone(),
                span: sequence,
                parent: self.1,
                operation,
                sequence,
                elapsed_us: None,
                outcome: None,
            });
            (request.clock)()
        });
        OperationGuard {
            trace,
            parent: self.1,
            operation,
            started,
        }
    }
}

#[must_use]
pub struct OperationGuard<P: ObservabilityPort> {
    trace: OperationTrace<P>,
    operation: Operation,
    parent: Option<u64>,
    started: Option<Instant>,
}

impl<P: ObservabilityPort> OperationGuard<P> {
    pub fn trace(&self) -> &OperationTrace<P> {
        &self.trace
    }

    pub fn enabled(&self) -> bool {
        self.started.is_some()
    }

    fn complete(&mut self, outcome: Outcome) {
        if let (Some(request), Some(span), Some(started)) =
            (&self.trace.0, self.trace.1, self.started.take())
        {
            let elapsed = (request.clock)().saturating_duration_since(started);
            request.port.observe(Event {
                context: request.context.clone(),
                span,
                parent: self.parent,
                operation: self.operation,
                sequence: request.sequence.fetch_add(1, Relaxed),
                elapsed_us: Some(elapsed.as_micros().try_into().unwrap_or(u64::MAX)),
                outcome: Some(outcome),
            });
        }
    }

    pub fn finish(mut self, outcome: Outcome) {
        self.complete(outcome)
    }
}

impl<P: ObservabilityPort> Drop for OperationGuard<P> {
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
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<Event>>>);

    impl ObservabilityPort for Recorder {
        fn observe(&self, event: Event) {
            self.0.lock().unwrap().push(event);
        }
    }

    fn context() -> ObservationContext {
        ObservationContext {
            binding: Some("a".repeat(64)),
            instance: 1,
            request: 2,
            attempt: 3,
        }
    }

    #[test]
    fn invalid_context_never_reaches_a_port() {
        let port = Recorder::default();
        let disabled = OperationTrace::<Recorder>::default().enter(Operation::Tool);
        assert!(!disabled.enabled());
        for value in [
            ObservationContext {
                instance: 0,
                ..context()
            },
            ObservationContext {
                request: 0,
                ..context()
            },
            ObservationContext {
                attempt: 0,
                ..context()
            },
            ObservationContext {
                binding: Some("SYNTHETIC_SECRET".into()),
                ..context()
            },
            ObservationContext {
                binding: Some("G".repeat(64)),
                ..context()
            },
        ] {
            let trace = OperationTrace::admitted(value, port.clone(), Instant::now);
            trace.enter(Operation::Delivery).finish(Outcome::Returned);
        }
        assert!(port.0.lock().unwrap().is_empty());
    }

    #[test]
    fn pending_drop_and_returned_error_do_not_claim_success() {
        use std::future::{pending, ready};
        use std::task::{Context, Poll, Waker};

        let port = Recorder::default();
        let trace = OperationTrace::admitted(context(), port.clone(), Instant::now);
        let mut cx = Context::from_waker(Waker::noop());
        let call = || trace.observe_result(Operation::Worker, pending::<Result<(), ()>>());
        drop(call());
        assert!(port.0.lock().unwrap().is_empty());
        {
            let mut started = std::pin::pin!(call());
            assert!(started.as_mut().poll(&mut cx).is_pending());
        }
        for result in [Err("SECRET"), Ok(12)] {
            let mut work = std::pin::pin!(trace.observe_result(Operation::Tool, ready(result)));
            assert_eq!(work.as_mut().poll(&mut cx), Poll::Ready(result));
        }
        trace.enter(Operation::Dispatch).finish(Outcome::Cancelled);
        let events = port.0.lock().unwrap();
        assert_eq!(events.len(), 8);
        assert_eq!(
            events.iter().filter_map(|e| e.outcome).collect::<Vec<_>>(),
            [
                Outcome::Unknown,
                Outcome::Failed,
                Outcome::Returned,
                Outcome::Cancelled,
            ]
        );
        assert!(!serde_json::to_string(&*events).unwrap().contains("SECRET"));
    }

    #[test]
    fn late_child_cannot_replace_timeout_and_unwind_carries_no_message() {
        let port = Recorder::default();
        let trace = OperationTrace::admitted(context(), port.clone(), Instant::now);
        let root = trace.enter(Operation::Delivery);
        let child = root.trace().enter(Operation::Worker);
        root.finish(Outcome::Timeout);
        drop(child);
        let unwind = std::panic::catch_unwind(|| {
            let _guard = trace.enter(Operation::Tool);
            panic!("SYNTHETIC_SECRET");
        });
        assert!(unwind.is_err());
        let events = port.0.lock().unwrap();
        assert_eq!(events.len(), 6);
        for (index, event) in events.iter().enumerate() {
            assert_eq!(event.context, context());
            assert_eq!(event.sequence, index as u64 + 1);
            assert_eq!(event.elapsed_us.is_some(), event.outcome.is_some());
        }
        assert_eq!(events[1].parent, Some(events[0].span));
        for (start, end, outcome) in [
            (0, 2, Outcome::Timeout),
            (1, 3, Outcome::Unknown),
            (4, 5, Outcome::Panic),
        ] {
            assert_eq!(events[start].outcome, None);
            assert_eq!(events[end].outcome, Some(outcome));
            assert_eq!(events[end].span, events[start].span);
        }
        assert!(!serde_json::to_string(&*events).unwrap().contains("SECRET"));
    }
}
