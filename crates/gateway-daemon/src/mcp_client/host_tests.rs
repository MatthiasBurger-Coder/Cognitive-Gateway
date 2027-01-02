use super::*;
use gateway_application::connector_manifest::*;
use gateway_domain::*;
use std::collections::BTreeSet;

#[test]
fn tool_schema_lock_failures_have_stable_content_free_projections() {
    assert_eq!(
        super::tool_schema_lock_error(ConnectorFailureCode::Backpressure),
        Error::InvalidState
    );
    assert_eq!(
        super::tool_schema_lock_error(ConnectorFailureCode::Timeout),
        Error::Timeout
    );
    assert_eq!(
        super::tool_schema_lock_error(ConnectorFailureCode::PermissionDenied),
        Error::Unavailable
    );
}

struct Deny;
fn denied() -> ConnectorFailure {
    Error::Unsupported.failure(
        &NonEmptyText::new("deny").unwrap(),
        ConnectorEffect::NotDispatched,
    )
}
impl ConnectorAdmission for Deny {
    fn admit_target(&self, _: &ConnectorTarget) -> Result<(), ConnectorFailure> {
        Err(denied())
    }
    fn authorize(
        &self,
        _: &ConnectorRequest,
        _: Option<&SourceId>,
    ) -> Result<ConnectorDispatch, ConnectorFailure> {
        Err(denied())
    }
    fn revalidate(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
    ) -> Result<(), ConnectorFailure> {
        Err(denied())
    }
}
impl ConnectorMapping for Deny {
    fn inventory(
        &self,
        _: &ConnectorTarget,
        _: &ConnectorManifest,
        _: &ProtocolInventory,
    ) -> Result<ConnectorInventory, Error> {
        Err(Error::Unsupported)
    }
    fn operation(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
        _: &ProtocolInventory,
    ) -> Result<WireOperation, Error> {
        Err(Error::Unsupported)
    }
    fn normalize(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
        _: ProtocolResult,
    ) -> Result<ConnectorObservation, Error> {
        Err(Error::Unsupported)
    }
}
impl TransportFactory for Deny {
    fn open(
        &self,
        _: &CallContext,
        _: &Limits,
    ) -> Result<Box<dyn super::super::transport::Transport>, Error> {
        Err(Error::Unavailable)
    }
}
fn configuration() -> HostConfig {
    HostConfig {
        target: ConnectorTarget {
            connector: NonEmptyText::new("example.records").unwrap(),
            scope: ContextScopeId::new("scope").unwrap(),
        },
        manifest: ConnectorManifest::from_json(include_bytes!(
            "../../../../tests/fixtures/connector-manifest-v1/valid-stdio.json"
        ))
        .unwrap(),
        profile: ConnectorCompatibilityProfile {
            gateway: ConnectorVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
            transports: BTreeSet::from([ConnectorTransport::Stdio]),
        },
        limits: Limits::default(),
    }
}

#[test]
fn protocol_result_secret_scan_covers_nested_tool_and_resource_values() {
    let tool = |structured| ProtocolResult::Tool {
        content: vec![serde_json::json!({"type":"text","text":"ordinary result"})],
        structured: Some(structured),
        is_error: false,
    };
    assert!(super::protocol_result_safe(
        &tool(serde_json::json!({"nested":["safe"]})),
        &Deny
    ));
    assert!(!super::protocol_result_safe(
        &tool(serde_json::json!({"nested":[{"NPM_TOKEN":"unformatted synthetic value"}]})),
        &Deny
    ));
    let split = ProtocolResult::Tool {
        content: vec![
            serde_json::json!({"type":"text","text":"gh"}),
            serde_json::json!({"type":"text","text":"p_ThisIsOnlyASyntheticFixture123456"}),
        ],
        structured: None,
        is_error: false,
    };
    assert!(!super::protocol_result_safe(&split, &Deny));
    let resource = ProtocolResult::Resource {
        contents: vec![serde_json::json!({"text":"-----BEGIN OPENSSH PRIVATE KEY-----\nfixture"})],
    };
    assert!(!super::protocol_result_safe(&resource, &Deny));
}
fn build(config: HostConfig) -> Result<McpConnectorHost, Error> {
    McpConnectorHost::new(
        config,
        Box::new(Deny),
        Arc::new(Deny),
        Box::new(Deny),
        Arc::new(()),
    )
}
#[test]
fn configuration_and_driven_port_are_fail_closed() {
    let mut c = configuration();
    c.target.connector = NonEmptyText::new("wrong").unwrap();
    assert!(matches!(build(c), Err(Error::Configuration)));
    let mut c = configuration();
    c.profile.transports.clear();
    assert!(matches!(build(c), Err(Error::Configuration)));
    let mut c = configuration();
    c.limits.pages = 0;
    assert!(matches!(build(c), Err(Error::Configuration)));
    let host = build(configuration()).unwrap();
    let request = ConnectorRequest {
        target: configuration().target,
        capability: CapabilityId::new("read").unwrap(),
        class: ConnectorOperationClass::Read,
        inventory_revision: ContentDigest::new("a".repeat(64)).unwrap(),
        arguments: BTreeMap::new(),
        task: TaskId::new("task").unwrap(),
        step: PlanStepId::new("step").unwrap(),
        execution: NonEmptyText::new("execution").unwrap(),
        correlation: NonEmptyText::new("correlation").unwrap(),
    };
    let dispatch = ConnectorDispatch {
        request,
        policy: PolicyId::new("policy").unwrap(),
        policy_revision: ContentDigest::new("b".repeat(64)).unwrap(),
        consent_receipt: None,
        budget_reservation: NonEmptyText::new("reservation").unwrap(),
        deadline: UnixTimestamp::new(i64::MAX),
    };
    let runtime: &dyn ConnectorRuntimePort = &host.runtime;
    assert!(runtime.invoke(&dispatch).is_err());
    assert!(
        runtime
            .read_resource(&dispatch, &SourceId::new("source").unwrap())
            .is_err()
    );
    assert!(
        runtime
            .lifecycle(&configuration().target, ConnectorLifecycleCommand::Connect)
            .is_err()
    );
}

