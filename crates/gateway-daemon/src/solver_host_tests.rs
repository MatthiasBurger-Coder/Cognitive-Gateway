use super::{checkpoint, repository};
use crate::{
    native_policy_test_support::{composition, support},
    session_store::solver::Work,
    solver_profiles::{self, Limits, Operation, Origin, host::*},
};
use gateway_application::{
    cognitive_routing::*,
    context_application::*,
    invocation_qualification::solver::{Observation, Reason},
    model_invocation::PreparedModelInvocation,
    model_routing::{
        solver::{Mode, Schema, Selection},
        *,
    },
    sessions::*,
};
use gateway_domain::{PlanStepId, ReferenceId, cognitive_routing::*, context_content_digest};
use std::cell::Cell;

#[allow(dead_code)]
#[path = "../../gateway-application/tests/support/context_fixture.rs"]
mod context_fixture;
use crate::solver_profiles::host::{observations as solver_fixture, routes as fixtures};

struct Handler(context_fixture::Fixture, Cell<usize>);
impl Runtime for Handler {
    fn observe(&self, _: &RouteCandidate) -> Result<Observation, Reason> {
        panic!("unexpected model probe")
    }
    fn now_seconds(&self) -> u64 {
        0
    }
    fn registered(&self, c: &RouteCandidate) -> bool {
        c.id == "built-in"
    }
    fn authorize(
        &self,
        c: &RouteCandidate,
        ticket: &crate::session_store::solver::Ticket,
    ) -> Result<(), SessionError> {
        assert_eq!(c.id, "built-in");
        assert!(ticket.deadline_ms > 0);
        assert_eq!(ticket.ordinal(), 1);
        Ok(())
    }
}
impl InvocationRouteRuntime for Handler {
    fn prepare(
        &self,
        _: &CognitiveRouteRequest,
        _: &RouteCandidate,
    ) -> Result<CompiledStep, ContextApplicationError> {
        self.0.compile()
    }
    fn attempt(
        &self,
        h: RouteHandoff<'_>,
        p: Option<&PreparedModelInvocation>,
    ) -> RouteAttemptReport {
        assert!(p.is_none());
        self.1.set(self.1.get() + 1);
        RouteAttemptReport {
            model: None,
            outcome: RouteAttemptOutcome::Success,
            output_reference: Some(ReferenceId::new("local-output").unwrap()),
            cost_unit: h.request.cost_unit.clone(),
            cost: 0,
            latency_ms: 0,
        }
    }
}
#[test]
fn solver_host_uses_one_fenced_handler_and_no_preview_effect() {
    let Some(store) = repository() else { return };
    let session = store
        .create(&CommandId::new("host").unwrap(), checkpoint(&store, "host"))
        .unwrap();
    let step = PlanStepId::new("step").unwrap();
    let base = context_content_digest(b"change");
    let runtime = Handler(context_fixture::Fixture::new(), Cell::new(0));
    let limits = Limits {
        origin: Origin::Pi,
        candidates: Default::default(),
        allow_external: false,
        attempts: 1,
        spend_micros: 0,
        timeout_seconds: 30,
    };
    let work = || Work {
        session: &session,
        step: &step,
        base: &base,
    };
    let run = |preview| {
        let mut r = fixtures::request();
        r.output_contract = runtime.0.compile().unwrap().output_contract().clone();
        r.deterministic_sufficient = true;
        let mut s = fixtures::snapshot();
        let mut c = fixtures::candidate("built-in", CognitiveRoute::Deterministic);
        c.cost = 0;
        c.output_contracts = vec![r.output_contract.clone()];
        s.routes.candidates.push(c);
        SessionHost {
            worktree: context_content_digest(b"fixture"),
            trace_expires_ms: 0,
            store: &store,
            work: work(),
            limits: &limits,
            registry: None,
            runtime: &runtime,
        }
        .route(
            r,
            s,
            Selection {
                schema: Schema::V1,
                mode: Mode::Auto,
                preview,
            },
        )
    };
    assert!(run(true).unwrap().is_none());
    let mut profile = solver_profiles::template(store.solver_store().scope().as_str());
    profile["enabled"] = true.into();
    profile["candidates"][0]["binding"] = serde_json::json!({
        "kind":"local","family":"qwen3","variant":"1.7b","quantization":"q4_k_m",
        "runtime":"ollama","artifact_sha256":"a".repeat(64),"memory_mib":2048
    });
    let raw = serde_json::to_vec(&profile).unwrap();
    assert!(
        solver_profiles::manage(store.solver_store(), Operation::Activate(&raw))
            .unwrap()
            .accepted
    );
    let decision = run(true).unwrap().unwrap();
    let command = serde_json::json!({"schema_version":"2.0","scope":{"workspace_id":"w","project_id":"p","binding_id":"b"},"operation":"session.continue","correlation":{"request_id":"r"},"execution":{"operating_mode":"DEVELOPMENT","execution_profile":"FULL_PATH"},"input":{"session_id":"host","command_id":"next","expected_revision":1,"solver_selection":decision.selection}});
    let cp = &session.checkpoint;
    let reply = boundary::response_with_solver(&command, cp.snapshot.clone(), cp, Some(&decision));
    assert_eq!(reply["result"]["solver"]["selected"], "built-in", "{reply}");
    assert_eq!(reply["result"]["solver"]["attempts"], serde_json::json!([]));
    let preview = decision.projection();
    assert_eq!(preview["selected"], "built-in");
    assert!(store.solver_history(&work()).unwrap().is_none());
    let actual = run(false).unwrap().unwrap();
    let mut execute = command.clone();
    execute["input"]["solver_selection"]["preview"] = false.into();
    let reply = boundary::response_with_solver(&execute, cp.snapshot.clone(), cp, Some(&actual));
    let attempts = &reply["result"]["solver"]["attempts"];
    assert_eq!(attempts[0]["candidate"], "built-in", "{reply}");
    assert!(attempts[0]["observed"].is_null());
    let mismatch = boundary::response_with_solver(&command, cp.snapshot.clone(), cp, Some(&actual));
    assert_eq!(mismatch["status"], "error");
    let actual = actual.projection();
    assert_eq!(actual["routing"], "SUCCESS");
    assert!(matches!(
        run(false),
        Err(Error::Session(SessionError::Duplicate))
    ));
    assert_eq!(runtime.1.get(), 1);
    assert_eq!(
        store
            .solver_history(&work())
            .unwrap()
            .unwrap()
            .attempts
            .len(),
        1
    );
}

