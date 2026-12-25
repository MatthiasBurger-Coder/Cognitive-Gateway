//! Exercise the instrumented binary against the quality runner's disposable database.
use std::{path::Path, process::Command};

#[test]
fn verifier_preserves_failure_history_and_revalidates_observed_files() {
    if std::env::var_os("CG_COGNITIVE_TEST_DATABASE").is_none() {
        return;
    }
    let status = Command::new("python3")
        .args(["-I", "-B", "tests/desktop/test_verifier.py"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env("CG_TEST_VERIFIER", env!("CARGO_BIN_EXE_cg-verify"))
        .status()
        .unwrap();
    assert!(status.success());
}
