//! Operator-invoked integration test runner. No automatic test execution on prompt submission.
#![forbid(unsafe_code)]
mod memory;
mod python;
use gateway_application::codex::{WorkspaceReference, WorkspaceResolver};
use gateway_daemon::codex_workspace::LocalWorkspaceResolver;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Serialize)]
struct Outcome {
    passed: bool,
    tests: usize,
    failed: usize,
    first_failure: Option<String>,
    output_digest: String,
    files: Vec<String>,
}

fn valid_case(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && name.replace("::", ".").split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        })
}

fn parse(output: &[u8], code: Option<i32>) -> Result<Outcome> {
    let text = std::str::from_utf8(output).map_err(|_| "invalid test output")?;
    let mut summaries = text
        .lines()
        .filter_map(|line| line.strip_prefix("test result: "));
    let summary = summaries.next().ok_or("no libtest verdict")?;
    if summaries.next().is_some() {
        return Err("ambiguous test output");
    }
    let mut parts = summary.split_whitespace();
    let verdict = parts.next();
    let mut count = |label: &str| -> Result<usize> {
        let value = parts
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or("missing count")?;
        if parts.next() != Some(label) {
            return Err("malformed count");
        }
        Ok(value)
    };
    let passed = count("passed;")?;
    let failed = count("failed;")?;
    let names: Vec<_> = text
        .lines()
        .filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
        .collect();
    let confirmed = match (code, verdict, passed, failed) {
        (Some(0), Some("ok."), 1.., 0) => true,
        (Some(101), Some("FAILED."), _, 1..) => false,
        _ => return Err("incomplete or inconsistent test verdict"),
    };
    if names.len() != failed
        || text
            .lines()
            .filter(|s| s.starts_with("test ") && s.ends_with(" ... ok"))
            .count()
            != passed
    {
        return Err("result count mismatch");
    }
    Ok(Outcome {
        passed: confirmed,
        files: Vec::new(),
        tests: passed + failed,
        failed,
        first_failure: names
            .into_iter()
            .find(|name| valid_case(name))
            .map(str::to_owned),
        output_digest: format!("{:x}", Sha256::digest(output)),
    })
}

fn cargo(package: &str, suite: &str, exact: Option<&str>) -> Result<Outcome> {
    let mut cmd = Command::new("/usr/bin/timeout");
    cmd.args([
        "--kill-after=5s",
        "600s",
        "cargo",
        "test",
        "--offline",
        "--locked",
        "--color",
        "never",
        "-p",
        package,
        "--test",
        suite,
        "--",
        "--format",
        "pretty",
    ]);
    if let Some(name) = exact {
        cmd.args(["--exact", name]);
    }
    let (output, status) = execute(cmd)?;
    if exact.is_some()
        && status.success()
        && String::from_utf8_lossy(&output)
            .lines()
            .any(|line| line.starts_with("test result: ok. 0 passed; 0 failed;"))
    {
        return Err("no matching test");
    }
    parse(&output, status.code())
}

fn execute(mut cmd: Command) -> Result<(Vec<u8>, std::process::ExitStatus)> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "runner unavailable")?;
    let mut output = Vec::new();
    let limit = 4 * 1024 * 1024;
    let read = child
        .stdout
        .take()
        .ok_or("no stdout")?
        .take(limit + 1)
        .read_to_end(&mut output);
    let status = child.wait().map_err(|_| "runner wait failed")?;
    read.map_err(|_| "runner output failed")?;
    if output.len() as u64 > limit {
        return Err("output limit exceeded");
    }
    std::io::stderr()
        .write_all(&output)
        .map_err(|_| "report failed")?;
    Ok((output, status))
}

#[derive(Clone, Debug)]
struct Target {
    package: String,
    suite: String,
}

impl Target {
    fn new(package: &str, suite: &str) -> Result<Self> {
        let directory = package.strip_prefix("python:").unwrap_or(package);
        for token in [directory, suite] {
            if token.len() > 56
                || !token.starts_with(|c: char| c.is_ascii_lowercase())
                || !token.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')
                })
            {
                return Err("invalid target");
            }
        }
        let path = if package.starts_with("python:") {
            if !suite.starts_with("test_") || suite.contains('-') {
                return Err("invalid Python suite");
            }
            format!("tests/{directory}/{suite}.py")
        } else {
            format!("crates/{package}/tests/{suite}.rs")
        };
        checked_file(&path)?;
        Ok(Self {
            package: package.into(),
            suite: suite.into(),
        })
    }
    fn runtime(&self) -> &'static str {
        if self.package.starts_with("python:") {
            "python-unittest-v1"
        } else {
            "cargo-integration-v1"
        }
    }
    fn key(&self) -> String {
        match self.package.strip_prefix("python:") {
            Some(dir) => format!("python.{dir}.{}", self.suite),
            None => format!("cargo.{}.{}", self.package, self.suite),
        }
    }
    fn execute(&self, exact: Option<&str>) -> Result<Outcome> {
        match self.package.strip_prefix("python:") {
            Some(dir) => python::run(dir, &self.suite, exact),
            None => cargo(&self.package, &self.suite, exact),
        }
    }
}

