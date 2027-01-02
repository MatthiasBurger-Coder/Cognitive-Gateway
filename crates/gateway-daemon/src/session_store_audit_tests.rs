//! Opaque actual CG09 evaluation reaches real PG under an actual coordinator child.
use super::*;
use crate::native_policy_test_support as native_fixture;
use gateway_application::{connector_policy::*, connectors::*, policy_application::*};
use gateway_domain::*;
use native_fixture::NativePolicy;
use std::sync::Arc;
fn native(scope: ContextScopeId) -> NativePolicy {
    native_fixture::native(observed::goal(scope), OperatingMode::Hardening)
}
fn text(v: &str) -> NonEmptyText {
    NonEmptyText::new(v).unwrap()
}
struct Source<'a> {
    repo: &'a PostgresSessionStore,
    allocation: &'a SessionResourceAllocation,
    cp: &'a SessionCheckpoint,
    native: &'a NativePolicy,
    fault: &'a str,
}
impl Source<'_> {
    fn snapshot(&self, r: &ConnectorRequest) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        let n = PolicyApplication
            .step_input(
                &self.native.resolved,
                &self.native.context,
                &self.allocation.binding().step,
            )
            .unwrap();
        let mut authority = self.native.authority.clone();
        if self.fault == "finding" {
            authority.required_evidence.insert(
                r.capability.clone(),
                ["CANARY-PRIVATE-FINDING".into()].into(),
            );
        }
        if self.fault == "oversized" {
            authority.required_evidence.insert(
                r.capability.clone(),
                (0..257).map(|n| format!("evidence-{n}")).collect(),
            );
        }
        Ok(ConnectorPolicySnapshot {
            step: n.step,
            resolved: n.resolved,
            has_prerequisites: n.has_prerequisites,
            constraints: n.constraints,
            preconditions: n.preconditions,
            authority,
            facts: n.facts,
            operating_mode: n.operating_mode,
            execution_profile: n.execution_profile,
            process: n.process,
            consent_required: false,
            administrative_capabilities: Default::default(),
            policy: PolicyId::new("audit-native-policy").unwrap(),
            policy_revision: context_content_digest(self.native.goal.plan().digest().as_bytes()),
            consent_receipt: None,
            budget_reservation: text(if self.fault == "reservation" {
                "foreign-reservation"
            } else {
                self.allocation.reservation_id().as_str()
            }),
            deadline: UnixTimestamp::new((self.cp.lease_until_ms.unwrap() / 1000) as i64),
        })
    }
}
impl ConnectorPolicySource for Source<'_> {
    fn admit_target(&self, t: &ConnectorTarget) -> Result<(), ConnectorFailure> {
        if t.scope == *self.cp.goal.scope() && t.connector == text("fixture.observed") {
            Ok(())
        } else {
            Err(denied())
        }
    }
    fn authorize(
        &self,
        r: &ConnectorRequest,
        _: Option<&SourceId>,
    ) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        self.snapshot(r)
    }
    fn revalidate(
        &self,
        d: &ConnectorDispatch,
        _: Option<&SourceId>,
    ) -> Result<ConnectorPolicySnapshot, ConnectorFailure> {
        self.snapshot(&d.request)
    }
    fn record_decision(&self, e: &ConnectorPolicyEvaluation<'_>) -> Result<(), ConnectorFailure> {
        if self.fault == "stale" {
            let current = self
                .repo
                .load(&self.cp.owner, &self.cp.snapshot.session)
                .unwrap();
            let mut tx = append(&current);
            tx.next.snapshot.state = SessionState::Failed;
            tx.next.snapshot.dispatch_knowledge = DispatchKnowledge::Stopped;
            tx.next.lease_until_ms = None;
            self.repo.append(&self.cp.owner, tx).unwrap();
        }
        if self.fault == "expired" {
            self.repo
                .run(|j| {
                    let i = j.index(&self.cp.owner, &self.cp.snapshot.session)?;
                    j.sessions[i].checkpoint.lease_until_ms = Some(1);
                    Ok(())
                })
                .unwrap();
        }
        let mut actual = self.cp.owner.clone();
        if self.fault == "owner" {
            actual.project = ProjectId::new("foreign-project").unwrap()
        }
        self.repo
            .record_observation_policy_decision(&actual, self.allocation, e)
            .map_err(|_| denied())
    }
}
fn denied() -> ConnectorFailure {
    ConnectorFailure {
        code: ConnectorFailureCode::PermissionDenied,
        effect: ConnectorEffect::NotDispatched,
        correlation: text("audit-denied"),
    }
}
fn request(a: &SessionResourceAllocation, native: &NativePolicy) -> ConnectorRequest {
    ConnectorRequest {
        target: ConnectorTarget {
            connector: text("fixture.observed"),
            scope: a.binding().scope.clone(),
        },
        capability: native.capability.clone(),
        class: ConnectorOperationClass::Inspect,
        inventory_revision: context_content_digest(b"actual-fixture-inventory"),
        arguments: [(
            text("selector"),
            TypedValue::string("CANARY-PRIVATE-ARGUMENT").unwrap(),
        )]
        .into(),
        task: TaskId::new("actual-audit-task").unwrap(),
        step: a.binding().step.clone(),
        execution: text("actual-audit-execution"),
        correlation: text("actual-audit-call"),
    }
}
fn with_claim(
    id: &str,
    probe: impl Fn(
        &PostgresSessionStore,
        &SessionCheckpoint,
        &mut SessionPhaseResources,
        &NativePolicy,
    ) -> Result<(), SessionError>
    + 'static,
) -> Option<SessionCoordinator<PostgresSessionStore, GoalHost>> {
    let repo = repository()?;
    let policy = Arc::new(native(repo.store.scope().clone()));
    let callback_repo = reopen(repo.store.scope());
    let mut host = GoalHost::new(repo.store.scope().clone());
    host.goal = policy.goal.clone();
    host.now.set(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64,
    );
    host.probe = Some(Box::new(move |cp, resources| {
        probe(&callback_repo, cp, resources, &policy)
    }));
    let coordinator = SessionCoordinator::new(repo, host);
    let first = coordinator
        .execute(
            &owner(),
            SessionCommand::Start {
                command: CommandId::new(id).unwrap(),
                intent: coordinator.host.goal.intent().clone(),
                execution: RequestedExecution {
                    mode: OperatingMode::Hardening,
                    profile: ExecutionProfile::FullPath,
                },
            },
        )
        .unwrap();
    assert!(
        coordinator
            .execute(
                &owner(),
                SessionCommand::Continue {
                    at: Mutation {
                        session: first.session,
                        command: CommandId::new(format!("continue-{id}")).unwrap(),
                        expected_revision: first.revision
                    }
                }
            )
            .is_err()
    );
    Some(coordinator)
}
#[test]
fn postgres_real_cg09_audits_are_immutable_redacted_and_do_not_invalidate_active_claim() {
    let Some(coordinator) = with_claim("audit-native", |repo, cp, resources, native| {
        let allocation = resources.allocate(amounts())?;
        let before = repo.load(&cp.owner, &cp.snapshot.session)?;
        let r = request(&allocation, native);
        let source = native.goal.observations()[0].source();
        let adapter = Cg09ConnectorAdmission::new(Source {
            repo,
            allocation: &allocation,
            cp,
            native,
            fault: "none",
        });
        let dispatch = adapter.authorize(&r, Some(source)).unwrap();
        adapter.revalidate(&dispatch, Some(source)).unwrap();
        let mut stale = dispatch.clone();
        stale.policy_revision = context_content_digest(b"stale-policy");
        assert!(adapter.revalidate(&stale, Some(source)).is_err());
        assert_eq!(repo.load(&cp.owner, &cp.snapshot.session)?, before);
        let denied = Cg09ConnectorAdmission::new(Source {
            repo,
            allocation: &allocation,
            cp,
            native,
            fault: "finding",
        });
        assert!(denied.authorize(&r, Some(source)).is_err());
        assert_eq!(repo.load(&cp.owner, &cp.snapshot.session)?, before);
        repo.run(|j| {
            // Recompute the outer content reference to exercise the journal joins
            // independently of the byte-integrity check. Never write these copies.
            for field in [
                "ordinal",
                "contract",
                "claim_revision",
                "fence",
                "encoding",
                "reference",
            ] {
                let mut copy = serde_json::to_value(&*j).unwrap();
                let entry = &mut copy["observation_policy_audits"][0];
                let bytes: Vec<u8> = serde_json::from_value(entry["bytes"].clone()).unwrap();
                let mut body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                body[field] = match field {
                    "ordinal" => serde_json::json!(0),
                    "contract" => serde_json::json!("cg.connector-effect-policy-audit"),
                    "claim_revision" => serde_json::json!(body[field].as_u64().unwrap() + 1),
                    _ => serde_json::json!(u64::MAX),
                };
                let bytes = if field == "encoding" {
                    b"{".to_vec()
                } else {
                    serde_json::to_vec(&body).unwrap()
                };
                let hash = context_content_digest(&bytes);
                let reference =
                    content_reference(&format!("observation-policy-{}", hash.as_str()), &bytes)?;
                entry["bytes"] = serde_json::json!(bytes);
                if field != "reference" {
                    entry["reference"] = serde_json::json!(reference);
                }
                let journal: Journal = serde_json::from_value(copy).unwrap();
                assert_eq!(
                    observation_audit::validate(&journal, repo.store.scope()),
                    Err(SessionError::StorageUnavailable),
                    "{field}"
                );
            }
            let audits = serde_json::to_value(&j.observation_policy_audits).unwrap();
            assert_eq!(audits.as_array().unwrap().len(), 4);
            // Repeat one real, validated audit in memory for controlled clock and page boundaries.
            // Use the same newest-first slice traversal as retained_activity.
            let records: Vec<_> = (0..51)
                .map(|_| serde_json::from_value(audits[0].clone()).unwrap())
                .collect();
            let raw: Vec<u8> = serde_json::from_value(audits[0]["bytes"].clone()).unwrap();
            let at = serde_json::from_slice::<serde_json::Value>(&raw).unwrap()["recorded_at_ms"]
                .as_u64()
                .unwrap();
            let project = |count: usize, now, filter| {
                observation_audit::project_activity(
                    records[..count].iter().rev(),
                    &cp.owner,
                    &cp.snapshot.session,
                    3600,
                    filter,
                    now,
                )
            };
            let full = project(50, at + 3600000, Some(true))?;
            assert_eq!(full.events.len(), 50);
            assert!(!full.partial);
            let truncated = project(51, at, None)?;
            assert_eq!(truncated.events.len(), 50);
            assert!(truncated.partial);
            assert!(!project(51, at, Some(false))?.partial);
            assert!(project(1, at + 3601000, None)?.events.is_empty());
            assert!(project(1, at - 1, None).is_err());
            // Neither a different owner nor a different session may see the record.
            let mut foreign = cp.owner.clone();
            foreign.client_owner = ClientOwnerId::new("other").unwrap();
            let other_session = SessionId::new("other-session").unwrap();
            for (owner, session) in [
                (&foreign, &cp.snapshot.session),
                (&cp.owner, &other_session),
            ] {
                let page = observation_audit::project_activity(
                    records[..1].iter().rev(),
                    owner,
                    session,
                    3600,
                    None,
                    at,
                )?;
                assert!(page.events.is_empty());
                assert!(!page.partial);
            }
            // Exercise the projection only. Never persist or validate these altered copies.
            let mut body: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            let project_copy = |body: &serde_json::Value| {
                let mut copy = audits[0].clone();
                copy["bytes"] = serde_json::json!(serde_json::to_vec(body).unwrap());
                let record = serde_json::from_value(copy).unwrap();
                observation_audit::project_activity(
                    std::slice::from_ref(&record).iter().rev(),
                    &cp.owner,
                    &cp.snapshot.session,
                    3600,
                    None,
                    at,
                )
            };
            body["contract"] = serde_json::json!("cg.connector-effect-policy-audit");
            let effect = project_copy(&body)?;
            assert_eq!(effect.events.len(), 1);
            let event = serde_json::to_value(&effect.events[0]).unwrap();
            assert_eq!(event["operation"], "effect");
            assert_eq!(event["decision"], "allowed");
            body["outcome"] = serde_json::json!({"kind":"ALLOWED","unexpected":true});
            assert!(matches!(
                project_copy(&body),
                Err(SessionError::StorageUnavailable)
            ));
            let bytes = audits
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|a| {
                    a["bytes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|n| n.as_u64().unwrap() as u8)
                })
                .collect::<Vec<_>>();
            let text = String::from_utf8(bytes).unwrap();
            assert!(!text.contains("CANARY-PRIVATE-ARGUMENT"));
            assert!(!text.contains("CANARY-PRIVATE-FINDING"));
            assert!(!text.contains("CANARY"));
            assert!(text.contains("PRE_EFFECT"));
            assert!(!text.contains("EvidenceMissing"));
            assert!(text.contains("EVIDENCE_MISSING"));
            Ok(())
        })?;
        Ok(())
    }) else {
        return;
    };
    let reader = reopen(coordinator.repository.store.scope());
    reader
        .run(|j| {
            assert_eq!(j.observation_policy_audits.len(), 4);
            Ok(())
        })
        .unwrap();
    let id = reader
        .read(|j| Ok(j.sessions[0].checkpoint.snapshot.session.clone()))
        .unwrap();
    activity::check(&reader, &id);
    let failed = coordinator.recover(&owner(), &id).unwrap();
    assert_eq!(failed.state, SessionState::Failed);
    assert_eq!(reader.archive_terminal().unwrap(), 1);
    assert_eq!(reader.archive_terminal().unwrap(), 0);
    let fresh = reopen(reader.store.scope());
    activity::check(&fresh, &id);
    assert_eq!(
        fresh.load(&owner(), &id).unwrap().checkpoint.snapshot,
        failed
    );
    fresh
        .read(|j| {
            assert!(j.observation_policy_audits.is_empty());
            assert_eq!(j.audit_high_water(), 4);
            Ok(())
        })
        .unwrap();
    fresh
        .store
        .inspect("task-archive-v2-1", |row| {
            let batch: Journal = serde_json::from_str(row.unwrap().0).unwrap();
            assert_eq!(batch.observation_policy_audits.len(), 4);
            batch.validate(fresh.store.scope(), &fresh.consent_authority)
        })
        .unwrap();
}
#[test]
fn postgres_audit_rejects_foreign_owner_stale_claim_expiry_budget_and_oversized_report() {
    for fault in [
        "owner",
        "stale",
        "expired",
        "reservation",
        "step",
        "oversized",
        "arguments",
    ] {
        let fault = fault.to_owned();
        let id = format!("audit-{}", fault);
        let Some(coordinator) = with_claim(&id, move |repo, cp, resources, native| {
            let allocation = resources.allocate(amounts())?;
            let mut r = request(&allocation, native);
            if fault == "arguments" {
                r.arguments = (0..257)
                    .map(|i| (text(&format!("field{i}")), TypedValue::Boolean(true)))
                    .collect();
            }
            if fault == "step" {
                r.step = PlanStepId::new("foreign-step").unwrap()
            }
            let adapter = Cg09ConnectorAdmission::new(Source {
                repo,
                allocation: &allocation,
                cp,
                native,
                fault: &fault,
            });
            assert!(
                adapter
                    .authorize(&r, Some(native.goal.observations()[0].source()))
                    .is_err(),
                "{fault}"
            );
            repo.run(|j| {
                assert!(j.observation_policy_audits.is_empty(), "{fault}");
                Ok(())
            })?;
            Ok(())
        }) else {
            return;
        };
        assert!(
            coordinator
                .repository
                .run(|j| Ok(j.observation_policy_audits.is_empty()))
                .unwrap()
        );
    }
}
#[test]
fn empty_audit_collection_preserves_legacy_journal_wire() {
    let wire = serde_json::to_value(Journal::initial()).unwrap();
    assert!(wire.get("observation_policy_audits").is_none());
    let decoded: Journal = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), wire);
}

