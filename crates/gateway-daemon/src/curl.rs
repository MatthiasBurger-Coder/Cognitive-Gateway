//! Fixed system transport for inference. Never search the caller's PATH.
#[cfg(windows)]
pub(crate) const EXECUTABLE: &str = r"C:\Windows\System32\curl.exe";
#[cfg(not(windows))]
pub(crate) const EXECUTABLE: &str = "/usr/bin/curl";

pub(crate) fn quoted(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

// A local service secret has its own origin pin and never follows a provider
// binding. Missing configuration keeps independent test/legacy endpoints usable.
pub(crate) fn model_token(endpoint: &str, proxy: bool) -> Result<Option<String>, ()> {
    let Some(path) = std::env::var_os("CG_MODEL_TOKEN_FILE") else {
        return Ok(None);
    };
    let origin =
        std::env::var("CG_MODEL_TRUSTED_ORIGIN").unwrap_or_else(|_| "http://127.0.0.1:8091".into());
    read_model_token(endpoint, proxy, &origin, std::path::Path::new(&path)).map(Some)
}

fn read_model_token(
    endpoint: &str,
    proxy: bool,
    origin: &str,
    path: &std::path::Path,
) -> Result<String, ()> {
    use crate::trusted_file::{self, Policy};
    use std::io::Read;
    let secure = origin.strip_prefix("https://").is_some_and(|host| {
        !host.is_empty()
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-:".contains(&c))
    });
    let local = origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| port.parse::<u16>().is_ok_and(|value| value > 0));
    if proxy
        || endpoint != origin
        || !path.is_absolute()
        || !(secure || local || origin == "http://model-service:8091")
    {
        return Err(());
    }
    let mut secret = String::new();
    trusted_file::open(path, Policy::Private)
        .map_err(|_| ())?
        .take(66)
        .read_to_string(&mut secret)
        .map_err(|_| ())?;
    if secret.ends_with('\n') {
        secret.pop();
    }
    if secret.len() != 64
        || !secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(());
    }
    Ok(secret)
}

#[cfg(all(test, unix))]
#[test]
fn model_token_is_bound_to_a_private_file_and_one_origin() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("cg-model-token-{}", std::process::id()));
    crate::trusted_file::create_directory(&dir).unwrap();
    let path = dir.join("token");
    let origin = "http://127.0.0.1:8091";
    let token = "a".repeat(64);
    crate::trusted_file::create_private(&path, format!("{token}\n").as_bytes()).unwrap();
    assert_eq!(
        read_model_token(origin, false, origin, &path).unwrap(),
        token
    );
    assert!(read_model_token(origin, true, origin, &path).is_err());
    assert!(read_model_token("https://example.invalid", false, origin, &path).is_err());
    assert!(
        read_model_token(
            "http://example.invalid",
            false,
            "http://example.invalid",
            &path
        )
        .is_err()
    );
    std::fs::write(&path, "a".repeat(65)).unwrap();
    assert!(read_model_token(origin, false, origin, &path).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read_model_token(origin, false, origin, &path).is_err());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
