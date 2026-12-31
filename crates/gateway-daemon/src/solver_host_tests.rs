use super::{checkpoint, repository};
use crate::{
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
#[path = "../../gateway-application/tests/support/composition.rs"]
mod composition;
#[allow(dead_code)]
#[path = "../../gateway-application/tests/support/context_fixture.rs"]
mod context_fixture;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/model-routing-v1/support.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "../../gateway-application/tests/support/mod.rs"]
mod support;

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
    fn authorize(&self, c: &RouteCandidate, deadline: u64) -> Result<(), SessionError> {
        assert_eq!(c.id, "built-in");
        assert!(deadline > 0);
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
        candidates: ["local".into()].into(),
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
    let preview = run(true).unwrap().unwrap().projection();
    assert_eq!(preview["selected"], "built-in");
    assert!(store.solver_history(&work()).unwrap().is_none());
    let actual = run(false).unwrap().unwrap().projection();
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
