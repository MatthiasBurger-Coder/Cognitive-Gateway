//! Offline launcher fixture for the live stdio gate. No inference or session calls.
use super::*;
use crate::declarative_cli::host_mapping;
use gateway_application::sessions::{ArtifactGoalBasis, SemanticArtifactV1};
use std::path::Path;

#[test]
#[ignore = "invoked by qualify_text.py with a private test mapping on stdin"]
fn registration() {
    let input: Value = serde_json::from_reader(std::io::stdin()).unwrap();
    let mapping = &input["mapping"];
    let config = &mapping["sessions"];
    let basis: ArtifactGoalBasis = serde_json::from_value(config["basis"].clone()).unwrap();
    let docs: Vec<_> = ["plan", "rules", "process"]
        .map(|name| {
            mapping["resources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["reference"]["id"] == name)
                .unwrap()["document"]
                .clone()
        })
        .into();
    let (snapshot, rules) = host_mapping::capture(
        Path::new(mapping["canonical"]["catalog"].as_str().unwrap()),
        &docs,
    )
    .unwrap();
    let planning = host_mapping::planning_rules(docs[1].clone()).unwrap();
    let text = input["text"].as_str().unwrap();
    let mut shape: Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/semantic-task-v1/minimal.json"
    ))
    .unwrap();
    shape["id"] = json!("task");
    if input["action"] == "analyze" {
        shape["task_type"] = json!("ANALYZE");
        shape["goal"] = json!({"outcome":"performance","description":"Analyze performance"});
    }
    let pin = |id: &str, contract: &str, digest: &str| json!({"id":id,"contract":contract,"contract_version":"1.0","revision":"1","scope":basis.scope,"digest":digest});
    let source = basis.plan.digest().strip_prefix("sha256:").unwrap();
    shape["target"]["reference"] = pin(
        "projection",
        "cg.context-projection",
        basis.projection.digest().strip_prefix("sha256:").unwrap(),
    );
    shape["context_refs"] = json!([pin(
        snapshot.situation.context().id().as_str(),
        "cg.context",
        source
    )]);
    shape["current_state"] = pin(
        snapshot.situation.observed_state().id().as_str(),
        "cg.state",
        source,
    );
    shape["desired_state"] = config["intent"]["desired_state"].clone();
    shape["output_contract"]["schema"] = pin(
        "ExecutionContextIR",
        "cg.output-schema",
        &format!("{:x}", Sha256::digest("ExecutionContextIR/1.0")),
    );
    let task = SemanticTaskIR::from_json(&shape.to_string()).unwrap();
    let mut capture: InterpretationContextData = serde_json::from_str(
        &include_str!("../../../../../tests/fixtures/interpretation-v1/alias.json")
            .replace("project-p", basis.scope.as_str()),
    )
    .unwrap();
    capture.binding.request = ReferenceId::new(input["command"].as_str().unwrap()).unwrap();
    capture.binding.input.digest =
        ContentDigest::new(format!("{:x}", Sha256::digest(text))).unwrap();
    capture.binding.host_basis.digest = ContentDigest::new(source).unwrap();
    for p in [&capture.binding.input, &capture.binding.host_basis] {
        *capture
            .basis_refs
            .iter_mut()
            .find(|r| r.id == p.id)
            .unwrap() = p.clone();
    }
    for p in [
        &shape["target"]["reference"],
        &shape["context_refs"][0],
        &shape["current_state"],
        &shape["output_contract"]["schema"],
    ] {
        capture
            .basis_refs
            .push(serde_json::from_value(p.clone()).unwrap());
    }
    capture.relevant_facts.clear();
    capture.expires_at = UnixTimestamp::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            + 600,
    );
    if input["ambiguous"] != true {
        capture.aliases.truncate(1);
    }
    for (i, alias) in capture.aliases.iter_mut().enumerate() {
        alias.kind = TargetKind::Artifact;
        let mut target = task.data().target.clone();
        if i == 1 {
            target.reference.id = ReferenceId::new("other").unwrap();
        }
        alias.fact.value = InterpretationValue::Target(target);
        alias.fact.valid_until = capture.expires_at;
    }
    let bytes =
        serde_json::to_vec(&(&capture.binding, text, task.to_canonical_json().unwrap())).unwrap();
    let profile = json!({"capture":capture,"cgsl":gateway_cgsl::serialize(&task).unwrap(),"approval_digest":format!("{:x}",Sha256::digest(bytes))});
    let admission: Admission = serde_json::from_value(profile.clone()).unwrap();
    let (compiled, revision, digest) = admission.artifact_input(text, &basis.plan).unwrap();
    assert_eq!(task, compiled);
    let projection = SemanticArtifactV1 {
        task: &task,
        text,
        capture: &digest,
        revision: &revision,
        basis: &basis,
        execution: serde_json::from_value(config["execution"].clone()).unwrap(),
        consent_required: config["consent_required"].as_bool().unwrap(),
    };
    let (intent, _) = projection
        .project(&admission, &snapshot, &planning, &rules)
        .unwrap();
    println!(
        "\n{}",
        json!({"profile":profile,"intent":intent,"capture_digest":digest,"revision":revision})
    );
}

#[test]
#[ignore = "requires installed test binaries and disposable PostgreSQL"]
fn offline_text_session_round_trip() {
    let fixture = std::env::current_exe().unwrap();
    let binaries = crate::local_sessions::qualification_bin_dir();
    let driver =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/codex-local/component_text.py");
    let result = std::process::Command::new("python3")
        .arg(driver)
        .env("CG_NL_FIXTURE", &fixture)
        .env("CG_QUALIFICATION_BIN_DIR", binaries)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