mod activity {
    use super::{
        CapabilityClass, CapabilityDefinition, CapabilityId, ClientOwnerId, CurrentAuthorityPort,
        ExecutionProfile, OperatingMode, OwnerBinding, PlanStepId, PolicyDefinition, PolicyId,
        PostgresSessionStore, RecordRef, RequestedExecution, ResolvedStepPolicyInput, Revision,
        SessionError, SessionId, SessionJournalPort, owner,
    };
    use crate::operator::{self, Failure, activity as api};
    use gateway_policy::{Approval, PolicyAuthority, ProcessReadiness, StepFacts};
    use serde_json::json;
    use std::{cell::Cell, collections::BTreeMap};

    struct Access<'a> {
        store: &'a PostgresSessionStore,
        revision: Revision,
        authenticated: OwnerBinding,
        capability: &'static str,
        disclosed: bool,
        audit_available: bool,
        audited: Cell<Option<Result<(), Failure>>>,
    }

    impl CurrentAuthorityPort for Access<'_> {
        fn admit(
            &self,
            _: &OwnerBinding,
            _: RequestedExecution,
        ) -> Result<RecordRef, SessionError> {
            panic!("activity reads cannot start sessions")
        }
        fn disclose(&self, owner: &OwnerBinding, _: &SessionId) -> Result<(), SessionError> {
            assert_eq!(owner, &self.authenticated);
            self.disclosed
                .then_some(())
                .ok_or(SessionError::AuthorityDenied)
        }
    }

    impl api::Authority for Access<'_> {
        fn authenticate_owner(&self, cookie: &str) -> Result<OwnerBinding, Failure> {
            assert_eq!(cookie, "fixture");
            Ok(self.authenticated.clone())
        }
        fn authorize_activity_read(
            &self,
            owner: &OwnerBinding,
            target: &api::Target,
        ) -> Result<api::Binding<'_>, Failure> {
            let id = CapabilityId::new(self.capability).unwrap();
            let authority = PolicyAuthority {
                capabilities: BTreeMap::from([(
                    id.clone(),
                    CapabilityDefinition::new(id.clone(), CapabilityClass::Inspect),
                )]),
                policies: vec![
                    PolicyDefinition::new(
                        PolicyId::new("fixture").unwrap(),
                        "Fixture",
                        [id.clone()],
                    )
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

            Ok(api::Binding {
                store: self.store,
                revision: self.revision,
                owner: owner.clone(),
                target: target.clone(),
                authority,
                step,
            })
        }
        fn audit_activity_read(
            &self,
            _: Option<&OwnerBinding>,
            _: Option<&api::Target>,
            outcome: Result<(), Failure>,
        ) -> Result<(), Failure> {
            self.audited.set(Some(outcome));
            self.audit_available
                .then_some(())
                .ok_or(Failure::Unavailable)
        }
    }

    impl Access<'_> {
        fn get(&self, path: &str, expected_revision: Option<&str>) -> operator::Response {
            self.audited.set(None);
            let result = api::handle(
                9443,
                self,
                operator::Request {
                    method: "GET",
                    host: "127.0.0.1:9443",
                    origin: None,
                    operator_header: Some("1"),
                    session_cookie: Some("fixture"),
                    raw_target: path,
                    expected_revision,
                },
            );
            assert!(self.audited.get().is_some());
            if result.status != 200 {
                assert_eq!(result.body.as_object().unwrap().len(), 1);
                assert!(result.body["code"].is_string());
            }
            result
        }
    }

    pub(super) fn check(store: &PostgresSessionStore, id: &SessionId) {
        let before = store.load(&owner(), id).unwrap();
        let revision = before.checkpoint.snapshot.revision;
        assert!(matches!(
            store.retained_activity(store.store.scope(), &owner(), id, revision, 3599, None),
            Err(SessionError::InvalidInput)
        ));
        let mut access = Access {
            store,
            revision,
            authenticated: owner(),
            capability: api::ACTIVITY_READ,
            disclosed: true,
            audit_available: true,
            audited: Cell::new(None),
        };
        let scope = store.store.scope().as_str();
        let path = format!(
            "/operator/v1/scopes/{scope}/sessions/{}/activity/1h/all",
            id.as_str()
        );
        let reply = access.get(&path, Some(&revision.value().to_string()));
        assert_eq!(reply.status, 200);
        assert_eq!(access.audited.get(), Some(Ok(())));
        let body = reply.body;
        assert_eq!(body.as_object().unwrap().len(), 6);
        assert_eq!(body["source"], "session_policy_audit");
        assert_eq!(body["revision"], revision.value().to_string());
        assert_eq!(body["partial"], false);
        let observed = body["observed_at"].as_u64().unwrap();
        assert_eq!(body["expires_at"], observed + 15);
        let events = body["events"].as_array().unwrap();
        assert_eq!(events.len(), 4);
        for (event, (stage, decision)) in events.iter().zip([
            ("authorize", "denied"),
            ("pre_effect", "denied"),
            ("pre_effect", "allowed"),
            ("authorize", "allowed"),
        ]) {
            let at = event["recorded_at_ms"].as_u64().unwrap();
            assert!(((observed - 3600) * 1000..=observed * 1000 + 999).contains(&at));
            assert!(
                event["revision"].as_str().unwrap().parse::<u64>().unwrap() <= revision.value()
            );
            assert_eq!(
                *event,
                json!({"revision":event["revision"],"recorded_at_ms":at,"operation":"observation","stage":stage,"decision":decision})
            );
        }
        for (status, slice) in [("allowed", &events[2..]), ("denied", &events[..2])] {
            let filtered = access.get(&path.replace("/all", &format!("/{status}")), None);
            assert_eq!(filtered.body["events"], json!(slice));
        }
        assert_eq!(access.get(&path, Some("0")).status, 409);
        access.revision = revision.next().unwrap();
        assert_eq!(access.get(&path, None).status, 409);
        access.revision = revision;
        assert_eq!(
            access.get(&path.replace(scope, "foreign"), None).status,
            403
        );
        assert_eq!(
            access
                .get(&path.replace(id.as_str(), "missing"), None)
                .status,
            403
        );
        access.authenticated.client_owner = ClientOwnerId::new("other").unwrap();
        assert_eq!(access.get(&path, None).status, 403);
        access.authenticated = owner();
        access.capability = operator::HEALTH_READ;
        assert_eq!(access.get(&path, None).status, 403);
        access.capability = api::ACTIVITY_READ;
        access.disclosed = false;
        assert_eq!(access.get(&path, None).status, 403);
        assert_eq!(access.audited.get(), Some(Err(Failure::Denied)));
        access.disclosed = true;
        access.audit_available = false;
        assert_eq!(access.get(&path, None).status, 503);
        assert_eq!(store.load(&owner(), id).unwrap(), before);
    }
}
