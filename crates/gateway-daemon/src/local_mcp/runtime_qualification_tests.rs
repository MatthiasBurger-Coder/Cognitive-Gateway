// Deterministic fault cases included only inside runtime's existing test module.
#[test]
fn cancellation_after_worker_result() {
    check_cancelled_observer(true);
}

#[test]
fn cancellation_while_worker_pending() {
    check_cancelled_observer(false);
}

fn check_cancelled_observer(result_ready: bool) {
    let (mut observer, mut wire) = setup(0, false, vec![]);
    let started = Instant::now();
    let correlation = String::from("cancel-order");
    let context = RequestContext::new(correlation.clone(), started + Duration::from_secs(30));
    let (tx, rx) = mpsc::sync_channel(1);
    context.cancel();
    if result_ready {
        let (mut worker, _) = setup(0, false, vec![]);
        worker.seen.insert("worker-only".into());
        tx.send((worker, Some(result(json!(42), json!({})))))
            .unwrap();
    }
    // Keep the sender alive so the pending case polls instead of disconnecting.
    let request = InFlight {
        id: json!(42),
        correlation,
        cancel_on_exit: CancelOnDrop(context.clone()),
        context,
        rx,
        started,
        delivery: observer.method_log.request(1),
        write_timeout: Duration::from_secs(1),
    };
    let sequence = observer.observe_worker(&mut wire, 7, request).unwrap();
    drop(tx);

    assert_eq!(sequence, 7);
    assert_eq!(observer.seen.contains("worker-only"), result_ready);
    assert_eq!(observer.phase, Phase::Closed);
    assert_eq!(observer.metrics.cancelled, 1);
    assert_eq!(observer.metrics.completed, 1);
    assert_eq!(observer.metrics.failed, 1);
    assert_eq!(wire.output.len(), 1);
    assert_eq!(wire.output[0]["id"], 42);
    assert_eq!(wire.output[0]["error"]["data"]["code"], "CG_CANCELLED");
}

#[test]
fn observer_errors_cancel_the_pending_request() {
    for expected in [TransportError::Limit, TransportError::Io] {
        let (mut observer, mut wire) = setup(0, false, vec![]);
        let started = Instant::now();
        let correlation = String::from("observer-error");
        let context = RequestContext::new(correlation.clone(), started + Duration::from_secs(30));
        let (tx, rx) = mpsc::sync_channel(1);
        let request = InFlight {
            id: json!(41),
            correlation,
            cancel_on_exit: CancelOnDrop(context.clone()),
            context: context.clone(),
            rx,
            started,
            delivery: observer.method_log.request(1),
            write_timeout: Duration::from_secs(1),
        };
        // Wire's first request (42) either exceeds the budget or needs a busy reply.
        wire.write_error = true;
        let sequence = if expected == TransportError::Limit {
            observer.limits.requests as u64
        } else {
            1
        };
        assert_eq!(
            observer.observe_worker(&mut wire, sequence, request),
            Err(expected)
        );
        assert_eq!(
            context.check(),
            Err(gateway_application::codex::FacadeError::Cancelled)
        );
        drop(tx);
    }
}

struct PendingHost {
    started: Sender<RequestContext>,
}
impl CodexApplicationPort for PendingHost {
    fn execute(&self, _: &str, _: &Value) -> Value {
        contracts::failure("CG_UNSUPPORTED_CAPABILITY")
    }
    fn execute_with_context(
        &self,
        operation: &str,
        request: &Value,
        context: &RequestContext,
    ) -> Value {
        let _ = self.started.send(context.clone());
        let until = Instant::now() + Duration::from_secs(2);
        while context.check() != Err(gateway_application::codex::FacadeError::Cancelled) {
            assert!(
                Instant::now() < until,
                "pending application must receive cancellation"
            );
            std::thread::yield_now();
        }
        self.execute(operation, request)
    }
}

#[test]
fn malformed_error_payloads_are_discarded_before_bounded_correlated_emission() {
    let (mut server, mut wire) = setup(100, false, vec![]);
    server.limits.output_bytes = 1024;
    let private = "PRIVATE_ERROR_CANARY".repeat(256);
    for (index, data) in [json!(&private), json!([&private])].into_iter().enumerate() {
        let correlation = format!("safe-error-{index}");
        server.emit(
            &mut wire,
            json!({"jsonrpc":"2.0","id":index,"error":{"code":-32602,"message":"Invalid parameters","data":data}}),
            Duration::from_secs(1), &correlation, (Instant::now(),method_log::MethodLog::default().request(1)),
        ).unwrap();
        let response = wire.output.last().unwrap();
        assert_eq!(
            response["error"]["data"],
            json!({"correlation_id":correlation})
        );
        assert!(!response.to_string().contains("PRIVATE_ERROR_CANARY"));
        assert!(response.to_string().len() < server.limits.output_bytes);
    }
    assert_eq!(wire.output.len(), 2);
    assert_eq!(server.metrics.failed, 2);
    assert_eq!(server.metrics.completed, 2);
    assert_eq!(server.metrics.rejected, 0);
}
#[test]
fn lost_completion_cancellation_panic_and_timeout_replies_never_restart_work() {
    for (delay, panic, faults, deadline, expected) in [
        (20, false, vec![], 30_000, None),
        (
            100,
            false,
            vec![Fault::Frame(
                json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":42}}),
            )],
            30_000,
            Some("CG_CANCELLED"),
        ),
        (0, true, vec![], 30_000, Some("CG_INTERNAL_ERROR")),
        (100, false, vec![Fault::Wait], 5, Some("CG_TIMEOUT")),
    ] {
        let (mut server, mut wire) = setup(delay, panic, faults);
        if matches!(expected, Some("CG_CANCELLED" | "CG_TIMEOUT")) {
            let (started, receiver) = mpsc::channel();
            server.application = Box::new(PendingHost { started });
            wire.started = receiver;
        }
        server.limits.request_timeout_ms = deadline;
        wire.write_error = true;
        assert_eq!(serve(&mut server, &mut wire), Err(TransportError::Io));
        assert_eq!(wire.output.len(), 1);
        if let Some(code) = expected {
            assert_eq!(wire.output[0]["error"]["data"]["code"], code);
        } else {
            assert!(wire.output[0]["result"].is_object());
        }
        if let Some(context) = wire.context.take().or_else(|| wire.started.try_recv().ok()) {
            assert_eq!(
                context.check(),
                Err(gateway_application::codex::FacadeError::Cancelled)
            );
        }
        assert!(
            wire.started.try_recv().is_err(),
            "one application dispatch at most"
        );
        assert_eq!(server.metrics.completed, 1);
        assert_eq!(server.metrics.failed, 1);
    }
}

#[test]
fn lost_success_response_counts_as_one_transport_failure() {
    let (mut server, mut wire) = setup(100, false, vec![]);
    wire.write_error = true;
    let response = result(json!(42), json!({}));
    assert_eq!(
        server.emit(
            &mut wire,
            response,
            Duration::from_secs(1),
            "lost-response",
            (Instant::now(), method_log::MethodLog::default().request(1)),
        ),
        Err(TransportError::Io)
    );
    assert_eq!(wire.output.len(), 1);
    assert_eq!(server.metrics.completed, 1);
    assert_eq!(server.metrics.failed, 1);
}
