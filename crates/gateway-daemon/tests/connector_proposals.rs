//! #401 controlled COMPONENT integration. No installed policy source, model
//! inference, live mutation or session completion is qualified by this fixture.
use gateway_application::{
    connector_manifest::*,
    connector_policy::*,
    connector_proposals::*,
    connectors::*,
    output_verification::*,
    policy_application::*,
    prompt_ir::*,
    prompt_rendering::*,
    sessions::{
        ActionBinding, BindingId, ClientOwnerId, ConsentRecordRef, ConsentStatus, DispatchId,
        InteractionAuthorityPort, OwnerBinding, PendingId, PrincipalId, ProjectId, RecordId,
        Revision, RunId, SessionError, SessionId, VerifiedConsent, WorkspaceId, content_reference,
    },
};
use gateway_daemon::mcp_client::{mapping::*, normalization::*, transport::*, *};
use gateway_domain::{
    model_invocation::*, output_verification::*, prompt_ir::*, semantic_output::*, *,
};
use gateway_policy::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
#[allow(dead_code)]
#[path = "../../gateway-application/tests/support/composition.rs"]
mod composition;
#[path = "support/connector_proposal_fixture.rs"]
mod fixture;
#[path = "support/model_http.rs"]
mod model_http;
#[path = "../../../tests/fixtures/prompt-rendering-v1/support.rs"]
mod prompt;
#[path = "../../gateway-application/tests/support/mod.rs"]
mod support;
use fixture::*;

#[test]
fn bounded_http_proposal_crosses_verification_before_native_mcp_dispatch() {
    use gateway_application::{
        closed_loop::LoopDecision,
        codex::RequestContext,
        invocation_resilience::{InvocationAttemptResult, InvocationRun},
    };
    use gateway_daemon::model_adapters::{AdapterKind, AdapterRenderer, HttpModelAdapter};
    use gateway_domain::{invocation_resilience::InvocationRunLimits, prompt_rendering::*};
    use std::time::{Duration, Instant};

    struct ByteCounter;
    impl TokenizerPort for ByteCounter {
        fn count(&self, r: &TokenCountRequest<'_>) -> Result<TokenCountResult, RenderDiagnostic> {
            Ok(TokenCountResult {
                profile: r.profile.clone(),
                payload_digest: r.payload_digest.clone(),
                mode: CountMode::Estimated,
                provenance: prompt::model::pin("fixture-byte-counter"),
                usage: TokenUsage {
                    instruction_tokens: 0,
                    task_tokens: 0,
                    context_tokens: 0,
                    evidence_tokens: 0,
                    tool_schema_tokens: 0,
                    framing_tokens: r.payload.len() as u64,
                },
            })
        }
    }

    let f = Fixture::new(false, "normal");
    let ir = &f.ir;
    let p = ir.prepared();
    let kind = AdapterKind::ChatCompletionsV1;
    let renderer = AdapterRenderer::new(kind, p.clone()).unwrap();
    let (renderer_id, template_version) = renderer.identity();
    let profile = TokenizerProfile {
        schema_version: SchemaVersion::V1,
        model: p.capability().data().model.clone(),
        generation_profile: p.invocation().data().generation.content_digest(),
        tokenizer: ReferenceId::new("fixture-byte-counter").unwrap(),
        tokenizer_version: ReferenceId::new("1").unwrap(),
        renderer: renderer_id,
        template_version,
    };
    let rendered =
        render_invocation_ir(ir, f.admission.as_ref(), profile, &renderer, &ByteCounter).unwrap();
    let fixture_output = f.wire(1);
    let content = json!({
        "result": fixture_output["result"],
        "tools": [{
            "capability": fixture_output["tools"][0]["capability"]["id"],
            "arguments": fixture_output["tools"][0]["arguments"]
        }]
    });
    let reply = json!({
        "model": p.capability().data().model.id,
        "choices":[{"finish_reason":"stop","message":{"content":content.to_string()}}]
    });
    let (endpoint, server) =
        model_http::server(kind, 200, reply.to_string(), Duration::ZERO, false);
    let adapter = HttpModelAdapter::new(kind, endpoint, None).unwrap();
    let context = RequestContext::new("fixture".into(), Instant::now() + Duration::from_secs(5));
    let mut run = InvocationRun::new(
        ir.clone(),
        InvocationRunLimits {
            schema_version: SchemaVersion::V1,
            max_attempts: 1,
            timeout_ms: 5000,
            invocation_input_tokens: 90_000,
            invocation_output_tokens: 1024,
            run_input_tokens: 90_000,
            run_output_tokens: 1024,
            cost_microunits: 0,
            output_bytes: 4096,
            reconciliation_tolerance: 0,
        },
        context,
    )
    .unwrap();
    let InvocationAttemptResult::Parsed(parsed) = run
        .dispatch(
            ir,
            &rendered,
            LoopDecision::Continue,
            0,
            f.admission.as_ref(),
            &adapter,
        )
        .unwrap()
    else {
        panic!("expected validated proposal data");
    };
    server.join().unwrap();
    assert_eq!(f.calls(), 0);
    let verified = verify_output(ir, *parsed, f.admission.as_ref(), vec![]).unwrap();
    let batch = f.dispatch(ir, &verified).unwrap();
    assert!(batch.all_calls_returned, "{:?}", batch.failure);
    assert_eq!(f.calls(), 1);
}

