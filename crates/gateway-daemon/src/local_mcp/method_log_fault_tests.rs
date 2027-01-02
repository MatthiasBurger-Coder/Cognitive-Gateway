// Exercise the real bounded queue and serializer without changing process stderr.
#[test]
fn stalled_drain_times_out_and_late_ack_cannot_complete_another_flush() {
    let (log, rx) = fixture();
    let flush = |sink: MethodLog| {
        let (done, completion) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            sink.flush();
            done.send(()).unwrap();
        });
        (worker, completion)
    };
    let limit = Duration::from_secs(2);
    let (worker, completion) = flush(log.clone());
    let Record::Drain(late) = rx.recv_timeout(limit).unwrap() else {
        panic!("missing drain request");
    };
    // Hold the acknowledgement open. Neither a full queue nor disconnect
    // should be able to account for the timeout here.
    completion.recv_timeout(limit).unwrap();
    worker.join().unwrap();
    assert_eq!(log.dropped(), 1);
    let (worker, completion) = flush(log.clone());
    let Record::Drain(current) = rx.recv_timeout(limit).unwrap() else {
        panic!("missing second drain request");
    };
    assert!(late.send(()).is_err());
    completion.recv_timeout(limit).unwrap();
    worker.join().unwrap();
    assert!(current.send(()).is_err());
    assert_eq!(log.dropped(), 2);
}

#[test]
fn backend_outage_loses_only_failed_records_and_never_replays_the_call() {
    struct Recovering {
        failure: io::ErrorKind,
        attempts: usize,
        output: Vec<u8>,
    }
    impl Write for Recovering {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.attempts += 1;
            if self.attempts <= 2 {
                return Err(io::Error::new(self.failure, "PRIVATE_BACKEND_CANARY"));
            }
            self.output.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    for failure in [
        io::ErrorKind::BrokenPipe,
        io::ErrorKind::StorageFull,
        io::ErrorKind::TimedOut,
    ] {
        let (log, rx) = fixture();
        let mut calls = 0;
        for (request, code) in [(1, "CG_POLICY_DENIED"), (2, "CG_CONSENT_REQUIRED")] {
            let delivery = log.request(request);
            let denial = json!({"error":{"message":"PRIVATE_INPUT_CANARY","data":{"code":code}}});
            let actual = delivery.trace().observe(Operation::Tool, || {
                calls += 1;
                denial.clone()
            });
            assert_eq!(actual, denial);
            delivery.response(Some(&actual));
        }
        let drops = log.dropped.clone();
        drop(log);
        let mut sink = Recovering {
            failure,
            attempts: 0,
            output: Vec::new(),
        };
        drain(rx, &mut sink, &mut None, &drops);
        assert_eq!(calls, 2);
        assert_eq!(sink.attempts, 8);
        assert_eq!(drops.load(Relaxed), 2);
        let text = String::from_utf8(sink.output).unwrap();
        assert!(!text.contains("CANARY"));
        let events: Vec<Event> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 6);
        for request in [1, 2] {
            let outcomes: Vec<_> = events
                .iter()
                .filter(|e| e.context.request == request)
                .filter_map(|e| e.outcome)
                .collect();
            assert_eq!(outcomes, [Outcome::Denied, Outcome::Denied]);
        }
    }
}

#[test]
fn restart_rejects_late_completion_and_keeps_cancellation_and_uncertainty_distinct() {
    let (old, prior) = fixture();
    let delivery = old.request(7);
    let worker = delivery.trace().enter(Operation::Worker);
    delivery.response(Some(&json!({"error":{"data":{"code":"CG_CANCELLED"}}})));
    let (mut current, rx) = fixture();
    let context = current.context.as_mut().unwrap();
    context.instance += 1;
    context.request = 7;
    // The restarted host may reuse a request counter. Its sink must reject
    // an old worker even when every other correlation field matches.
    worker.response(Some(&json!({"result":"PRIVATE_LATE_CANARY"})));
    let previous: Vec<Event> = prior
        .try_iter()
        .map(|record| {
            let Record::Method(event) = record else {
                panic!("unexpected diagnostic")
            };
            event
        })
        .collect();
    assert_eq!(previous.len(), 4);
    assert_eq!(previous[2].outcome, Some(Outcome::Cancelled));
    assert_eq!(previous[3].outcome, Some(Outcome::Returned));
    current.observe(previous[3].clone());
    assert_eq!(current.dropped(), 1);
    current.request(7).response(None);
    let drops = current.dropped.clone();
    drop(current);
    let mut output = Vec::new();
    drain(rx, &mut output, &mut None, &drops);
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("CANARY"));
    let events: Vec<Event> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 2);
    assert!(
        events
            .iter()
            .all(|e| e.context.instance == 2 && e.context.request == 7)
    );
    assert_eq!(events[0].outcome, None);
    assert_eq!(events[1].outcome, Some(Outcome::Unknown));
}

#[test]
fn malformed_diagnostic_is_dropped_before_an_uncertain_effect_is_reported() {
    for format in [DiagnosticFormat::JsonV1, DiagnosticFormat::ConsoleV1] {
        let (mut log, rx) = fixture();
        log.format = format;
        let response = json!({"result":{"structuredContent":{"diagnostics":[{
            "code":"CG_OUTCOME_UNKNOWN","reason":"PRIVATE_EFFECT_CANARY"
        }]}}});
        for correlation in ["PRIVATE_CORRELATION_CANARY", "cg-1-2-3"] {
            log.diagnostic(Diagnostic::finished(
                correlation,
                failure_class(&response),
                None,
                Duration::ZERO,
                &response,
            ));
        }
        let drops = log.dropped.clone();
        drop(log);
        let mut output = Vec::new();
        drain(rx, &mut output, &mut None, &drops);
        assert_eq!(drops.load(Relaxed), 1);
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(!text.contains("CANARY"));
        assert!(text.contains("CG_OUTCOME_UNKNOWN"));
        assert!(text.contains("\"application\""));
        assert!(text.contains("\"error\""));
        assert!(!text.contains("\"returned\""));
    }
}
