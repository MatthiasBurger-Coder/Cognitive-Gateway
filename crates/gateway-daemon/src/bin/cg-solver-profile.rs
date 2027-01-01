#![forbid(unsafe_code)]
use gateway_daemon::{
    cognitive_store::CognitiveStore,
    solver_profiles::{self, Operation},
};
use gateway_domain::ContextScopeId;
use std::io::Read;

fn run() -> Result<bool, &'static str> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if let [action, path, digest] = args.as_slice()
        && action == "probe-codex"
    {
        let inventory = solver_profiles::cli::inventory(std::path::Path::new(path), digest)?;
        println!("{}", serde_json::json!(inventory));
        return Ok(true);
    }
    #[cfg(target_os = "linux")]
    if let [action, port, model, digest] = args.as_slice()
        && action == "probe-qwen"
    {
        let port = port.parse::<u16>().map_err(|_| "invalid port")?;
        let model = gateway_domain::ReferenceId::new(model.clone()).map_err(|_| "invalid model")?;
        let expected =
            gateway_domain::ContentDigest::new(digest.clone()).map_err(|_| "invalid digest")?;
        solver_profiles::qwen::probe(port, &model, &expected)
            .map_err(|_| "Qwen3 residency or identity check failed")?;
        println!(
            "{}",
            serde_json::json!({"resident":true,"artifact_digest":expected})
        );
        return Ok(true);
    }
    let [action, scope, rest @ ..] = args.as_slice() else {
        return Err("usage: cg-solver-profile ACTION SCOPE [REVISION]");
    };
    let scope = ContextScopeId::new(scope.clone()).map_err(|_| "invalid scope")?;
    let mut raw = Vec::new();
    let op = match (action.as_str(), rest) {
        ("template", []) => {
            println!("{}", solver_profiles::template(scope.as_str()));
            return Ok(true);
        }
        ("inspect", []) => Operation::Inspect,
        ("history", []) => Operation::History,
        ("revoke", [rev]) => Operation::Revoke(rev.parse().map_err(|_| "invalid revision")?),
        ("activate" | "validate", []) => {
            std::io::stdin()
                .take(solver_profiles::MAX_BYTES as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(|_| "input unavailable")?;
            if raw.len() > solver_profiles::MAX_BYTES {
                return Err("profile too large");
            }
            if action == "activate" {
                Operation::Activate(&raw)
            } else {
                Operation::Validate(&raw)
            }
        }
        _ => return Err("expected template, validate, activate, inspect, history or revoke"),
    };
    let connection =
        std::env::var("CG_SOLVER_DATABASE").map_err(|_| "missing CG_SOLVER_DATABASE")?;
    let store = CognitiveStore::connect(&connection, scope).map_err(|_| "store unavailable")?;
    let outcome = solver_profiles::manage(&store, op)
        .map_err(|_| "store error, inspect history before retry")?;
    println!("{}", outcome.result);
    Ok(outcome.accepted)
}
fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2)
        }
    }
}