fn checked_file(path: &str) -> Result<String> {
    let root = env::current_dir().map_err(|_| "no workspace")?;
    let file = root.join(path);
    if path.len() > 512
        || Path::new(path).is_absolute()
        || !file.is_file()
        || file.canonicalize().ok().as_ref() != Some(&file)
        || path.split('/').any(|p| p.is_empty() || p.starts_with('.'))
    {
        return Err("invalid workspace file");
    }
    Ok(format!("{:x}", Sha256::digest(path.as_bytes())))
}

fn run() -> Result<bool> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [action, admission, rest @ ..] = args.as_slice() else {
        return Err("missing operation or admission");
    };
    if !Path::new(admission).is_absolute() {
        return Err("absolute admission required");
    }
    let root = env::current_dir().map_err(|_| "no workspace")?;
    let resolver = LocalWorkspaceResolver::from_json(
        &fs::read_to_string(admission).map_err(|_| "missing admission")?,
    )
    .map_err(|_| "invalid admission")?;
    let cwd = root.to_str().ok_or("workspace path")?.to_owned();
    let binding = resolver
        .resolve(&WorkspaceReference {
            repository: cwd.clone(),
            working_directory: cwd,
        })
        .map_err(|_| "workspace denied")?;
    let mut history = memory::History::connect(binding.canonical_scope)?;
    if let ("related", [path]) = (action.as_str(), rest) {
        let related = history.related(&checked_file(path)?)?;
        println!("{}", json!({"related":related}));
        return Ok(true);
    }
    let (package, suite, context) = match rest {
        [package, suite] => (package, suite, None),
        [package, suite, flag, path] if flag == "--for" && action == "run" => {
            (package, suite, Some(checked_file(path)?))
        }
        [package, suite, flag, path, source] if flag == "--observed" && action == "run" => {
            // Revalidate the association in this process immediately before use.
            let matches = history.related(&checked_file(path)?)?;
            let expected = json!({"target":[package,suite],"relation":"executed","source":source});
            if matches != [expected] {
                return Err("file association expired, changed or ambiguous");
            }
            (package, suite, None)
        }
        _ => {
            return Err(
                "usage: cg-verify plan|run ADMISSION PACKAGE SUITE [--for FILE] or related ADMISSION FILE",
            );
        }
    };
    let target = Target::new(package, suite)?;
    let advice = history.advice(&target)?;
    println!("{}", json!({"target":[package,suite],"history":advice}));
    match action.as_str() {
        "plan" => return Ok(true),
        "run" => (),
        _ => return Err("unknown operation"),
    }
    let mut focused_failed = false;
    if let Some(case) = advice.regression.as_deref() {
        eprintln!("CG: checking previous regression first: {case}");
        match target.execute(Some(case)) {
            Ok(outcome) => focused_failed = !outcome.passed,
            Err("no matching test") => eprintln!("CG: historical test no longer matches"),
            Err(reason) => return Err(reason),
        }
    }
    let result = target.execute(None)?;
    if focused_failed && result.passed {
        return Err("conflicting focused and full results; no success recorded");
    }
    let id = history.record(&target, &result, context)?;
    println!("{}", json!({"memory":id,"result":result}));
    Ok(result.passed)
}

fn main() {
    match run() {
        Ok(true) => (),
        Ok(false) => std::process::exit(1),
        Err(reason) => {
            eprintln!("CG verification unavailable: {reason}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASS: &[u8] = b"test valid ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;";
    const FAIL: &[u8] = b"test one::two ... FAILED\ntest result: FAILED. 0 passed; 1 failed;";
    #[test]
    fn only_complete_verdicts_are_recordable() {
        assert!(parse(PASS, Some(0)).unwrap().passed);
        let failure = parse(FAIL, Some(101)).unwrap();
        assert!(!failure.passed);
        assert_eq!(failure.first_failure.as_deref(), Some("one::two"));
        for (text, code) in [
            (PASS, Some(101)),
            (FAIL, Some(0)),
            (FAIL, Some(124)),
            (PASS, None),
            (b"test result: ok. 0 passed; 0 failed;", Some(0)),
            (b"test result: ok. 1 passed; 0 failed;", Some(0)),
            (b"compiler error", Some(101)),
        ] {
            assert!(parse(text, code).is_err());
        }
        assert!(parse(&[PASS, b"\n", PASS].concat(), Some(0)).is_err());
    }
    #[test]
    fn hints_are_bounded_test_identifiers_only() {
        for name in [
            "--ignored",
            "one two",
            "abc;echo",
            "::",
            "a::",
            "\n",
            &"x".repeat(161),
        ] {
            assert!(!valid_case(name));
        }
    }
}