#[cfg(target_os = "linux")]
#[test]
fn solver_patch_rejects_escape_symlink_stale_source_and_duplicate() {
    patch_case(false, false);
    patch_case(true, false);
    patch_case(false, true);
}
#[cfg(target_os = "linux")]
fn patch_case(revoke: bool, race: bool) {
    use crate::{
        development::Checkout,
        session_store::solver::{Budget, Effect, Outcome, Reservation},
        solver_profiles::patch::*,
    };
    use gateway_domain::ContentDigest;
    use std::{fs, os::unix::fs::symlink};
    struct Grant(Cell<bool>);
    impl ReleaseAuthority for Grant {
        fn validate(&self, _: &Work<'_>, _: &ContentDigest) -> Result<(), SessionError> {
            if self.0.get() {
                Ok(())
            } else {
                Err(SessionError::AuthorityDenied)
            }
        }
    }
    let Some(store) = repository() else { return };
    let root = std::env::temp_dir().join(store.solver_store().scope().as_str());
    fs::create_dir(&root).unwrap();
    let checkout = Checkout {
        root: root.clone(),
        git: "/usr/bin/git".into(),
    };
    checkout.read(&["init", "-q"]).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    let path = root.join("src/code.rs");
    fs::write(&path, "old").unwrap();
    checkout.read(&["add", "--", "src/code.rs"]).unwrap();
    checkout
        .read(&[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "fixture",
        ])
        .unwrap();
    let base = String::from_utf8(checkout.read(&["rev-parse", "HEAD"]).unwrap())
        .unwrap()
        .trim()
        .to_owned();
    let session = store
        .create(&CommandId::new("edit").unwrap(), checkpoint(&store, "edit"))
        .unwrap();
    let step = PlanStepId::new("step").unwrap();
    let revision = context_content_digest(base.as_bytes());
    let work = Work {
        session: &session,
        step: &step,
        base: &revision,
    };
    let request = context_content_digest(b"frozen");
    let before = context_content_digest(b"old");
    let after = context_content_digest(b"new");
    for path in [
        "../escape",
        "/absolute",
        "sub/./file",
        "sub//file",
        ".git/config",
        "dir\\file",
    ] {
        assert!(
            Challenge::new(
                &work,
                base.clone(),
                1,
                &request,
                [(path.into(), before.clone())].into()
            )
            .is_err()
        );
    }
    let challenge = Challenge::new(
        &work,
        base.clone(),
        1,
        &request,
        [("src/code.rs".into(), before.clone())].into(),
    )
    .unwrap();
    let mut json = serde_json::json!({"schema":"patch/v1","binding":challenge.binding,"base":base,
        "edits":[{"path":"src/code.rs","before":before,"after":after,"content":"new"}]});
    let raw = serde_json::to_vec(&json).unwrap();
    let patch = challenge.parse(&raw).unwrap();
    assert!(matches!(
        challenge.parse(&vec![0; 262145]),
        Err(SessionError::LimitExceeded)
    ));
    let mut wrong_base = json.clone();
    wrong_base["base"] = "0".repeat(40).into();
    assert!(matches!(
        challenge.parse(&serde_json::to_vec(&wrong_base).unwrap()),
        Err(SessionError::InvalidInput)
    ));
    json["edits"][0]["content"] = "unbound".into();
    assert!(
        challenge
            .parse(&serde_json::to_vec(&json).unwrap())
            .is_err()
    );
    let grant = Grant(Cell::new(false));
    let mut profile = solver_profiles::template(store.solver_store().scope().as_str());
    profile["enabled"] = true.into();
    profile["candidates"][0]["id"] = "local-a".into();
    profile["candidates"][0]["binding"] = serde_json::json!({
        "kind":"local","family":"qwen3","variant":"1.7b","quantization":"q4",
        "runtime":"adapter","artifact_sha256":"a".repeat(64),"memory_mib":2048
    });
    let bytes = serde_json::to_vec(&profile).unwrap();
    let active =
        solver_profiles::manage(store.solver_store(), Operation::Activate(&bytes)).unwrap();
    assert!(active.accepted);
    let ticket = store
        .reserve_solver(
            &work,
            Reservation {
                trace: Some(crate::session_store::solver::Trace {
                    client: gateway_application::observation::Client::Pi,
                    worktree: context_content_digest(root.to_str().unwrap().as_bytes()),
                    decision: context_content_digest(b"decision"),
                    profile: ContentDigest::new(active.result["digest"].as_str().unwrap()).unwrap(),
                    qualification: Some(context_content_digest(b"fixture")),
                    expires_ms: 0,
                }),
                candidate: "local-a",
                cost: 0,
                latency_ms: 100,
                request,
                budget: Budget {
                    attempts: 1,
                    cost: 0,
                    unit: "microcredits".into(),
                    latency_ms: 30000,
                },
            },
        )
        .unwrap();
    let report = RouteAttemptReport {
        model: fixtures::candidate("local-a", CognitiveRoute::LocalSlm).model,
        outcome: RouteAttemptOutcome::Success,
        output_reference: Some(ReferenceId::new(patch.digest().as_str()).unwrap()),
        cost_unit: "microcredits".into(),
        cost: 0,
        latency_ms: 10,
    };
    store
        .record_solver(
            ticket,
            Outcome::Proposal,
            context_content_digest(&serde_json::to_vec(&report).unwrap()),
        )
        .unwrap();
    if race {
        let binding = store
            .run(|j| Ok(j.sessions[0].solver_ledgers.take()))
            .unwrap();
        assert_eq!(
            store.claim_patch(&work, &patch.digest()),
            Err(SessionError::OutcomeUnknown)
        );
        store
            .run(|j| {
                j.sessions[0].solver_ledgers = Some([("step".into(), "unrelated".into())].into());
                Ok(())
            })
            .unwrap();
        assert_eq!(
            store.claim_patch(&work, &patch.digest()),
            Err(SessionError::StaleRevision)
        );
        store
            .run(|j| {
                j.sessions[0].solver_ledgers = binding;
                Ok(())
            })
            .unwrap();
        let peer = super::reconnect(&store);
        let barrier = std::sync::Barrier::new(2);
        let digest = patch.digest();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                store.claim_patch(&work, &digest)
            });
            barrier.wait();
            let second = peer.claim_patch(&work, &digest);
            assert!(matches!(
                (first.join().unwrap(), second),
                (Ok(()), Err(SessionError::OutcomeUnknown))
                    | (Err(SessionError::OutcomeUnknown), Ok(()))
            ));
        });
        assert_eq!(fs::read(&path).unwrap(), b"old");
        fs::remove_dir_all(&root).unwrap();
        return;
    }
    let release = Release {
        work,
        store: &store,
        checkout: &checkout,
        authority: &grant,
        allowed: challenge.allowed,
    };
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::AuthorityDenied
    );
    grant.0.set(true);
    if revoke {
        solver_profiles::manage(store.solver_store(), Operation::Revoke(1)).unwrap();
        assert_eq!(
            release.apply(&raw, &report).unwrap_err(),
            SessionError::AuthorityDenied
        );
        assert_eq!(fs::read(&path).unwrap(), b"old");
        fs::remove_dir_all(&root).unwrap();
        return;
    }
    let mut forged = report.clone();
    forged.latency_ms += 1;
    assert_eq!(
        release.apply(&raw, &forged).unwrap_err(),
        SessionError::AuthorityDenied
    );
    json["edits"][0]["after"] = serde_json::json!(context_content_digest(b"unbound"));
    assert_eq!(
        release
            .apply(&serde_json::to_vec(&json).unwrap(), &report)
            .unwrap_err(),
        SessionError::InvalidInput
    );
    let alias = root.join("alias");
    fs::hard_link(&path, &alias).unwrap();
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::StaleRevision
    );
    assert_eq!(fs::read(&alias).unwrap(), b"old");
    fs::remove_file(alias).unwrap();
    let real = root.join("real");
    fs::rename(root.join("src"), &real).unwrap();
    symlink(&real, root.join("src")).unwrap();
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::StaleRevision
    );
    assert_eq!(fs::read(real.join("code.rs")).unwrap(), b"old");
    fs::remove_file(root.join("src")).unwrap();
    fs::rename(real, root.join("src")).unwrap();
    fs::write(&path, vec![b'x'; 262145]).unwrap();
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::StaleRevision
    );
    assert_eq!(fs::metadata(&path).unwrap().len(), 262145);
    fs::write(&path, "other").unwrap();
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::StaleRevision
    );
    let sibling = root.join("sibling");
    fs::write(&sibling, "old").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&sibling, &path).unwrap();
    assert!(release.apply(&raw, &report).is_err());
    assert_eq!(fs::read(&sibling).unwrap(), b"old");
    fs::remove_file(&path).unwrap();
    fs::write(&path, "old").unwrap();
    let result = release.apply(&raw, &report).unwrap();
    assert_eq!(result.paths["src/code.rs"], after);
    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert_eq!(
        store.solver_history(&release.work).unwrap().unwrap().effect,
        Some(Effect::ReadBack(patch.digest(), result.observation))
    );
    fs::write(&path, "old").unwrap();
    assert_eq!(
        release.apply(&raw, &report).unwrap_err(),
        SessionError::Duplicate
    );
    assert_eq!(fs::read(&path).unwrap(), b"old");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn solver_host_rechecks_admission_and_limits_fallback_to_distinct_models() {
    use crate::session_store::solver::Outcome;
    use gateway_application::invocation_qualification::solver::{Identity, Registry, Runner};
    use gateway_application::model_routing::solver::SafeFailure;
    use gateway_domain::{ContentDigest, NonEmptyText};
    use solver_fixture::{identity, observation, qualify_test};

    struct Models {
        fixture: context_fixture::Fixture,
        ids: [Identity; 2],
        calls: Cell<u8>,
        failure: SafeFailure,
        deny: bool,
    }
    impl Runtime for Models {
        fn now_seconds(&self) -> u64 {
            101
        }
        fn observe(&self, c: &RouteCandidate) -> Result<Observation, Reason> {
            Ok(observation(
                self.ids
                    .iter()
                    .find(|i| i.candidate.as_str() == c.id)
                    .unwrap(),
            ))
        }
        fn registered(&self, _: &RouteCandidate) -> bool {
            false
        }
        fn authorize(
            &self,
            _: &RouteCandidate,
            ticket: &crate::session_store::solver::Ticket,
        ) -> Result<(), SessionError> {
            assert_eq!(ticket.ordinal(), self.calls.get() + 1);
            if self.deny {
                Err(SessionError::AuthorityDenied)
            } else {
                Ok(())
            }
        }
    }
    impl InvocationRouteRuntime for Models {
        fn prepare(
            &self,
            _: &CognitiveRouteRequest,
            _: &RouteCandidate,
        ) -> Result<CompiledStep, ContextApplicationError> {
            self.fixture.compile()
        }
        fn solver_failure(&self, _: &RouteAttemptReport) -> Option<SafeFailure> {
            Some(self.failure)
        }
        fn allow_fallback(&self, _: &RouteAttemptReport) -> bool {
            true
        }
        fn attempt(
            &self,
            h: RouteHandoff<'_>,
            model: Option<&PreparedModelInvocation>,
        ) -> RouteAttemptReport {
            assert!(model.is_some());
            self.calls.set(self.calls.get() + 1);
            let accepted = h.candidate.id == "local-b";
            RouteAttemptReport {
                model: h.candidate.model.clone(),
                cost_unit: h.request.cost_unit.clone(),
                cost: 0,
                latency_ms: 1,
                output_reference: accepted.then(|| ReferenceId::new("proposal").unwrap()),
                outcome: if accepted {
                    RouteAttemptOutcome::Success
                } else if self.failure == SafeFailure::OutOfMemory {
                    RouteAttemptOutcome::ModelFailure
                } else {
                    RouteAttemptOutcome::InvalidOutput
                },
            }
        }
    }
    let Some(store) = repository() else { return };
    let scope = store.solver_store().scope();
    let mut profile = solver_profiles::template(scope.as_str());
    profile["enabled"] = true.into();
    profile["fallback"] = true.into();
    profile["attempts"] = 2.into();
    let names = ["local-a", "local-b"];
    profile["candidates"]=names.map(|name|serde_json::json!({
        "id":name,"context_tokens":10240,"binding":{"kind":"local","family":"qwen3","variant":"1.7b","runtime":"adapter","quantization":"q4","memory_mib":2048,"artifact_sha256":"a".repeat(64)}
    })).into();
    let saved = solver_profiles::manage(
        store.solver_store(),
        Operation::Activate(&serde_json::to_vec(&profile).unwrap()),
    )
    .unwrap();
    assert!(saved.accepted);
    let digest = ContentDigest::new(saved.result["digest"].as_str().unwrap()).unwrap();
    let ids = names.map(|name| {
        let mut i = identity();
        i.candidate = ReferenceId::new(name).unwrap();
        i.profile = digest.clone();
        let p = &mut i.provenance;
        p.model = fixtures::contracts::pin("model");
        p.runtime = fixtures::contracts::pin("adapter");
        p.quantization = NonEmptyText::new("q4").unwrap();
        for r in [
            &mut p.model,
            &mut p.runtime,
            &mut p.tokenizer,
            &mut p.renderer,
            &mut p.dataset,
        ] {
            r.scope = scope.clone();
        }
        i.runner = Runner::Local {
            artifact: p.model.digest.clone(),
            variant: ReferenceId::new("1.7b").unwrap(),
        };
        i
    });
    let limits = Limits {
        origin: Origin::Codex,
        candidates: names.map(str::to_owned).into(),
        allow_external: false,
        attempts: 2,
        spend_micros: 0,
        timeout_seconds: 10,
    };
    let step = PlanStepId::new("step").unwrap();
    let base = context_content_digest(b"base");
    for id in ["oom", "invalid", "manual", "deny"] {
        let session = store
            .create(&CommandId::new(id).unwrap(), checkpoint(&store, id))
            .unwrap();
        let work = || Work {
            session: &session,
            step: &step,
            base: &base,
        };
        let runtime = Models {
            fixture: context_fixture::Fixture::new(),
            ids: ids.clone(),
            calls: Cell::new(0),
            failure: if id == "oom" {
                SafeFailure::OutOfMemory
            } else {
                SafeFailure::InvalidProposal
            },
            deny: id == "deny",
        };
        let mut registry =
            Registry::publish(scope, &digest, ids.each_ref().map(qualify_test)).unwrap();
        let mut request = fixtures::request();
        request.max_latency_ms = 10000;
        request.output_contract = runtime.fixture.compile().unwrap().output_contract().clone();
        let mut snapshot = fixtures::snapshot();
        for route in &mut snapshot.routes.candidates {
            route.cost = 0;
            route.output_contracts = vec![request.output_contract.clone()];
        }
        let mut run = |preview| {
            SessionHost {
                worktree: base.clone(),
                trace_expires_ms: 0,
                store: &store,
                work: work(),
                limits: &limits,
                registry: Some(&mut registry),
                runtime: &runtime,
            }
            .route(
                request.clone(),
                snapshot.clone(),
                Selection {
                    schema: Schema::V1,
                    preview,
                    mode: if id == "manual" {
                        Mode::Manual {
                            candidate_id: ids[1].candidate.clone(),
                        }
                    } else {
                        Mode::Auto
                    },
                },
            )
        };
        assert_eq!(
            run(true).unwrap().unwrap().projection()["selected"],
            if id == "manual" { "local-b" } else { "local-a" }
        );
        assert_eq!(runtime.calls.get(), 0);
        let result = run(false);
        let ledger = store.solver_history(&work()).unwrap().unwrap();
        if id == "deny" {
            assert!(matches!(
                result,
                Err(Error::Session(SessionError::AuthorityDenied))
            ));
            assert_eq!(runtime.calls.get(), 0);
            assert_eq!(ledger.attempts[0].outcome, Outcome::Stopped);
            continue;
        }
        let view = result.unwrap().unwrap().projection();
        assert_eq!(view["routing"], "SUCCESS", "{view}");
        assert_eq!(runtime.calls.get(), if id == "manual" { 1 } else { 2 });
        assert_eq!(ledger.attempts.len(), usize::from(runtime.calls.get()));
        assert_eq!(ledger.attempts.last().unwrap().outcome, Outcome::Proposal);
        if id != "manual" {
            assert_eq!(
                ledger.attempts[0].outcome,
                if id == "oom" {
                    Outcome::OutOfMemoryBeforeEffect
                } else {
                    Outcome::RejectedBeforeEffect
                }
            );
            assert_ne!(ledger.attempts[0].candidate, ledger.attempts[1].candidate);
        }
    }
}