#[test]
fn connector_mappings_without_a_tool_schema_are_unavailable_by_default() {
    let config = configuration();
    let capability = CapabilityId::new("records.read").unwrap();
    let revision = ContentDigest::new("a".repeat(64)).unwrap();
    assert_eq!(
        Deny.tool_schema(
            &config.target,
            &config.manifest,
            &ProtocolInventory::default(),
            &capability,
            &revision,
        ),
        Err(Error::Unsupported)
    );
}

#[test]
fn tool_schema_lookup_is_scope_bound_and_requires_current_discovery() {
    let mut host = build(configuration()).unwrap();
    let capability = CapabilityId::new("records.read").unwrap();
    let revision = ContentDigest::new("a".repeat(64)).unwrap();
    assert_eq!(
        host.tool_schema(&configuration().target, &capability, &revision),
        Err(Error::SessionDenied(ConnectorFailureCode::ProtocolError))
    );
    host.runtime.admission = Arc::new(MetadataOnly);
    let mut wrong_scope = configuration().target;
    wrong_scope.scope = ContextScopeId::new("other-scope").unwrap();
    assert_eq!(
        host.tool_schema(&wrong_scope, &capability, &revision),
        Err(Error::Configuration)
    );
    assert_eq!(
        host.tool_schema(&configuration().target, &capability, &revision),
        Err(Error::InvalidState)
    );
}

// Metadata tests explicitly admit the configured target while keeping all
// dispatch authority denied.
struct MetadataOnly;
impl ConnectorAdmission for MetadataOnly {
    fn admit_target(&self, target: &ConnectorTarget) -> Result<(), ConnectorFailure> {
        if target == &configuration().target {
            Ok(())
        } else {
            Err(denied())
        }
    }
    fn authorize(
        &self,
        request: &ConnectorRequest,
        source: Option<&SourceId>,
    ) -> Result<ConnectorDispatch, ConnectorFailure> {
        Deny.authorize(request, source)
    }
    fn revalidate(
        &self,
        dispatch: &ConnectorDispatch,
        source: Option<&SourceId>,
    ) -> Result<(), ConnectorFailure> {
        Deny.revalidate(dispatch, source)
    }
}

struct SchemaMapping {
    revoke: Option<Arc<gateway_application::connector_admission::ScopedConnectorAdmission>>,
    wrong_binding: bool,
    delay: std::time::Duration,
}
impl ConnectorMapping for SchemaMapping {
    fn inventory(
        &self,
        _: &ConnectorTarget,
        _: &ConnectorManifest,
        _: &ProtocolInventory,
    ) -> Result<ConnectorInventory, Error> {
        Err(Error::Unsupported)
    }

    fn operation(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
        _: &ProtocolInventory,
    ) -> Result<WireOperation, Error> {
        Err(Error::Unsupported)
    }

    fn normalize(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
        _: ProtocolResult,
    ) -> Result<ConnectorObservation, Error> {
        Err(Error::Unsupported)
    }

    fn tool_schema(
        &self,
        target: &ConnectorTarget,
        _: &ConnectorManifest,
        _: &ProtocolInventory,
        capability: &CapabilityId,
        inventory_revision: &ContentDigest,
    ) -> Result<super::super::mapping::MappedToolSchema, Error> {
        if let Some(admission) = &self.revoke {
            admission.revoke();
        }
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        Ok(super::super::mapping::MappedToolSchema {
            target: target.clone(),
            capability: if self.wrong_binding {
                CapabilityId::new("other.capability").unwrap()
            } else {
                capability.clone()
            },
            inventory_revision: inventory_revision.clone(),
            argument_schema_digest: ContentDigest::new("a".repeat(64)).unwrap(),
            wire_argument_schema_digest: ContentDigest::new("b".repeat(64)).unwrap(),
            result_schema_digest: ContentDigest::new("c".repeat(64)).unwrap(),
            argument_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
            result_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
        })
    }
}

fn ready_host(wrong_binding: bool) -> McpConnectorHost {
    ready_host_with_delay(wrong_binding, std::time::Duration::ZERO)
}

