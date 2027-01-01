use super::*;
use crate::{
    codex_workspace::admit_local,
    development::{
        Checkout, IndependentVerifier,
        tests::{git_fixture, github_fixture},
    },
    github_connector::CurlReader,
    solver_profiles::{self, Operation, patch::Readback},
    trusted_file,
};
use gateway_application::{
    observation::{Client, Event, ObservationContext, Operation as Op, Outcome as End},
    sessions::development::{self, Outcome as Verified},
};
use gateway_domain::{ContentDigest, context_content_digest};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn solver_verified_trace_and_readback_do_not_grant_an_unsigned_lesson() {
    let Some(repo) = repository() else { return };
    let root = std::env::temp_dir().join(repo.store.scope().as_str());
    trusted_file::create_directory(&root).unwrap();
    let workspace = root.join("workspace");
    let (mut task, checkout) = git_fixture(&workspace);
    task.scope = repo.store.scope().clone();
    let clone = root.join("clone");
    assert!(
        std::process::Command::new("git")
            .args(["clone", "--quiet"])
            .arg(&workspace)
            .arg(&clone)
            .status()
            .unwrap()
            .success()
    );
    let curl = root.join("fixture-reader");
    fs::write(root.join("responses"), github_fixture(&task).to_string()).unwrap();
    fs::write(
        &curl,
        r#"#!/usr/bin/python3
import json,sys,os
sys.stdin.read()
key=sys.argv[-1].removeprefix('https://api.github.com/').removeprefix('repos/team/project/')
with open(os.path.join(os.path.dirname(__file__),'responses')) as f:
    print(json.dumps(json.load(f)[key]))
print('200',end='')
"#,
    )
    .unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
    let verifier = IndependentVerifier {
        account: task.reader_account,
        verifier_app: task.verifier_app,
        checkout: Checkout {
            root: clone,
            git: checkout.git.clone(),
        },
        workspace: checkout,
        github: CurlReader::new(curl, Some("test-only".into())).unwrap(),
    };
    let binding = json!({"workspace_id":"w","project_id":"p","binding_id":"b"});
    let db = root.join("store");
    trusted_file::create_private(
        &db,
        std::env::var("CG_COGNITIVE_TEST_DATABASE")
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let cp = checkpoint(&repo, "task");
    let admission = root.join("admission");
    let config = json!({"schema_version":1,"mappings":[{"repository":workspace,"scope":binding,
        "canonical_scope":task.scope,"principal":"operator","session_id":"owner","revision":"r1","resources":[],
        "sessions":{"enabled":true,"issuers":["operator"],"store_file":db,"intent":cp.goal.intent(),
        "execution":cp.execution,"max_actions":3,"max_retries":1,"ttl_ms":60000,"consent_required":true}}]});
    trusted_file::create_private(&admission, config.to_string().as_bytes()).unwrap();
    let dir = workspace.to_str().unwrap();
    let (_, app) = admit_local(
        admission.to_str().unwrap(),
        dir,
        dir,
        "owner",
        "operator",
        &binding,
    )
    .unwrap();
    let client = Client::Pi;
    let context = ObservationContext {
        binding: ObservationContext::binding(&task, client),
        instance: 7,
        request: 1,
        attempt: 2,
    };
    let bytes = [None, Some(End::Returned)]
        .into_iter()
        .enumerate()
        .map(|(i, outcome)| {
            serde_json::to_string(&Event {
                context: context.clone(),
                sequence: i as u64 + 1,
                span: 1,
                parent: None,
                operation: Op::Delivery,
                elapsed_us: outcome.map(|_| 10),
                outcome,
            })
            .unwrap()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let trace = root.join("trace");
    trusted_file::create_private(&trace, bytes.as_bytes()).unwrap();
    let grant = root.join("grant");
    let profile = json!({"version":1,"assignment":task,"client":client,"admission":admission,"workspace":workspace,"trace":trace,
        "trace_sha256":format!("{:x}",Sha256::digest(bytes.as_bytes())),"expires_at":u64::MAX,"revoked":false});
    trusted_file::create_private(&grant, profile.to_string().as_bytes()).unwrap();
    let mut profile = solver_profiles::template(task.scope.as_str());
    profile["enabled"] = true.into();
    profile["candidates"][0]["binding"] = json!({"kind":"local","family":"qwen3","variant":"1.7b","runtime":"adapter","quantization":"q4","memory_mib":2048,"artifact_sha256":"a".repeat(64)});
    let active = solver_profiles::manage(
        repo.solver_store(),
        Operation::Activate(&serde_json::to_vec(&profile).unwrap()),
    )
    .unwrap();
    assert!(active.accepted);
    let session = start_session(&repo, "task").unwrap();
    // A configured launcher failure must never fall back to the artifact handler.
    use gateway_application::codex::CodexApplicationPort;
    struct Unavailable;
    impl solver_profiles::host::Launcher for Unavailable {
        fn plan(
            &self,
            current: &FencedSession,
        ) -> Result<solver_profiles::host::Launch, SessionError> {
            assert_eq!(current.checkpoint.snapshot.session.as_str(), "task");
            Err(SessionError::Unavailable)
        }
    }
    let app = app.with_solver(std::sync::Arc::new(Unavailable));
    let request = json!({
        "schema_version":"2.0","scope":binding,"operation":"session.continue",
        "correlation":{"request_id":"r"},
        "execution":{"operating_mode":"DEVELOPMENT","execution_profile":"FULL_PATH"},
        "input":{"session_id":"task","command_id":"try-solver","expected_revision":1,
            "solver_selection":{"schema":"solver-selection/v1","mode":"auto","preview":false}}
    });
    let denied = app.execute("session.continue", &request);
    assert_eq!(
        denied["diagnostics"],
        json!([{"code":"CG_SESSION_UNAVAILABLE"}]),
        "{denied}"
    );
    assert_eq!(
        repo.load(&owner(), &task.session)
            .unwrap()
            .checkpoint
            .snapshot,
        session.checkpoint.snapshot
    );
    let step = PlanStepId::new("step").unwrap();
    let base = context_content_digest(task.base.as_bytes());
    let work = solver::Work {
        session: &session,
        step: &step,
        base: &base,
    };
    let mut reservation = solver_reservation();
    reservation.trace = Some(solver::Trace {
        client,
        worktree: context_content_digest(dir.as_bytes()),
        decision: context_content_digest(b"decision"),
        profile: ContentDigest::new(active.result["digest"].as_str().unwrap()).unwrap(),
        qualification: Some(context_content_digest(b"qualification")),
        expires_ms: u64::MAX,
    });
    let ticket = repo.reserve_solver(&work, reservation).unwrap();
    let proposal = context_content_digest(b"proposal");
    repo.record_solver(
        ticket,
        solver::Outcome::Proposal,
        context_content_digest(b"observed"),
    )
    .unwrap();
    repo.claim_patch(&work, &proposal).unwrap();
    repo.ack_patch(&work, &proposal, None).unwrap();
    let paths = [("file".to_owned(), context_content_digest(b"changed"))].into();
    let observation = context_content_digest(&serde_json::to_vec(&(&proposal, &paths)).unwrap());
    repo.ack_patch(&work, &proposal, Some(&observation))
        .unwrap();
    let readback = Readback {
        proposal,
        paths,
        base: task.base.clone(),
        observation,
    };
    assert!(app.solver_trace(&task, &step, &grant).is_err());
    let mut end = append(&session);
    end.next.snapshot.state = SessionState::Completed;
    let bytes = b"{}".to_vec();
    let reference = content_reference("evidence-task", &bytes).unwrap();
    end.next.snapshot.final_evidence = Some(reference.clone());
    end.records.push(RecordWrite {
        reference,
        kind: RecordKind::Evidence,
        bytes,
    });
    repo.append(&owner(), end).unwrap();
    let completed = repo.load(&owner(), &task.session).unwrap();
    let done = solver::Work {
        session: &completed,
        ..work
    };
    let receipt = development::assess(&task, SessionState::Completed, &verifier).unwrap();
    assert_eq!(receipt.outcome(), Verified::Verified);
    readback
        .verify(&done, &verifier.workspace, &receipt, &verifier)
        .unwrap();
    let result = app.solver_trace(&task, &step, &grant).unwrap();
    assert_eq!(result["schema"], "solver-trace/v1");
    assert_eq!(result["attempts"][0]["outcome"], "proposal");
    assert!(!result.to_string().contains("test-only"));
    assert!(
        app.solver_lesson(&task, &step, &grant, &readback, &verifier)
            .is_err()
    );
    fs::write(workspace.join("file"), "modified").unwrap();
    assert!(
        readback
            .verify(&done, &verifier.workspace, &receipt, &verifier)
            .is_err()
    );
    fs::remove_dir_all(&root).unwrap();
}
