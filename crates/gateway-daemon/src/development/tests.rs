use super::*;
use crate::github_connector::Failure;
use gateway_application::sessions::*;
use gateway_domain::ContextScopeId;
use serde_json::json;
use std::{cell::Cell, fs};

pub(crate) fn assignment() -> Assignment {
    Assignment {
        owner: OwnerBinding {
            principal: PrincipalId::new("operator").unwrap(),
            workspace: WorkspaceId::new("w").unwrap(),
            project: ProjectId::new("p").unwrap(),
            binding: BindingId::new("b").unwrap(),
            client_owner: ClientOwnerId::new("owner").unwrap(),
        },
        scope: ContextScopeId::new("scope").unwrap(),
        session: SessionId::new("task").unwrap(),
        run: RunId::new("run-task").unwrap(),
        revision: Revision::new(2).unwrap(),
        policy: "a".repeat(64),
        reader_account: 7,
        verifier_app: ACTIONS_APP,
        check_suite: 99,
        repository: 11,
        issue: 480,
        pull: 12,
        base: "1".repeat(40),
        head: "2".repeat(40),
        tree: "3".repeat(40),
        merge: "6".repeat(40),
        paths: ["file".into()].into(),
        workflow: 14,
        workflow_path: ".github/workflows/test.yml".into(),
        workflow_blob: "4".repeat(40),
        ci_run: 15,
        attempt: 2,
        jobs: ["test".into(), "architecture".into(), "ci".into()],
    }
}

pub(super) struct Api(pub(super) Value);
impl GitHubReader for Api {
    fn get(&self, url: &str) -> std::result::Result<Vec<u8>, Failure> {
        let path = url.strip_prefix("https://api.github.com/").unwrap();
        let key = path.strip_prefix("repos/team/project/").unwrap_or(path);
        Ok(serde_json::to_vec(self.0.get(key).unwrap()).unwrap())
    }
}
pub(super) const RUN: &str = "actions/workflows/14/runs?event=pull_request&head_sha=2222222222222222222222222222222222222222&per_page=1";
const JOBS: &str = "actions/runs/15/attempts/2/jobs?per_page=100";

pub(super) fn api(t: &Assignment) -> Api {
    let jobs: Vec<_> = t
        .jobs
        .iter()
        .enumerate()
        .map(|(i, name)| {
            json!({
                "name":name,"id":i+1,"status":"completed","conclusion":"success",
                "run_id":15,"run_attempt":2,"head_sha":t.head
            })
        })
        .collect();
    let pr = json!({"number":12,"state":"open","user":{"id":7},"body":"SUCCESS","merge_commit_sha":t.merge,
        "base":{"repo":{"id":11},"sha":t.base},"head":{"repo":{"id":11},"sha":t.head}});
    let app = json!({"id":15368,"slug":"github-actions"});
    let mut payload = json!({
        "user":{"id":7},"repositories/11":{"id":11,"full_name":"team/project"},
        "issues/480":{"number":480},"pulls/12":pr,
        (format!("git/commits/{}",t.head)):{"tree":{"sha":t.tree}},
        (format!("git/commits/{}",t.merge)):{"sha":t.merge,"tree":{"sha":t.tree},"parents":[{"sha":t.base},{"sha":t.head}]},
        "check-suites/99":{"id":99,"app":app,"head_sha":t.head,"repository":{"id":11},
            "status":"completed","conclusion":"success","pull_requests":[pr]},
        (RUN):{"workflow_runs":[{"id":15,"check_suite_id":99,"workflow_id":14,"run_attempt":2,"head_sha":t.head,
            "event":"pull_request","path":t.workflow_path,"repository":{"id":11},"pull_requests":[pr],
            "status":"completed","conclusion":"success"}]},
        (JOBS):{"total_count":3,"jobs":jobs}
    });
    for mut job in jobs {
        job["app"] = app.clone();
        job["check_suite"] = json!({"id":99});
        let path = format!("check-runs/{}", job["id"]);
        payload[path] = job;
    }
    Api(payload)
}

#[test]
fn author_may_read_but_only_pinned_actions_checks_verify() {
    let mut t = assignment();
    let data = api(&t);
    assert_eq!(data.0["user"]["id"], data.0["pulls/12"]["user"]["id"]);
    assert_eq!(
        github_checks(&data, &t).unwrap().outcome(),
        Outcome::Verified
    );
    for path in [
        "/check-suites~199/app/id",
        "/check-suites~199/repository/id",
        "/check-suites~199/head_sha",
        "/check-suites~199/pull_requests/0/number",
        "/check-suites~199/id",
        "/check-suites~199/conclusion",
        "/check-runs~11/app/id",
        "/check-runs~12/check_suite/id",
        "/check-runs~13/id",
        "/check-runs~11/head_sha",
        "/check-runs~12/name",
        "/check-runs~13/conclusion",
    ] {
        let mut copy = data.0.clone();
        *copy.pointer_mut(path).unwrap() = json!(123);
        assert_eq!(github_checks(&Api(copy), &t), Err(STALE), "{path}");
    }
    let mut copy = data.0.clone();
    copy[RUN]["workflow_runs"][0]["check_suite_id"] = json!(100);
    assert_eq!(github_checks(&Api(copy), &t), Err(STALE));
    let mut legacy = serde_json::to_value(&t).unwrap();
    for field in ["reader_account", "verifier_app", "check_suite"] {
        legacy.as_object_mut().unwrap().remove(field);
    }
    legacy["verifier_account"] = json!(7);
    assert!(serde_json::from_value::<Assignment>(legacy).is_err());
    t.verifier_app = 7;
    assert_eq!(github_checks(&data, &t), Err(SessionError::AuthorityDenied));
}