fn ready_host_with_delay(wrong_binding: bool, delay: std::time::Duration) -> McpConnectorHost {
    let config = configuration();
    let target = config.target.clone();
    let revision = ContentDigest::new("a".repeat(64)).unwrap();
    let capability = CapabilityId::new("records.read").unwrap();
    let host = McpConnectorHost::new(
        config,
        Box::new(Deny),
        Arc::new(MetadataOnly),
        Box::new(SchemaMapping {
            revoke: None,
            wrong_binding,
            delay,
        }),
        Arc::new(()),
    )
    .unwrap();
    {
        let mut state = host.runtime.state.lock().unwrap();
        state.session.state = SessionState::Ready;
        state.session.inventory = Some(ProtocolInventory {
            tools: vec![json!({"name":"records.read"})],
            ..ProtocolInventory::default()
        });
        state.canonical = Some(ConnectorInventory {
            target,
            revision,
            capabilities: vec![ConnectorCapability {
                capability,
                class: ConnectorOperationClass::Read,
                argument_schema_digest: ContentDigest::new("a".repeat(64)).unwrap(),
                result_schema_digest: ContentDigest::new("c".repeat(64)).unwrap(),
            }],
            resources: vec![],
        });
    }
    host
}

#[test]
fn tool_schema_checks_deadline_after_mapping_returns() {
    let mut config = configuration();
    config.limits.call_timeout = std::time::Duration::from_millis(200);
    let target = config.target.clone();
    let revision = ContentDigest::new("a".repeat(64)).unwrap();
    let capability = CapabilityId::new("records.read").unwrap();
    let host = McpConnectorHost::new(
        config,
        Box::new(Deny),
        Arc::new(MetadataOnly),
        Box::new(SchemaMapping {
            revoke: None,
            wrong_binding: false,
            delay: std::time::Duration::from_millis(250),
        }),
        Arc::new(()),
    )
    .unwrap();
    {
        let mut state = host.runtime.state.lock().unwrap();
        state.session.state = SessionState::Ready;
        state.session.inventory = Some(ProtocolInventory {
            tools: vec![json!({"name":"records.read"})],
            ..ProtocolInventory::default()
        });
        state.canonical = Some(ConnectorInventory {
            target: target.clone(),
            revision: revision.clone(),
            capabilities: vec![ConnectorCapability {
                capability: capability.clone(),
                class: ConnectorOperationClass::Read,
                argument_schema_digest: ContentDigest::new("a".repeat(64)).unwrap(),
                result_schema_digest: ContentDigest::new("c".repeat(64)).unwrap(),
            }],
            resources: vec![],
        });
    }
    assert_eq!(
        host.tool_schema(&target, &capability, &revision),
        Err(Error::Timeout)
    );
}

#[test]
fn tool_schema_uses_the_current_discovery_revision_and_checks_mapping_response_binding() {
    let host = ready_host(false);
    let target = configuration().target;
    let capability = CapabilityId::new("records.read").unwrap();
    let revision = ContentDigest::new("a".repeat(64)).unwrap();
    let schema = host.tool_schema(&target, &capability, &revision).unwrap();
    assert_eq!(schema.target, target);
    assert_eq!(schema.capability, capability);
    assert_eq!(schema.inventory_revision, revision);

    assert_eq!(
        host.tool_schema(
            &configuration().target,
            &CapabilityId::new("records.read").unwrap(),
            &ContentDigest::new("d".repeat(64)).unwrap(),
        ),
        Err(Error::InventoryChanged)
    );

    let wrong = ready_host(true);
    assert_eq!(
        wrong.tool_schema(
            &configuration().target,
            &CapabilityId::new("records.read").unwrap(),
            &ContentDigest::new("a".repeat(64)).unwrap(),
        ),
        Err(Error::InventoryChanged)
    );
}
#[test]
fn typed_arguments_preserve_scalars_and_reject_unqualified_shapes() {
    assert_eq!(typed(&TypedValue::Boolean(true)), Ok(json!(true)));
    assert_eq!(typed(&TypedValue::Integer(42)), Ok(json!(42)));
    assert_eq!(
        typed(&TypedValue::symbol("alpha").unwrap()),
        Ok(json!("alpha"))
    );
    assert_eq!(
        typed(&TypedValue::Decimal(DecimalValue::new(1, 1).unwrap())),
        Err(Error::Schema)
    );
    assert_eq!(
        typed(&TypedValue::Set(vec![TypedValue::Integer(1)])),
        Err(Error::Schema)
    );
    assert_eq!(typed(&TypedValue::Set(vec![])), Err(Error::Schema));
}

