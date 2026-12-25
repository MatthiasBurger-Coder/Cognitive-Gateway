use super::{Outcome, Result, execute, valid_case};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::process::Command;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    tests: usize,
    failed: usize,
    first_failure: Option<String>,
    files: Vec<String>,
}

fn parse(output: &[u8], code: Option<i32>) -> Result<Outcome> {
    let report: Summary = serde_json::from_slice(output).map_err(|_| "invalid unittest report")?;
    if report.tests == 0
        || report.failed > report.tests
        || report.first_failure.is_some() != (report.failed != 0)
        || code != Some(i32::from(report.failed != 0))
        || report.files.len() > 56
        || report
            .files
            .iter()
            .any(|id| id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()))
        || report.files.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("unconfirmed unittest verdict");
    }
    Ok(Outcome {
        passed: report.failed == 0,
        tests: report.tests,
        failed: report.failed,
        first_failure: report.first_failure.filter(|name| valid_case(name)),
        output_digest: format!("{:x}", Sha256::digest(output)),
        files: report.files,
    })
}

pub(super) fn run(directory: &str, suite: &str, exact: Option<&str>) -> Result<Outcome> {
    let mut cmd = Command::new("/usr/bin/timeout");
    cmd.args([
        "--kill-after=5s",
        "600s",
        "python3",
        "-I",
        "-B",
        "-c",
        include_str!("unittest_runner.py"),
        directory,
        suite,
    ]);
    if let Some(name) = exact {
        cmd.arg(name);
    }
    let (output, status) = execute(cmd)?;
    if exact.is_some() && status.code() == Some(3) {
        return Err("no matching test");
    }
    parse(&output, status.code())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_empty_or_inconsistent_results() {
        let ok = br#"{"tests":1,"failed":0,"first_failure":null,"files":[]}"#;
        assert!(parse(ok, Some(0)).unwrap().passed);
        assert!(parse(ok, Some(1)).is_err());
        assert!(
            parse(
                br#"{"tests":0,"failed":0,"first_failure":null,"files":[]}"#,
                Some(0)
            )
            .is_err()
        );
        assert!(
            parse(
                br#"{"tests":1,"failed":1,"first_failure":"test.fix","files":["../x"]}"#,
                Some(1)
            )
            .is_err()
        );
        assert!(
            !parse(
                br#"{"tests":1,"failed":1,"first_failure":"test.fix","files":[]}"#,
                Some(1)
            )
            .unwrap()
            .passed
        );
    }
}
