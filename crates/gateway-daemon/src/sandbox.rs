//! Operator policy only. The offline profile has no host fallback.
use std::{path::Path, process::Command, time::Duration};

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPolicy {
    #[default]
    Offline,
    TrustedHost,
}

pub(crate) struct Budget {
    pub wall: Duration,
    pub memory: u64,
    pub cpu: u64,
    pub output: Option<usize>,
}

pub(crate) fn offline(
    interpreter: &Path,
    script: &Path,
    arguments: &[String],
    budget: Budget,
) -> Option<Command> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        || interpreter != Path::new("/usr/bin/python3")
        || !script.is_absolute()
        || !script.symlink_metadata().ok()?.is_file()
        || budget.wall.is_zero()
        || budget.wall > Duration::from_secs(3600)
        || budget.cpu == 0
        || budget.cpu > 3600
        || !(16_777_216..=4_294_967_296).contains(&budget.memory)
    {
        return None;
    }
    let python = interpreter.canonicalize().ok()?;
    let stdlib = Path::new("/usr/lib").join(python.file_name()?);
    let libs = "/usr/lib/x86_64-linux-gnu";
    let mut command = Command::new("/usr/bin/prlimit");
    command
        .env_clear()
        .current_dir("/")
        .args([
            format!("--as={}", budget.memory),
            format!("--cpu={}", budget.cpu),
            format!("--fsize={}", budget.output.unwrap_or(0)),
            "--core=0".into(),
            "--nofile=64".into(),
            "--".into(),
            "/usr/bin/timeout".into(),
            "--signal=KILL".into(),
            format!("{}s", budget.wall.as_secs_f64()),
        ])
        .args([
            "/usr/bin/bwrap",
            "--die-with-parent",
            "--new-session",
            "--unshare-user",
            "--disable-userns",
            "--unshare-pid",
            "--unshare-net",
            "--unshare-ipc",
            "--unshare-uts",
            "--cap-drop",
            "ALL",
            "--ro-bind",
            libs,
            libs,
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib/x86_64-linux-gnu",
            "/lib64",
            "--ro-bind",
        ])
        .arg(&stdlib)
        .arg(&stdlib)
        .arg("--ro-bind")
        .arg(&python)
        .arg(interpreter)
        .arg("--ro-bind")
        .arg(script)
        .arg("/job.py")
        .args(["--remount-ro", "/", "--"])
        .arg(interpreter)
        .args(["-I", "-S", "-B", "-u", "-c", include_str!("sandbox.py")])
        .arg(if budget.output.is_some() {
            "worker"
        } else {
            "stdio"
        })
        .args(arguments);
    Some(command)
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[test]
fn unavailable_user_namespace_prevents_bootstrap() {
    // The outer namespace forbids creation of the mandatory inner one.
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sandbox.py");
    let command = offline(
        Path::new("/usr/bin/python3"),
        &script,
        &[],
        Budget {
            wall: Duration::from_secs(2),
            memory: 134_217_728,
            cpu: 1,
            output: None,
        },
    )
    .unwrap();
    let result = Command::new("/usr/bin/bwrap")
        .args([
            "--unshare-user",
            "--disable-userns",
            "--ro-bind",
            "/",
            "/",
            "--",
        ])
        .arg(command.get_program())
        .args(command.get_args())
        .env_clear()
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("namespace"));
}