struct DiscoveryAdmission(Arc<AtomicBool>);
impl ConnectorAdmission for DiscoveryAdmission {
    fn admit_target(&self, _: &ConnectorTarget) -> Result<(), ConnectorFailure> {
        if self.0.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(denied())
        }
    }
    fn authorize(
        &self,
        _: &ConnectorRequest,
        _: Option<&SourceId>,
    ) -> Result<ConnectorDispatch, ConnectorFailure> {
        Err(denied())
    }
    fn revalidate(
        &self,
        _: &ConnectorDispatch,
        _: Option<&SourceId>,
    ) -> Result<(), ConnectorFailure> {
        Err(denied())
    }
}
struct DiscoveryPeer {
    paginate: bool,
    methods: Arc<Mutex<Vec<String>>>,
    response: Option<Vec<u8>>,
}
impl super::super::transport::Transport for DiscoveryPeer {
    fn send(&mut self, frame: &[u8], context: &CallContext) -> Result<(), Error> {
        context.check()?;
        let request: Value = serde_json::from_slice(frame).unwrap();
        let method = request["method"].as_str().unwrap();
        self.methods.lock().unwrap().push(method.to_owned());
        if let Some(id) = request.get("id") {
            let result = match method {
                "initialize" => json!({
                    "protocolVersion":super::super::MCP_VERSION,
                    "serverInfo":{"name":"peer","version":"1.0.0"},
                    "capabilities":{"tools":{}}
                }),
                "tools/list" if self.paginate => json!({"tools":[],"nextCursor":"next-page"}),
                "tools/list" => json!({"tools":[]}),
                _ => panic!("unexpected discovery method"),
            };
            self.response = Some(
                serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"result":result})).unwrap(),
            );
        }
        Ok(())
    }
    fn receive(&mut self, context: &CallContext) -> Result<Vec<u8>, Error> {
        context.check()?;
        self.response.take().ok_or(Error::Timeout)
    }
    fn close(&mut self) {}
}
struct DiscoveryFactory {
    target_allowed: Arc<AtomicBool>,
    revoke_on_open: bool,
    paginate: bool,
    methods: Arc<Mutex<Vec<String>>>,
}
impl TransportFactory for DiscoveryFactory {
    fn open(
        &self,
        context: &CallContext,
        _: &Limits,
    ) -> Result<Box<dyn super::super::transport::Transport>, Error> {
        context.check()?;
        if self.revoke_on_open {
            self.target_allowed.store(false, Ordering::Release);
        }
        Ok(Box::new(DiscoveryPeer {
            paginate: self.paginate,
            methods: self.methods.clone(),
            response: None,
        }))
    }
}
struct DiscoveryMapping(Arc<AtomicBool>);
impl ConnectorMapping for DiscoveryMapping {
    fn inventory(
        &self,
        target: &ConnectorTarget,
        _: &ConnectorManifest,
        _: &ProtocolInventory,
    ) -> Result<ConnectorInventory, Error> {
        self.0.store(false, Ordering::Release);
        Ok(ConnectorInventory {
            target: target.clone(),
            revision: ContentDigest::new("a".repeat(64)).unwrap(),
            capabilities: vec![],
            resources: vec![],
        })
    }
    fn operation(
        &self,
        dispatch: &ConnectorDispatch,
        source: Option<&SourceId>,
        inventory: &ProtocolInventory,
    ) -> Result<WireOperation, Error> {
        Deny.operation(dispatch, source, inventory)
    }
    fn normalize(
        &self,
        dispatch: &ConnectorDispatch,
        source: Option<&SourceId>,
        result: ProtocolResult,
    ) -> Result<ConnectorObservation, Error> {
        Deny.normalize(dispatch, source, result)
    }
}
struct RevokeDiscoveryTarget {
    allowed: Arc<AtomicBool>,
    after_first_page: bool,
}
impl Observer for RevokeDiscoveryTarget {
    fn record(&self, event: Event) {
        if (!self.after_first_page && event.kind == EventKind::State(SessionState::Ready))
            || (self.after_first_page
                && event.kind == EventKind::Completed
                && event.request_id == Some(2))
        {
            self.allowed.store(false, Ordering::Release);
        }
    }
}