#[test]
fn admitted_and_verified_native_inspection_crosses_actual_mapper_cg09_and_stdio_once() {
    let f = Fixture::new(false, "normal");
    let verified = f.verified(1);
    let batch = f.dispatch(&f.ir, &verified).unwrap();
    assert!(batch.all_calls_returned, "{:?}", batch.failure);
    assert_eq!(batch.results.len(), 1);
    assert!(batch.failure.is_none());
    let r = &batch.results[0];
    assert_eq!(r.request.task, f.ir.prepared().invocation().data().task.id);
    assert_eq!(r.request.step, f.policy.lock().unwrap().native.step);
    assert_eq!(r.request.execution, f.coordinates.lock().unwrap().execution);
    assert_eq!(r.observation.target, r.request.target);
    assert_eq!(r.observation.correlation, r.request.correlation);
    assert_eq!(
        r.observation.inventory_revision,
        r.request.inventory_revision
    );
    assert_eq!(f.calls(), 1);
    assert_eq!(f.policy.lock().unwrap().audits, 2);
}
#[test]
fn current_native_policy_denial_missing_mutation_consent_and_pre_effect_change_send_zero() {
    for mode in ["authorization", "consent", "process", "stale"] {
        let f = Fixture::new(mode == "consent", "normal");
        let verified = f.verified(1);
        {
            let mut state = f.policy.lock().unwrap();
            let step = state.native.step.clone();
            let cap = state.native.capability.clone();
            match mode {
                "authorization" => {
                    state
                        .native
                        .context
                        .steps
                        .get_mut(&step)
                        .unwrap()
                        .authorizations
                        .insert(cap, Approval::Denied);
                }
                "consent" => {
                    state
                        .native
                        .context
                        .steps
                        .get_mut(&step)
                        .unwrap()
                        .consents
                        .clear();
                }
                "process" => {
                    let constraints = &mut state
                        .native
                        .context
                        .steps
                        .get_mut(&step)
                        .unwrap()
                        .satisfied_constraints;
                    assert!(constraints.remove("[\"primary-agent\",\"alpha\"]"));
                }
                _ => state.change_before_effect = true,
            }
        }
        let batch = f.dispatch(&f.ir, &verified).unwrap();
        assert!(batch.results.is_empty(), "{mode}");
        assert!(
            matches!(
                batch.failure,
                Some((
                    0,
                    ProposalError::Connector(ConnectorFailure {
                        effect: ConnectorEffect::NotDispatched,
                        ..
                    })
                ))
            ),
            "{mode}"
        );
        assert_eq!(f.calls(), 0, "{mode}");
    }
}
#[test]
fn verified_proposals_cannot_escape_current_inventory_scope_or_semantic_references() {
    for change in [
        "inventory",
        "schema",
        "scope",
        "reference",
        "step-during-discovery",
        "execution-during-discovery",
    ] {
        let f = Fixture::new(false, "normal");
        let verified = f.verified(1);
        match change {
            "inventory" => f.discovery_fault.store(1, Ordering::SeqCst),
            "schema" => f.discovery_fault.store(2, Ordering::SeqCst),
            "scope" => {
                f.coordinates.lock().unwrap().target.scope =
                    ContextScopeId::new("foreign-project").unwrap()
            }
            "reference" => {
                f.admission.references_revoked.store(true, Ordering::SeqCst);
                assert!(
                    f.admission.validate_current(&f.ir).is_ok(),
                    "IR equality alone cannot replace native reference admission"
                );
            }
            "step-during-discovery" => f.discovery_fault.store(3, Ordering::SeqCst),
            _ => f.discovery_fault.store(4, Ordering::SeqCst),
        }
        let batch = f.dispatch(&f.ir, &verified).unwrap();
        assert!(batch.results.is_empty(), "{change}");
        assert!(batch.failure.is_some(), "{change}");
        assert_eq!(f.calls(), 0, "{change}");
    }
    let unpinned = Fixture::without_pin();
    let verified = unpinned.verified(1);
    let batch = unpinned.dispatch(&unpinned.ir, &verified).unwrap();
    assert!(batch.results.is_empty());
    assert!(batch.failure.is_some());
    assert_eq!(unpinned.calls(), 0);
}
#[test]
fn unverified_foreign_capability_arguments_and_invocation_do_not_reach_the_peer() {
    let f = Fixture::new(false, "normal");
    for field in ["unknown-tool", "capability-revision", "arguments", "scope"] {
        let mut raw = f.wire(2);
        match field {
            "unknown-tool" => raw["tools"][1]["capability"]["id"] = json!("unknown-capability"),
            "capability-revision" => {
                raw["tools"][1]["capability"]["revision"] = json!("foreign-revision")
            }
            "scope" => raw["tools"][1]["capability"]["scope"] = json!("foreign-project"),
            _ => raw["tools"][1]["arguments"]["query"] = json!(123),
        }
        assert!(
            gateway_application::output_parsing::parse_invocation_output(
                &f.ir,
                &serde_json::to_vec(&raw).unwrap()
            )
            .is_err(),
            "{field}"
        );
        assert_eq!(f.calls(), 0);
    }
    let foreign = Fixture::new(false, "normal");
    let verified = foreign.verified(1);
    assert!(matches!(
        f.dispatch(&f.ir, &verified),
        Err(ProposalError::StaleInvocation)
    ));
    assert_eq!(f.calls(), 0);
}
#[test]
fn ordered_results_stop_at_policy_denial_and_identical_proposals_have_distinct_instances() {
    let f = Fixture::new(false, "normal");
    let verified = f.verified(3);
    f.policy.lock().unwrap().deny_after = Some(1);
    let batch = f.dispatch(&f.ir, &verified).unwrap();
    assert!(!batch.all_calls_returned);
    assert_eq!(batch.results.len(), 1, "{:?}", batch.failure);
    assert!(matches!(batch.failure, Some((1, _))));
    assert_eq!(f.calls(), 1);
    let all = Fixture::new(false, "normal");
    let verified = all.verified(2);
    let batch = all.dispatch(&all.ir, &verified).unwrap();
    assert!(batch.all_calls_returned, "{:?}", batch.failure);
    assert_eq!(all.calls(), 2);
    assert_ne!(
        batch.results[0].request.correlation,
        batch.results[1].request.correlation
    );
}