#[test]
fn rejects_stale_attempt_missing_or_duplicate_job_foreign_scope_and_forged_success() {
    let t = assignment();
    let data = api(&t);
    assert_eq!(
        github_checks(&data, &t).unwrap(),
        Checks {
            ids: [1, 2, 3],
            results: [Outcome::Verified; 3],
            workflow: Outcome::Verified
        }
    );
    for (path, bad) in [
        ("/user/id", json!(8)),
        ("/pulls~112/head/sha", json!(t.base)),
        ("/pulls~112/base/repo/id", json!(42)),
        ("/issues~1480/number", json!(481)),
    ] {
        let mut copy = data.0.clone();
        *copy.pointer_mut(path).unwrap() = bad;
        assert!(github_checks(&Api(copy), &t).is_err());
    }
    for (key, bad) in [
        ("run_attempt", json!(1)),
        ("name", json!("test")),
        ("name", json!("other")),
        ("head_sha", json!(t.base)),
        ("run_id", json!(99)),
    ] {
        let mut copy = data.0.clone();
        copy[JOBS]["jobs"][1][key] = bad;
        assert_eq!(github_checks(&Api(copy), &t), Err(STALE));
    }
    let mut copy = data.0.clone();
    copy[format!("git/commits/{}", t.merge)]["tree"]["sha"] = json!(t.base);
    assert_eq!(github_checks(&Api(copy), &t), Err(STALE));
    let mut copy = data.0.clone();
    copy[RUN]["workflow_runs"][0]["run_attempt"] = json!(3);
    assert_eq!(github_checks(&Api(copy), &t), Err(STALE));
    for (value, expected) in [
        ("cancelled", Outcome::Cancelled),
        ("failure", Outcome::Failed),
    ] {
        let mut copy = data.0.clone();
        copy[JOBS]["jobs"][1]["conclusion"] = json!(value);
        copy["check-runs/2"]["conclusion"] = json!(value);
        assert_eq!(github_checks(&Api(copy), &t).unwrap().outcome(), expected);
    }
}

#[test]
fn rejects_changed_observation_or_duplicate_identity() {
    struct Source(Cell<u64>);
    impl ChangeVerifier for Source {
        fn observe(&self, _: &Assignment) -> Result<Checks> {
            let id = self.0.get();
            if id > 2 {
                self.0.set(id + 1)
            }
            Ok(Checks {
                ids: [1, 2, id],
                results: [Outcome::Verified; 3],
                workflow: Outcome::Verified,
            })
        }
    }
    for id in [2, 3] {
        assert!(
            assess(
                &assignment(),
                SessionState::Completed,
                &Source(Cell::new(id))
            )
            .is_err()
        );
    }
}

pub(crate) fn run_git(root: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

pub(crate) fn git_fixture(root: &std::path::Path) -> (Assignment, Checkout) {
    fs::create_dir(root).unwrap();
    let git = |args: &[&str]| run_git(root, args);
    let checkout = Checkout {
        root: root.to_owned(),
        git: PathBuf::from(git(&["--exec-path"]))
            .join(format!("git{}", std::env::consts::EXE_SUFFIX)),
    };
    git(&["init", "-q"]);
    let mut t = assignment();
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::write(root.join(&t.workflow_path), "test").unwrap();
    git(&["add", &t.workflow_path]);
    git(&["commit", "-m", "base"]);
    t.workflow_blob = git(&["rev-parse", &format!("HEAD:{}", t.workflow_path)]);
    t.base = git(&["rev-parse", "HEAD"]);
    fs::write(root.join("file"), "changed").unwrap();
    git(&["add", "file"]);
    git(&["commit", "-m", "head"]);
    t.head = git(&["rev-parse", "HEAD"]);
    t.tree = git(&["rev-parse", "HEAD^{tree}"]);
    (t, checkout)
}

#[cfg(unix)]
pub(crate) fn github_fixture(t: &Assignment) -> Value {
    let mut payload = api(t).0;
    let runs = payload.as_object_mut().unwrap().remove(RUN).unwrap();
    payload[RUN.replace(&"2".repeat(40), &t.head)] = runs;
    payload
}

#[test]
fn verifies_real_git_diff_and_rejects_dirty_hidden_or_moved_head() {
    let root = std::env::temp_dir().join(format!("cg480-{}", std::process::id()));
    let (t, checkout) = git_fixture(&root);
    let git = |args: &[&str]| run_git(&root, args);
    checkout.verify(&t).unwrap();
    let mut tampered = t.clone();
    tampered.workflow_blob = "5".repeat(40);
    assert!(checkout.verify(&tampered).is_err());
    let mut other = t.clone();
    other.paths.insert("missing".into());
    assert!(checkout.verify(&other).is_err());
    fs::write(root.join("untracked"), "dirty").unwrap();
    assert!(checkout.verify(&t).is_err());
    fs::remove_file(root.join("untracked")).unwrap();
    fs::write(root.join("file"), "dirty").unwrap();
    assert!(checkout.verify(&t).is_err());
    git(&["update-index", "--assume-unchanged", "file"]);
    assert!(checkout.verify(&t).is_err());
    git(&["update-index", "--no-assume-unchanged", "file"]);
    git(&["commit", "-am", "new head"]);
    assert!(checkout.verify(&t).is_err());
    fs::remove_dir_all(&root).unwrap();
}
