//! #408 actual installed native session + credentialed atomic stdio provider + PG.
use std::{path::Path, process::Command};
fn run(case: &str) {
    if std::env::var_os("CG_COGNITIVE_TEST_DATABASE").is_none() {
        return;
    }
    let result = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/complete_before_session.py"))
        .arg(case)
        .env(
            "CG_QUALIFICATION_BIN_DIR",
            Path::new(env!("CARGO_BIN_EXE_cg-mcp")).parent().unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("INSTALLED_COMPLETE_BEFORE_QUALIFIED")
    );
}
#[test]
fn installed_atomic_world_retains_three_same_source_objects_including_non_goal_data() {
    run("world");
}

#[test]
fn installed_atomic_world_denies_partial_foreign_inconsistent_and_oversized_exports() {
    for case in [
        "membership",
        "epoch",
        "version",
        "object",
        "identity",
        "missing",
        "extra",
        "type",
        "oversized",
        "record-oversized",
    ] {
        run(case);
    }
}
#[test]
fn installed_atomic_world_enforces_live_authority_budgets_claims_and_atomic_commit() {
    for case in [
        "pre-revoke",
        "pre-cancel",
        "pre-config",
        "pre-normalization",
        "budget",
        "schema-drift",
        "credential",
        "commit-failure",
        "revoke",
        "cancel",
        "config-drift",
        "quote-drift",
        "deadline",
    ] {
        run(case);
    }
}
#[test]
fn installed_already_satisfied_goal_preserves_goal_path_without_world_export() {
    run("satisfied");
}

#[test]
fn installed_before_remains_historical_after_freshness_expires_without_reacquisition() {
    run("age");
}

#[test]
fn installed_before_lost_client_reply_recovers_actual_committed_bytes_without_reacquisition() {
    run("lost-response");
}
#[test]
fn installed_interrupted_uncommitted_export_fails_after_lease_without_reacquisition() {
    run("interrupted");
}

#[test]
fn installed_atomic_export_keeps_one_generation_across_a_concurrent_complete_world_update() {
    run("atomic-update");
}

#[test]
fn installed_atomic_epoch_rejects_non_string_observations_even_under_an_admitted_scalar_schema() {
    run("numeric-epoch");
}

#[test]
fn installed_session_model_uses_reloaded_before_and_journals_one_verified_proposal() {
    run_model("valid");
}

#[test]
fn installed_session_model_denies_stale_profiles_and_unverified_model_output() {
    for case in [
        "changed-profile",
        "foreign-model-scope",
        "unmapped-schema",
        "oversized-budget",
        "unknown-model-price",
        "wrong-model-cost-unit",
        "invalid-arguments",
        "claimed-goal",
    ] {
        run_model(case);
    }
}

#[test]
fn installed_session_model_recovers_a_lost_attempt_without_reinvocation() {
    run_model("interrupted-model");
}

#[test]
fn installed_model_outage_retains_usage_without_dispatch_or_retry() {
    run_model("model-outage");
}

#[test]
fn installed_model_cancel_interrupts_the_provider_wait_and_retains_usage() {
    run_model("cancelled-model");
}

#[test]
fn installed_model_budget_is_cumulative_across_steps_and_restart() {
    run_model("authorized-effect-after-two-budget");
}

#[test]
fn installed_recovery_preserves_the_connector_claim_after_a_lost_reply() {
    run_model("lost-connector-reply");
}

#[test]
fn installed_authorized_model_effect_crosses_native_policy_and_mcp_once() {
    run_model("authorized-effect");
}

#[test]
fn installed_effect_requires_a_separate_causal_complete_after_for_goal_verification() {
    run_model("authorized-effect-after");
    run_model("authorized-effect-after-wrong-change");
    run_model("authorized-effect-after-goal-unmet");
}

#[test]
fn installed_session_verifies_a_real_mutation_in_an_isolated_git_repository() {
    run_model("authorized-effect-after-git");
    run_model("authorized-effect-after-git-semantic-revocation");
}

#[test]
fn installed_followup_reuses_approved_procedure_with_fresh_dispatch_evidence() {
    run_model("authorized-effect-after-git-procedure-reuse");
}

#[test]
fn installed_issue_session_retries_the_question_without_rereading_the_provider() {
    run_model("authorized-effect-after-git-issue-continue");
}

#[test]
fn installed_issue_session_recovers_the_question_and_fences_profile_drift() {
    run_model("authorized-effect-after-git-issue-revocation");
}

#[test]
fn installed_issue_session_refuses_completion_without_bound_clarification() {
    run_model("authorized-effect-after-git-issue-satisfied");
}

#[test]
fn installed_mutation_with_a_physically_lost_reply_remains_unknown() {
    run_model("authorized-effect-lost-response");
    run_model("authorized-effect-partial-batch");
}

#[test]
fn installed_effect_recovery_fences_crashes_and_reconciles_only_a_durable_acknowledgement() {
    for case in [
        "authorized-effect-crash-before-send",
        "authorized-effect-crash-after-send",
        "authorized-effect-after-recover-ack",
        "authorized-effect-after-recover-drift",
        "authorized-effect-after-crash-before-commit",
    ] {
        run_model(case);
    }
}

#[test]
fn installed_two_step_effect_workflow_reloads_both_complete_pairs_after_restart() {
    run_model("authorized-effect-after-two");
}

#[test]
fn installed_effect_denials_never_send_the_mutating_call() {
    run_model("model-effect-on-inspect-step");
    run_model("authorized-effect-unregistered-read-mapping");
    run_model("authorized-effect-wrong-arguments");
    run_model("authorized-effect-read-proposal");
    run_model("authorized-effect-bad-ack-schema");
    run_model("authorized-effect-bad-quote");
    run_model("authorized-effect-after-batch-denied");
    run_model("authorized-effect-revoked");
    run_model("authorized-effect-withdraw-after-claim");
    run_model("authorized-effect-cancel-after-claim");
    run_model("authorized-effect-inventory-drift");
    run_model("authorized-effect-peer-scope-drift");
    run_model("authorized-effect-peer-issuer-drift");
    run_model("authorized-effect-audit-denied");
}

fn run_model(case: &str) {
    if std::env::var_os("CG_COGNITIVE_TEST_DATABASE").is_none() {
        return;
    }
    let result = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/model_proposal_session.py"))
        .arg(case)
        .env(
            "CG_QUALIFICATION_BIN_DIR",
            Path::new(env!("CARGO_BIN_EXE_cg-mcp")).parent().unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{case}\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        String::from_utf8_lossy(&result.stdout)
            .contains("INSTALLED_SESSION_MODEL_PROPOSAL_QUALIFIED")
    );
}