#[test]
fn second_proposal_policy_consent_or_deadline_failure_prevents_every_tool_call() {
    for (failure, code) in [
        (RejectSecond::Policy, ConnectorFailureCode::PermissionDenied),
        (
            RejectSecond::Consent,
            ConnectorFailureCode::PermissionDenied,
        ),
        (RejectSecond::Deadline, ConnectorFailureCode::Timeout),
    ] {
        let f = Fixture::new(true, "normal");
        f.policy.lock().unwrap().reject_second = Some(failure);
        let batch = f.dispatch(&f.ir, &f.verified(2)).unwrap();
        assert!(batch.results.is_empty());
        assert!(!batch.all_calls_returned);
        let Some((1, ProposalError::Connector(failure))) = batch.failure else {
            panic!("expected a connector admission failure for the second proposal");
        };
        assert_eq!(failure.code, code);
        assert_eq!(failure.effect, ConnectorEffect::NotDispatched);
        assert_eq!(f.calls(), 0);
    }
}

#[test]
fn session_preview_matches_the_ordered_batch_without_authorizing_dispatch() {
    let f = Fixture::new(true, "normal");
    let coordinates = f.coordinates.lock().unwrap().clone();
    let binding = ConnectorSessionBinding {
        target: coordinates.target,
        step: coordinates.step,
        execution: coordinates.execution,
    };
    let inventory = f.discover(&binding.target);
    let verified = f.verified(2);
    let preview = bind_connector_proposals(&f.ir, &verified, &binding, &inventory).unwrap();
    assert_eq!(preview.len(), 2);
    assert_ne!(
        preview[0].request.correlation,
        preview[1].request.correlation
    );

    let batch = connector_proposal_batch_binding(&f.ir, &preview).unwrap();
    assert_eq!(batch.invocation_id(), &f.ir.identity().invocation_id);
    assert_eq!(batch, f.dispatcher().prepare(&f.ir, &verified).unwrap());
    assert_eq!(
        connector_proposal_batch_binding(&f.ir, &[])
            .unwrap()
            .action_references(),
        Err(SessionError::InvalidInteraction)
    );

    let mut stale = inventory.clone();
    stale.revision = context_content_digest(b"changed inventory revision");
    assert!(matches!(
        bind_connector_proposals(&f.ir, &verified, &binding, &stale),
        Err(ProposalError::StaleInvocation)
    ));
    let mut ambiguous = inventory;
    ambiguous
        .capabilities
        .push(ambiguous.capabilities[0].clone());
    assert!(matches!(
        bind_connector_proposals(&f.ir, &verified, &binding, &ambiguous),
        Err(ProposalError::InvalidProposal)
    ));
    assert_eq!(f.policy.lock().unwrap().audits, 0);
    assert_eq!(f.calls(), 0);
}

