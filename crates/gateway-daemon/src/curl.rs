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
