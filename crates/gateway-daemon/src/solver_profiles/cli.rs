//! Offline executable inventory. This receipt never qualifies a provider.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io,
    os::unix::fs::MetadataExt,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, Serialize)]
pub struct Inventory {
    pub executable_sha256: String,
    pub version: String,
    pub status: &'static str,
}

const DENIED: &str = "CLI identity unavailable or confinement failed";

fn fingerprint(path: &Path) -> Result<String, &'static str> {
    for part in path.ancestors() {
        let meta = part.symlink_metadata().map_err(|_| DENIED)?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 || meta.is_symlink() {
            return Err(DENIED);
        }
    }
    let mut file = File::open(path).map_err(|_| DENIED)?;
    let meta = file.metadata().map_err(|_| DENIED)?;
    if !meta.is_file() || meta.mode() & 0o6111 != 0o111 || meta.len() > 512 * 1024 * 1024 {
        return Err(DENIED);
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|_| DENIED)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn inventory(path: &Path, expected: &str) -> Result<Inventory, &'static str> {
    if !path.is_absolute() || !super::is_digest(expected) {
        return Err(DENIED);
    }
    let pinned = path.canonicalize().map_err(|_| DENIED)?;
    if pinned.file_name().and_then(|v| v.to_str()) != Some("codex")
        || fingerprint(&pinned)? != expected
    {
        return Err(DENIED);
    }
    let result = version_command(&pinned).output().map_err(|_| DENIED)?;
    if !result.status.success()
        || path.canonicalize().map_err(|_| DENIED)? != pinned
        || fingerprint(&pinned)? != expected
    {
        return Err(DENIED);
    }
    parse_inventory(&result.stdout, expected)
}

fn version_command(pinned: &Path) -> Command {
    // A private PID namespace contains descendants. The process sees only
    // this binary, system libraries and a fresh scratch directory.
    let mut command = Command::new("/usr/bin/timeout");
    command
        .current_dir("/")
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "--signal=KILL",
            "10",
            "/usr/bin/bwrap",
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
            "ALL",
            "--ro-bind",
            "/usr/lib/x86_64-linux-gnu",
            "/usr/lib/x86_64-linux-gnu",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib/x86_64-linux-gnu",
            "/lib64",
            "--ro-bind",
        ])
        .arg(pinned)
        .args([
            "/bin/codex",
            "--tmpfs",
            "/scratch",
            "--setenv",
            "HOME",
            "/scratch",
            "--setenv",
            "CODEX_HOME",
            "/scratch",
            "--remount-ro",
            "/",
            "--",
            "/bin/codex",
            "--version",
        ]);
    command
}

fn parse_inventory(stdout: &[u8], expected: &str) -> Result<Inventory, &'static str> {
    let version = std::str::from_utf8(stdout)
        .map_err(|_| DENIED)?
        .trim()
        .strip_prefix("codex-cli ")
        .ok_or(DENIED)?;
    if version.len() > 32
        || version.split('.').count() != 3
        || !version
            .split('.')
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok())
    {
        return Err(DENIED);
    }
    Ok(Inventory {
        executable_sha256: expected.into(),
        version: version.into(),
        status: "provider_and_model_unverified",
    })
}

#[test]
fn solver_inventory_requires_immutable_pin_and_read_only_namespace() {
    let path = Path::new("/usr/bin/true");
    let digest = fingerprint(&path.canonicalize().unwrap()).unwrap();
    assert_eq!(digest.len(), 64);
    assert_eq!(inventory(path, &digest).unwrap_err(), DENIED);
    assert_eq!(inventory(Path::new("codex"), &digest).unwrap_err(), DENIED);
    assert_eq!(
        inventory(Path::new("/missing/codex"), "bad").unwrap_err(),
        DENIED
    );
    assert_eq!(fingerprint(Path::new("/tmp")).unwrap_err(), DENIED);
    let command = version_command(path);
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_str().unwrap())
        .collect();
    assert_eq!(command.get_program(), "/usr/bin/timeout");
    assert!(args.contains(&"--unshare-all"));
    assert!(args.windows(2).any(|p| p == ["--cap-drop", "ALL"]));
    assert!(
        args.windows(3)
            .any(|p| p == ["--ro-bind", "/usr/bin/true", "/bin/codex"])
    );
    assert!(args.ends_with(&["--", "/bin/codex", "--version"]));
    assert!(!args.contains(&"--share-net"));
    let receipt = parse_inventory(b"codex-cli 0.180.0\n", &digest).unwrap();
    assert_eq!(receipt.status, "provider_and_model_unverified");
    assert_eq!(receipt.version, "0.180.0");
    assert_eq!(receipt.executable_sha256, digest);
    for invalid in [
        "other 1.2.3",
        "codex-cli +1.0.0",
        "codex-cli 1.0",
        "codex-cli 1.0.0 extra",
    ] {
        assert_eq!(
            parse_inventory(invalid.as_bytes(), &digest).unwrap_err(),
            DENIED
        );
    }
}
