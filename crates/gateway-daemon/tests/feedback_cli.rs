//! Qualify the Cargo-built feedback and status binaries on isolated journals.
use std::{path::Path, process::Command};

#[test]
fn operator_commands_reject_incomplete_requests_without_disclosing_data() {
    let verify = env!("CARGO_BIN_EXE_cg-verify-development");
    for (binary, args) in [
        (env!("CARGO_BIN_EXE_cg-feedback"), &["sentinel-secret"][..]),
        (env!("CARGO_BIN_EXE_cg-learning-data"), &["sentinel-secret"]),
        (verify, &[]),
        (verify, &["--status"]),
        (verify, &["--status", "sentinel-secret", "1", "extra"]),
        (verify, &["--explain"]),
        (verify, &["--export-decision", "sentinel-secret", "extra"]),
        (verify, &["--status", "sentinel-secret"]),
        (verify, &["--explain", "sentinel-secret"]),
    ] {
        let out = Command::new(binary).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{binary} {args:?}");
        assert!(out.stdout.is_empty());
        assert!(
            !String::from_utf8(out.stderr)
                .unwrap()
                .contains("sentinel-secret")
        );
    }
}

#[test]
fn feedback_consent_and_review_reach_the_operator_commands() {
    if std::env::var("CG_TEST_DEVELOPMENT_CLI").as_deref() != Ok("1") {
        return;
    }
    let feedback = Path::new(env!("CARGO_BIN_EXE_cg-feedback"));
    let status = Path::new(env!("CARGO_BIN_EXE_cg-verify-development"));
    assert!(feedback.is_file() && status.is_file());
    assert_eq!(feedback.parent(), status.parent());

    // Each Python case provisions an empty disposable host for exact row counts.
    // Keep LLVM_PROFILE_FILE for the binaries, drop the outer host credentials.
    let result = Command::new("python3")
        .args(["-IB", "tests/scripts/test_feedback.py", "-v"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env("CG_FEEDBACK_BIN", feedback)
        .env_remove("CG_COGNITIVE_TEST_DATABASE")
        .env_remove("CG_TEST_ADMIN_DATABASE")
        .env_remove("CG_COGNITIVE_TEST_CONTAINER")
        .env_remove("CG_POSTGRES_ENV_FILE")
        .status()
        .expect("launch the disposable feedback qualification");
    assert!(result.success(), "feedback qualification failed: {result}");
}