#[test]
fn guarded_discovery_reports_late_revocation_and_rechecks_target_before_frames() {
    // Each case revokes a different authority without changing the other.
    // This covers empty early rejection, factory callbacks before initialize,
    // completed handshake before list, and resource revocation after mapping.
    for stage in ["early", "factory", "ready", "preflight", "page", "mapping"] {
        let target_allowed = Arc::new(AtomicBool::new(stage != "early"));
        let resource_allowed = Arc::new(AtomicBool::new(true));
        let methods = Arc::new(Mutex::new(Vec::new()));
        let config = configuration();
        let target = config.target.clone();
        let observer: Arc<dyn Observer> = if matches!(stage, "ready" | "page") {
            Arc::new(RevokeDiscoveryTarget {
                allowed: target_allowed.clone(),
                after_first_page: stage == "page",
            })
        } else {
            Arc::new(())
        };
        let host = McpConnectorHost::new(
            config,
            Box::new(DiscoveryFactory {
                target_allowed: target_allowed.clone(),
                revoke_on_open: stage == "factory",
                paginate: stage == "page",
                methods: methods.clone(),
            }),
            Arc::new(DiscoveryAdmission(target_allowed)),
            Box::new(DiscoveryMapping(resource_allowed.clone())),
            observer,
        )
        .unwrap();
        let context = CallContext::new(
            NonEmptyText::new("discovery-revocation").unwrap(),
            Instant::now() + Duration::from_secs(1),
        )
        .with_final_guard(Arc::new(move || {
            if resource_allowed.load(Ordering::Acquire) {
                Ok(())
            } else {
                Err(Error::SessionDenied(ConnectorFailureCode::PermissionDenied))
            }
        }));
        let attempts = std::sync::atomic::AtomicUsize::new(0);
        let error = host
            .discover_with_context_and_preflight(&target, &context, &|| {
                if stage == "preflight" && attempts.fetch_add(1, Ordering::SeqCst) == 1 {
                    return Err(Error::SessionDenied(ConnectorFailureCode::PermissionDenied)
                        .failure(&context.correlation, ConnectorEffect::NotDispatched));
                }
                Ok(())
            })
            .unwrap_err();
        let sent = methods.lock().unwrap();
        if matches!(stage, "early" | "factory") {
            assert_eq!(error.effect, ConnectorEffect::NotDispatched, "{stage}");
            assert!(sent.is_empty(), "{stage}: {sent:?}");
        } else {
            assert_eq!(error.effect, ConnectorEffect::NoMutation, "{stage}");
            assert_eq!(sent[0], "initialize");
            assert_eq!(sent[1], "notifications/initialized");
            assert_eq!(
                sent.iter().filter(|m| *m == "tools/list").count(),
                usize::from(matches!(stage, "page" | "mapping")),
            );
        }
        assert!(host.runtime.state.lock().unwrap().canonical.is_none());
    }
}

#[test]
fn absent_recovery_contract_is_explicitly_unsafe_and_disabled_health_is_unavailable() {
    let request = ConnectorRequest {
        target: configuration().target,
        capability: CapabilityId::new("read").unwrap(),
        class: ConnectorOperationClass::Read,
        inventory_revision: ContentDigest::new("a".repeat(64)).unwrap(),
        arguments: BTreeMap::new(),
        task: TaskId::new("task").unwrap(),
        step: PlanStepId::new("step").unwrap(),
        execution: NonEmptyText::new("execution").unwrap(),
        correlation: NonEmptyText::new("correlation").unwrap(),
    };
    assert_eq!(
        Deny.recovery_support(&request, None, &ProtocolInventory::default())
            .unwrap(),
        gateway_application::connector_resilience::RecoverySupport::default()
    );
    let host = build(configuration()).unwrap();
    host.lifecycle(&request.target, ConnectorLifecycleCommand::Disable)
        .unwrap();
    assert_eq!(
        host.health_snapshot().health,
        gateway_application::connector_resilience::ConnectorHealth::Unavailable
    );
}

#[test]
fn tool_schema_does_not_release_metadata_revoked_inside_mapping() {
    use gateway_application::connector_admission::*;
    let config = configuration();
    let binding = ConnectorScopeBinding {
        project: NonEmptyText::new("project").unwrap(),
        scope: config.target.scope.clone(),
        session: None,
        request: None,
    };
    let registry = ConnectorRegistry::rebuild(
        vec![ConnectorRegistration {
            binding: binding.clone(),
            manifest: config.manifest,
            enabled: true,
        }],
        &config.profile,
    )
    .unwrap();
    let admission = registry
        .bind(&binding, &config.target, Arc::new(MetadataOnly))
        .unwrap();
    let mut host = ready_host(false);
    host.runtime.admission = admission.clone();
    host.runtime.mapping = Box::new(SchemaMapping {
        revoke: Some(admission),
        wrong_binding: false,
        delay: std::time::Duration::ZERO,
    });
    assert_eq!(
        host.tool_schema(
            &config.target,
            &CapabilityId::new("records.read").unwrap(),
            &ContentDigest::new("a".repeat(64)).unwrap()
        ),
        Err(Error::SessionDenied(ConnectorFailureCode::PermissionDenied))
    );
}

mod operator_api {
    use super::{Deny, DiscoveryAdmission, HostConfig, configuration};
    use crate::{
        mcp_client::McpConnectorHost,
        operator::{
            Authority, Binding, Failure, HEALTH_READ, HealthPolicy, LIMITS_READ, Request, handle,
        },
    };
    use gateway_application::connectors::{
        ConnectorApplicationPort, ConnectorLifecycleCommand, ConnectorTarget,
    };
    use gateway_application::policy_application::ResolvedStepPolicyInput;
    use gateway_domain::{
        CapabilityClass, CapabilityDefinition, CapabilityId, ExecutionProfile, OperatingMode,
        PlanStepId, PolicyDefinition, PolicyId, ReferenceId,
    };
    use gateway_policy::{Approval, PolicyAuthority, ProcessReadiness, StepFacts};
    use serde_json::json;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    fn policy(capability: &str, class: CapabilityClass) -> HealthPolicy {
        let id = CapabilityId::new(capability).unwrap();
        let authority = PolicyAuthority {
            capabilities: BTreeMap::from([(
                id.clone(),
                CapabilityDefinition::new(id.clone(), class),
            )]),
            policies: vec![
                PolicyDefinition::new(PolicyId::new("fixture").unwrap(), "Fixture", [id.clone()])
                    .unwrap(),
            ],
            ..Default::default()
        };
        let step = ResolvedStepPolicyInput {
            step: PlanStepId::new("inspect").unwrap(),
            capabilities: authority.capabilities.clone(),
            operating_mode: OperatingMode::Development,
            execution_profile: ExecutionProfile::FullPath,
            process: ProcessReadiness::Eligible,
            resolved: true,
            has_prerequisites: false,
            constraints: Default::default(),
            preconditions: Default::default(),
            facts: StepFacts {
                authorizations: BTreeMap::from([(id.clone(), Approval::Granted)]),
                consents: BTreeMap::from([(id, Approval::Granted)]),
                ..Default::default()
            },
        };
        HealthPolicy {
            principal: ReferenceId::new("private-principal").unwrap(),
            target: configuration().target,
            authority,
            step,
        }
    }