#[test]
fn resumed_dispatch_rebinds_the_exact_ordered_requests_before_authorization() {
    let f = Fixture::new(true, "normal");
    let verified = f.verified(2);
    let dispatcher = f.dispatcher();
    let prepared = dispatcher.prepare(&f.ir, &verified).unwrap();
    assert_eq!(prepared.ordered_requests().len(), 2);
    assert_ne!(
        prepared.ordered_requests()[0],
        prepared.ordered_requests()[1]
    );
    let wire = serde_json::to_vec(&prepared).unwrap();
    let reloaded: ProposalBatchBinding = serde_json::from_slice(&wire).unwrap();
    assert_eq!(prepared, reloaded);
    assert_eq!(f.calls(), 0);
    assert_eq!(f.policy.lock().unwrap().audits, 0);

    let mut reordered: Value = serde_json::from_slice(&wire).unwrap();
    reordered["ordered_requests"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    let reordered = serde_json::from_value(reordered).unwrap();
    assert_eq!(
        dispatcher.dispatch_prepared(&f.ir, &verified, &reordered),
        Err(ProposalError::StaleInvocation)
    );
    assert_eq!(
        dispatcher.dispatch_prepared(&f.ir, &f.verified(1), &reloaded),
        Err(ProposalError::StaleInvocation)
    );
    let mut changed_arguments = f.wire(2);
    changed_arguments["tools"][1]["arguments"]["query"] = json!("different-record");
    let parsed = gateway_application::output_parsing::parse_invocation_output(
        &f.ir,
        &serde_json::to_vec(&changed_arguments).unwrap(),
    )
    .unwrap();
    let changed_arguments = verify_output(&f.ir, parsed, f.admission.as_ref(), vec![]).unwrap();
    assert_eq!(
        dispatcher.dispatch_prepared(&f.ir, &changed_arguments, &reloaded),
        Err(ProposalError::StaleInvocation)
    );
    let original_execution = {
        let mut coordinates = f.coordinates.lock().unwrap();
        std::mem::replace(
            &mut coordinates.execution,
            NonEmptyText::new("replacement-execution").unwrap(),
        )
    };
    assert_eq!(
        dispatcher.dispatch_prepared(&f.ir, &verified, &reloaded),
        Err(ProposalError::StaleInvocation)
    );
    f.coordinates.lock().unwrap().execution = original_execution;
    assert_eq!(f.policy.lock().unwrap().audits, 0);
    assert_eq!(f.calls(), 0);

    f.policy.lock().unwrap().reject_second = Some(RejectSecond::Consent);
    let denied = dispatcher
        .dispatch_prepared(&f.ir, &verified, &reloaded)
        .unwrap();
    assert!(matches!(
        denied.failure,
        Some((1, ProposalError::Connector(_)))
    ));
    assert_eq!(f.calls(), 0);

    f.policy.lock().unwrap().reject_second = None;
    let completed = dispatcher
        .dispatch_prepared(&f.ir, &verified, &reloaded)
        .unwrap();
    assert!(completed.all_calls_returned, "{:?}", completed.failure);
    assert_eq!(f.calls(), 2);
}

#[test]
fn authority_change_during_pre_effect_audit_prevents_the_send() {
    let f = Fixture::new(true, "normal");
    f.policy.lock().unwrap().revoke_on_pre_effect = Some(f.admission.clone());
    let batch = f.dispatch(&f.ir, &f.verified(2)).unwrap();
    assert!(f.admission.references_revoked.load(Ordering::SeqCst));
    assert!(batch.results.is_empty());
    assert!(matches!(
        batch.failure,
        Some((
            0,
            ProposalError::Connector(ConnectorFailure {
                code: ConnectorFailureCode::PermissionDenied,
                effect: ConnectorEffect::NotDispatched,
                ..
            }),
        ))
    ));
    assert_eq!(f.calls(), 0);
}

#[test]
fn exact_session_consent_is_checked_before_authorization_and_again_before_the_first_effect() {
    struct Authority {
        validations: AtomicUsize,
        allowed_checks: usize,
    }
    impl InteractionAuthorityPort for Authority {
        fn load_consent(
            &self,
            _: &OwnerBinding,
            _: &ConsentRecordRef,
        ) -> Result<ConsentStatus, SessionError> {
            Err(SessionError::Unavailable)
        }
        fn live_status(&self, grant: &VerifiedConsent) -> Result<ConsentStatus, SessionError> {
            let count = self.validations.fetch_add(1, Ordering::SeqCst);
            Ok(if count < self.allowed_checks {
                ConsentStatus::Granted(Box::new(grant.clone()))
            } else {
                ConsentStatus::Withdrawn
            })
        }
    }

    let f = Fixture::new(true, "normal");
    let dispatcher = f.dispatcher();
    let verified = f.verified(2);
    let prepared = dispatcher.prepare(&f.ir, &verified).unwrap();
    let (action, arguments) = prepared.action_references().unwrap();
    let binding = ActionBinding {
        owner: OwnerBinding {
            principal: PrincipalId::new("authenticated-owner").unwrap(),
            workspace: WorkspaceId::new("fixture-workspace").unwrap(),
            project: ProjectId::new("project-x").unwrap(),
            binding: BindingId::new("fixture-binding").unwrap(),
            client_owner: ClientOwnerId::new("fixture-client").unwrap(),
        },
        session: SessionId::new("fixture-session").unwrap(),
        run: RunId::new("fixture-run").unwrap(),
        pending: PendingId::new("fixture-pending").unwrap(),
        issued_revision: Revision::new(10).unwrap(),
        dispatch: DispatchId::new("fixture-dispatch").unwrap(),
        step: RecordId::new(f.coordinates.lock().unwrap().step.as_str()).unwrap(),
        action,
        arguments,
        artifact_basis: content_reference("retained-before", b"complete snapshot").unwrap(),
        authority: content_reference("current-authority", b"native policy").unwrap(),
        expires_at_ms: 200,
    };
    let signer = gateway_application::sessions::ConsentAuthority::new([5; 32]);
    let row = signer
        .sign(
            binding.clone(),
            binding.owner.principal.clone(),
            gateway_application::sessions::GrantState::Granted,
        )
        .unwrap();
    let grant = signer.verify(&row, &binding.owner, &binding, 1).unwrap();
    let active = Authority {
        validations: AtomicUsize::new(0),
        allowed_checks: usize::MAX,
    };
    let consent = ConnectorBatchConsent {
        binding: &binding,
        accepted_revision: binding.issued_revision.next().unwrap(),
        grant: &grant,
        authority: &active,
        now_ms: &|| Ok(100),
    };
    struct OfflineAuthority;
    impl InteractionAuthorityPort for OfflineAuthority {
        fn load_consent(
            &self,
            _: &OwnerBinding,
            _: &ConsentRecordRef,
        ) -> Result<ConsentStatus, SessionError> {
            Err(SessionError::Unavailable)
        }
        fn live_status(&self, _: &VerifiedConsent) -> Result<ConsentStatus, SessionError> {
            Err(SessionError::Unavailable)
        }
    }
    for unavailable in [
        ConnectorBatchConsent {
            authority: &OfflineAuthority,
            ..consent
        },
        ConnectorBatchConsent {
            now_ms: &|| Err(SessionError::Unavailable),
            ..consent
        },
    ] {
        assert_eq!(
            dispatcher.dispatch_approved(&f.ir, &verified, &prepared, &unavailable),
            Err(ProposalError::PolicyDenied)
        );
        assert_eq!(f.policy.lock().unwrap().audits, 0);
    }
    let mut stale_binding = binding.clone();
    stale_binding.authority = content_reference("current-authority", b"changed policy").unwrap();
    let stale = ConnectorBatchConsent {
        binding: &stale_binding,
        ..consent
    };
    assert_eq!(
        dispatcher.dispatch_approved(&f.ir, &verified, &prepared, &stale),
        Err(ProposalError::PolicyDenied)
    );
    let mut other_step = binding.clone();
    other_step.step = RecordId::new("different-planned-step").unwrap();
    let other_step_consent = ConnectorBatchConsent {
        binding: &other_step,
        ..consent
    };
    assert_eq!(
        dispatcher.dispatch_approved(&f.ir, &verified, &prepared, &other_step_consent),
        Err(ProposalError::StaleInvocation)
    );
    let mut other_action = binding.clone();
    other_action.arguments = content_reference("changed-batch", b"other argument").unwrap();
    let other_action_consent = ConnectorBatchConsent {
        binding: &other_action,
        ..consent
    };
    assert_eq!(
        dispatcher.dispatch_approved(&f.ir, &verified, &prepared, &other_action_consent),
        Err(ProposalError::StaleInvocation)
    );
    let expired = ConnectorBatchConsent {
        now_ms: &|| Ok(200),
        ..consent
    };
    assert_eq!(
        dispatcher.dispatch_approved(&f.ir, &verified, &prepared, &expired),
        Err(ProposalError::PolicyDenied)
    );
    assert_eq!(f.policy.lock().unwrap().audits, 0);
    let revoked = Authority {
        validations: AtomicUsize::new(0),
        allowed_checks: 1,
    };
    let revoked_after_authorize = ConnectorBatchConsent {
        authority: &revoked,
        ..consent
    };
    let denied = dispatcher
        .dispatch_approved(&f.ir, &verified, &prepared, &revoked_after_authorize)
        .unwrap();
    assert_eq!(denied.failure, Some((0, ProposalError::PolicyDenied)));
    assert_eq!(f.calls(), 0);

    let revoked_at_send = Authority {
        validations: AtomicUsize::new(0),
        allowed_checks: 2 + prepared.ordered_requests().len(),
    };
    let denied_at_send = ConnectorBatchConsent {
        authority: &revoked_at_send,
        ..consent
    };
    let denied = dispatcher
        .dispatch_approved(&f.ir, &verified, &prepared, &denied_at_send)
        .unwrap();
    assert!(matches!(
        denied.failure,
        Some((
            0,
            ProposalError::Connector(ConnectorFailure {
                code: ConnectorFailureCode::PermissionDenied,
                effect: ConnectorEffect::NotDispatched,
                ..
            })
        ))
    ));
    assert_eq!(f.calls(), 0);

    let result = dispatcher
        .dispatch_approved(&f.ir, &verified, &prepared, &consent)
        .unwrap();
    assert!(result.all_calls_returned, "{:?}", result.failure);
    assert_eq!(f.calls(), 2);
}
#[test]
fn ambiguous_mutation_send_keeps_prior_observation_and_never_sends_later_proposals() {
    let f = Fixture::new(true, "eof-second");
    let verified = f.verified(3);
    let batch = f.dispatch(&f.ir, &verified).unwrap();
    assert_eq!(batch.results.len(), 1);
    assert!(matches!(
        batch.failure,
        Some((
            1,
            ProposalError::Connector(ConnectorFailure {
                effect: ConnectorEffect::Unknown,
                ..
            })
        ))
    ));
    assert_eq!(f.calls(), 2);
}
