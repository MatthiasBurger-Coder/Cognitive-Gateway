#[cfg(unix)]
#[test]
fn same_wire_ids_do_not_join_projects_or_overwrite_cancelled_delivery() {
    use gateway_application::{
        forensics::{self, Gap},
        observation::Event,
        sessions::ProjectId,
    };
    use gateway_domain::ContextScopeId;
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("cg386-{}", std::process::id()));
    crate::trusted_file::create_directory(&root).unwrap();
    let run = |project: &str, name: &str, cancel: bool| {
        let path = root.join(name);
        let mut task = crate::development::tests::assignment();
        task.scope = ContextScopeId::new(format!("scope-{project}")).unwrap();
        task.owner.project = ProjectId::new(project).unwrap();
        let (mut server, mut wire) = setup(if cancel { 0 } else { 5 }, false, vec![]);
        server.binding = LaunchBinding::new("codex", "1.0", "operator", "w", project, "b").unwrap();
        let scope = ScopeBinding {
            scope: server.binding.scope.clone(),
            canonical_scope: task.scope.clone(),
            mapping_revision: "1".into(),
            session: gateway_application::codex::SessionContext {
                principal: "operator".into(),
                session_id: "owner".into(),
                connection_id: "b".into(),
            },
        };
        let mut frame: Value = serde_json::from_slice(wire.first.as_ref().unwrap()).unwrap();
        frame["params"]["arguments"]["scope"] = scope.scope.clone();
        frame["params"]["arguments"]["correlation"]["request_id"] = json!("caller-marker");
        frame["params"]["_meta"] = json!({"cg/correlation_id":"cg-555-555-555"});
        wire.first = Some(serde_json::to_vec(&frame).unwrap());
        let mut server = server.with_development_logging(Some(&path), &scope, &task);
        serve(&mut server, &mut wire).unwrap();
        let context = wire
            .context
            .unwrap_or_else(|| wire.started.try_recv().unwrap());
        let response = &wire.output[0];
        assert_eq!(response["id"], 42);
        let id = if cancel {
            assert_eq!(response["error"]["data"]["code"], "CG_CANCELLED");
            &response["error"]["data"]["correlation_id"]
        } else {
            &response["result"]["_meta"]["cg/correlation_id"]
        };
        assert_eq!(id, &context.correlation_id);
        assert_ne!(id, "cg-555-555-555");
        let request = context
            .correlation_id
            .rsplit('-')
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(!text.contains("caller-marker") && !text.contains("cg-555-555-555"));
        let events: Vec<Event> = text
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let host = &events[0].context;
        assert_eq!(
            host.binding,
            ObservationContext::binding(&task, Client::Codex)
        );
        assert_eq!(u64::from(host.attempt), task.attempt);
        assert_eq!(host.request, request);
        assert!(events.iter().all(|e| &e.context == host));
        assert_eq!(events[1].operation, Operation::Worker);
        assert_eq!(events[1].parent, Some(events[0].span));
        if cancel {
            let terminal = events
                .iter()
                .find(|e| e.operation == Operation::Delivery && e.outcome.is_some());
            assert_eq!(terminal.unwrap().outcome, Some(Outcome::Cancelled));
        } else {
            assert_eq!(events.len(), 12);
        }
        (task, host.clone(), text)
    };
    let ((task, first, log), (_, foreign, other)) = std::thread::scope(|s| {
        let left = s.spawn(|| run("one", "first", true));
        let right = s.spawn(|| run("two", "second", false));
        (left.join().unwrap(), right.join().unwrap())
    });
    let (_, retry, again) = run("one", "retry", false);
    std::fs::remove_dir(root).unwrap();
    assert_ne!(first.binding, foreign.binding);
    assert_eq!(first.binding, retry.binding);
    assert_ne!(first.request, retry.request);
    let read = |s: &str| {
        forensics::project(
            &task,
            Client::Codex,
            &format!("{:x}", Sha256::digest(s.as_bytes())),
            s.as_bytes(),
        )
    };
    assert!(matches!(read(&other), Err(Gap::Denied)));
    // A truncated synthetic snapshot remains incomplete even with a complete retry.
    let truncated = format!("{}\n{}", log.lines().next().unwrap(), again);
    let recovered = read(&truncated).unwrap();
    assert_eq!(recovered.requests.len(), 2);
    assert!(
        recovered
            .requests
            .iter()
            .any(|r| r.context == first && r.incomplete)
    );
    assert!(
        recovered
            .requests
            .iter()
            .any(|r| r.context == retry && !r.incomplete)
    );
}

#[test]
fn foreign_tool_scope_never_opens_a_method_span_even_when_busy() {
    let (server, wire) = setup(5, false, vec![]);
    let server = server.with_method_logging(None);
    let mut frame: Value = serde_json::from_slice(wire.first.as_ref().unwrap()).unwrap();
    frame["params"]["arguments"]["scope"]["project_id"] = json!("foreign");
    let (id, first) = server.begin_delivery(Some(&frame), None);
    let (busy, second) = server.begin_delivery(Some(&frame), Some(&id));
    assert!(busy.starts_with(&format!("{id}-busy-")));
    assert!(!first.enabled() && !second.enabled());
}