    struct Deployment {
        host: McpConnectorHost,
        policy: HealthPolicy,
        audit_down: Cell<bool>,
        authorized: Cell<Option<&'static str>>,
        last: Cell<Option<Result<(), Failure>>>,
        limits_audit: Cell<Option<Result<(), Failure>>>,
    }

    impl Deployment {
        fn binding(&self, principal: &ReferenceId) -> Binding<'_> {
            assert_eq!(principal.as_str(), "private-principal");
            // Deliberately return the same host even for a different scope.
            Binding {
                host: &self.host,
                policy: HealthPolicy {
                    principal: self.policy.principal.clone(),
                    target: self.policy.target.clone(),
                    authority: self.policy.authority.clone(),
                    step: self.policy.step.clone(),
                },
                revision: 42,
            }
        }
    }

    impl Authority for Deployment {
        fn authenticate(&self, cookie: &str) -> Result<ReferenceId, Failure> {
            match cookie {
                "private-cookie" => Ok(ReferenceId::new("private-principal").unwrap()),
                "offline" => Err(Failure::Unavailable),
                _ => Err(Failure::Unauthenticated),
            }
        }

        fn authorize_health_read(
            &self,
            principal: &ReferenceId,
            _: &ConnectorTarget,
        ) -> Result<Binding<'_>, Failure> {
            self.authorized.set(Some(HEALTH_READ));
            Ok(self.binding(principal))
        }

        fn authorize_limits_read(
            &self,
            principal: &ReferenceId,
            _: &ConnectorTarget,
        ) -> Result<Binding<'_>, Failure> {
            self.authorized.set(Some(LIMITS_READ));
            Ok(self.binding(principal))
        }

        fn audit_limits_read(
            &self,
            _: Option<&ReferenceId>,
            _: Option<&ConnectorTarget>,
            outcome: Result<(), Failure>,
        ) -> Result<(), Failure> {
            self.limits_audit.set(Some(outcome));
            if self.audit_down.get() {
                return Err(Failure::Unavailable);
            }
            Ok(())
        }

        fn audit_health_read(
            &self,
            _: Option<&ReferenceId>,
            _: Option<&ConnectorTarget>,
            outcome: Result<(), Failure>,
        ) -> Result<(), Failure> {
            self.last.set(Some(outcome));
            if self.audit_down.get() {
                return Err(Failure::Unavailable);
            }
            Ok(())
        }
    }

    fn deployment() -> Deployment {
        Deployment {
            host: limits_host(configuration(), Arc::new(AtomicBool::new(true))),
            policy: policy(HEALTH_READ, CapabilityClass::Inspect),
            audit_down: Cell::new(false),
            authorized: Cell::new(None),
            last: Cell::new(None),
            limits_audit: Cell::new(None),
        }
    }

    fn read() -> Request<'static> {
        Request {
            method: "GET",
            host: "127.0.0.1:9443",
            origin: Some("https://127.0.0.1:9443"),
            operator_header: Some("1"),
            session_cookie: Some("private-cookie"),
            raw_target: "/operator/v1/scopes/scope/connectors/example.records/health",
            expected_revision: Some("42"),
        }
    }

    fn limits() -> Request<'static> {
        Request {
            raw_target: "/operator/v1/scopes/scope/connectors/example.records/limits",
            ..read()
        }
    }

    fn limits_host(config: HostConfig, admitted: Arc<AtomicBool>) -> McpConnectorHost {
        McpConnectorHost::new(
            config,
            Box::new(Deny),
            Arc::new(DiscoveryAdmission(admitted)),
            Box::new(Deny),
            Arc::new(()),
        )
        .unwrap()
    }

    #[test]
    fn limits_are_effective_host_values_with_separate_permission_and_audit() {
        let mut deployment = deployment();
        let mut config = configuration();
        config.limits = crate::mcp_client::Limits {
            max_inbound_frame_bytes: 4096,
            max_outbound_frame_bytes: 1024,
            max_message_bytes: 2048,
            inventory_bytes: 8192,
            items: 17,
            pages: 3,
            events_per_request: 19,
            call_timeout: std::time::Duration::from_nanos(5_000_123),
            shutdown: std::time::Duration::from_nanos(456),
        };
        let admitted = Arc::new(AtomicBool::new(true));
        deployment.host = limits_host(config, admitted.clone());
        let denied = handle(
            9443,
            &deployment,
            Request {
                expected_revision: Some("41"),
                ..limits()
            },
        );
        assert_eq!(denied.status, 403);
        assert_eq!(denied.body, json!({"code":"denied"}));
        assert_eq!(deployment.limits_audit.take(), Some(Err(Failure::Denied)));
        assert_eq!(deployment.last.take(), None);
        deployment.policy = policy(LIMITS_READ, CapabilityClass::Inspect);
        assert_eq!(handle(9443, &deployment, read()).status, 403);
        assert_eq!(deployment.authorized.take(), Some(HEALTH_READ));
        assert_eq!(deployment.last.take(), Some(Err(Failure::Denied)));
        assert_eq!(deployment.limits_audit.take(), None);
        let response = handle(9443, &deployment, limits());
        assert_eq!(response.status, 200);
        assert_eq!(deployment.authorized.take(), Some(LIMITS_READ));
        assert!(response.headers.contains(&("Cache-Control", "no-store")));
        let observed = response.body["observed_at"].as_u64().unwrap();
        assert_eq!(
            response.body,
            json!({
                "source": "mcp_host",
                "revision": "42",
                "observed_at": observed,
                "expires_at": observed + 15,
                "limits": {
                    "inbound_frame_bytes": 2048,
                    "outbound_frame_bytes": 1024,
                    "message_bytes": 2048,
                    "inventory_bytes": 8192,
                    "items": 17,
                    "pages": 3,
                    "events_per_request": 19,
                    "call_timeout_ns": 5_000_123,
                    "shutdown_ns": 456,
                }
            })
        );
        assert_eq!(deployment.limits_audit.take(), Some(Ok(())));
        assert_eq!(deployment.last.take(), None);
        admitted.store(false, Ordering::Release);
        let revoked = handle(
            9443,
            &deployment,
            Request {
                expected_revision: Some("41"),
                ..limits()
            },
        );
        assert_eq!(revoked.status, 403);
        assert_eq!(revoked.body, json!({"code":"denied"}));
        assert_eq!(deployment.limits_audit.take(), Some(Err(Failure::Denied)));
        admitted.store(true, Ordering::Release);
        deployment.audit_down.set(true);
        let unavailable = handle(9443, &deployment, limits());
        assert_eq!(unavailable.status, 503);
        assert_eq!(unavailable.body, json!({"code":"unavailable"}));
        assert_eq!(deployment.host.health_snapshot().attempts, 0);
    }

    #[test]
    fn limits_recheck_session_scope_revision_and_current_policy_without_provider_calls() {
        let mut deployment = deployment();
        deployment.host = limits_host(configuration(), Arc::new(AtomicBool::new(true)));
        deployment.policy = policy(LIMITS_READ, CapabilityClass::Inspect);
        for (request, status, failure) in [
            (
                Request {
                    session_cookie: None,
                    ..limits()
                },
                401,
                Failure::Unauthenticated,
            ),
            (
                Request {
                    method: "POST",
                    ..limits()
                },
                400,
                Failure::Invalid,
            ),
            (
                Request {
                    origin: Some("https://else"),
                    ..limits()
                },
                403,
                Failure::Denied,
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/else/connectors/example.records/limits",
                    ..limits()
                },
                403,
                Failure::Denied,
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/scope/connectors/else/limits",
                    ..limits()
                },
                403,
                Failure::Denied,
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/../connectors/example.records/limits",
                    ..limits()
                },
                400,
                Failure::Invalid,
            ),
            (
                Request {
                    expected_revision: Some("41"),
                    ..limits()
                },
                409,
                Failure::Stale,
            ),
        ] {
            let response = handle(9443, &deployment, request);
            assert_eq!(response.status, status);
            assert_eq!(response.body.as_object().unwrap().len(), 1);
            assert!(response.body["code"].is_string());
            assert_eq!(deployment.limits_audit.take(), Some(Err(failure)));
            assert_eq!(deployment.last.take(), None);
        }
        deployment.policy.step.facts.authorizations.clear();
        assert_eq!(handle(9443, &deployment, limits()).status, 403);
        deployment.policy = policy(LIMITS_READ, CapabilityClass::Mutate);
        assert_eq!(handle(9443, &deployment, limits()).status, 403);
        deployment.policy = policy(LIMITS_READ, CapabilityClass::Inspect);
        deployment.policy.step.process = ProcessReadiness::Blocked;
        assert_eq!(handle(9443, &deployment, limits()).status, 403);
        assert_eq!(deployment.host.health_snapshot().attempts, 0);
    }

    #[test]
    fn revoked_health_target_hides_revision_and_audits_the_denial() {
        let mut deployment = deployment();
        let admitted = Arc::new(AtomicBool::new(true));
        deployment.host = limits_host(configuration(), admitted.clone());
        assert_eq!(handle(9443, &deployment, read()).status, 200);
        admitted.store(false, Ordering::Release);
        let stale = Request {
            expected_revision: Some("41"),
            ..read()
        };
        for request in [read(), stale] {
            let response = handle(9443, &deployment, request);
            assert_eq!(response.status, 403);
            assert_eq!(response.body, json!({"code":"denied"}));
            assert_eq!(deployment.last.take(), Some(Err(Failure::Denied)));
        }
        assert_eq!(deployment.host.health_snapshot().attempts, 0);
    }

    #[test]
    fn local_snapshot_requires_live_authority_and_audit_each_time() {
        let mut deployment = deployment();
        let response = handle(9443, &deployment, read());
        assert_eq!(response.status, 200);
        let observed = response.body["observed_at"].as_u64().unwrap();
        assert_eq!(
            response.body,
            json!({
                "source": "mcp_host",
                "state": "unknown",
                "revision": "42",
                "partial": true,
                "observed_at": observed,
                "expires_at": observed + 15
            })
        );
        assert_eq!(deployment.last.get(), Some(Ok(())));
        deployment
            .host
            .lifecycle(&configuration().target, ConnectorLifecycleCommand::Disable)
            .unwrap();
        assert_eq!(
            handle(9443, &deployment, read()).body["state"],
            "unavailable"
        );
        deployment.policy.step.facts.authorizations.clear();
        assert_eq!(handle(9443, &deployment, read()).status, 403);
        assert_eq!(deployment.last.get(), Some(Err(Failure::Denied)));
        deployment.policy = policy(HEALTH_READ, CapabilityClass::Inspect);
        deployment.audit_down.set(true);
        let response = handle(9443, &deployment, read());
        assert_eq!(response.status, 503);
        assert_eq!(response.body, json!({"code": "unavailable"}));
        assert_eq!(deployment.host.health_snapshot().attempts, 0);
    }

    #[test]
    fn cg09_requires_the_exact_current_inspection_before_revision_disclosure() {
        let mut deployment = deployment();
        let denied = |deployment: &Deployment| {
            let request = Request {
                expected_revision: Some("41"),
                ..read()
            };
            let response = handle(9443, deployment, request);
            assert_eq!(response.status, 403);
            assert_eq!(response.body, json!({"code": "denied"}));
            assert_eq!(deployment.last.take(), Some(Err(Failure::Denied)));
        };
        deployment.policy = policy("repository.read", CapabilityClass::Inspect);
        denied(&deployment);
        deployment.policy = policy(HEALTH_READ, CapabilityClass::Mutate);
        denied(&deployment);
        let changes: [fn(&mut HealthPolicy); 8] = [
            |p| p.principal = ReferenceId::new("other").unwrap(),
            |p| p.target.scope = gateway_domain::ContextScopeId::new("other").unwrap(),
            |p| p.authority.policies.clear(),
            |p| p.step.capabilities.clear(),
            |p| p.step.process = ProcessReadiness::Blocked,
            |p| p.step.process = ProcessReadiness::NotApplicable,
            |p| p.step.resolved = false,
            |p| p.step.preconditions = ["missing".to_owned()].into(),
        ];
        for change in changes {
            deployment.policy = policy(HEALTH_READ, CapabilityClass::Inspect);
            change(&mut deployment.policy);
            denied(&deployment);
        }
    }

    #[test]
    fn direct_api_rejects_untrusted_inputs_without_returning_scoped_data() {
        let deployment = deployment();
        for (request, status, code) in [
            (
                Request {
                    session_cookie: None,
                    ..read()
                },
                401,
                "unauthenticated",
            ),
            (
                Request {
                    session_cookie: Some("dashboard"),
                    ..read()
                },
                401,
                "unauthenticated",
            ),
            (
                Request {
                    session_cookie: Some("offline"),
                    ..read()
                },
                503,
                "unavailable",
            ),
            (
                Request {
                    method: "POST",
                    ..read()
                },
                400,
                "invalid_request",
            ),
            (
                Request {
                    origin: Some("https://foreign"),
                    ..read()
                },
                403,
                "denied",
            ),
            (
                Request {
                    host: "foreign",
                    ..read()
                },
                403,
                "denied",
            ),
            (
                Request {
                    operator_header: None,
                    ..read()
                },
                403,
                "denied",
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/else/connectors/example.records/health",
                    ..read()
                },
                403,
                "denied",
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/scope/connectors/else/health",
                    ..read()
                },
                403,
                "denied",
            ),
            (
                Request {
                    raw_target: "/operator/v1/scopes/%2F/connectors/example.records/health",
                    ..read()
                },
                400,
                "invalid_request",
            ),
            (
                Request {
                    expected_revision: Some("041"),
                    ..read()
                },
                400,
                "invalid_request",
            ),
            (
                Request {
                    expected_revision: Some("41"),
                    ..read()
                },
                409,
                "stale_revision",
            ),
        ] {
            deployment.last.set(None);
            let response = handle(9443, &deployment, request);
            assert_eq!(response.status, status);
            assert_eq!(response.body, json!({"code": code}));
            assert!(response.headers.contains(&("Cache-Control", "no-store")));
            assert!(matches!(deployment.last.get(), Some(Err(_))));
        }
    }
}
