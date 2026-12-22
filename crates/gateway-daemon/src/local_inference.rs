//! HTTP adapter to the provider-neutral local cognitive service.
//! curl supplies HTTP framing and a bounded total deadline outside the core.
use crate::curl::{EXECUTABLE, quoted};
use gateway_application::local_inference::{
    LocalInferenceError, LocalInferencePort, LocalInferenceProposal, LocalInferenceRequest,
};
mod response;
use response::{Limits, Permit};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

pub struct HttpLocalInferenceAdapter {
    limits: Limits,
    endpoint: String,
    timeout_seconds: u32,
    proxy: Option<std::net::SocketAddr>,
    ca_bundle: Option<String>,
}

impl HttpLocalInferenceAdapter {
    pub fn new(endpoint: String, timeout_seconds: u32) -> Result<Self, LocalInferenceError> {
        if !endpoint.starts_with("http://") && !endpoint.starts_with("https://")
            || endpoint.contains(['@', '?', '#', '\\', '"'])
            || endpoint
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
            || endpoint
                .split_once("://")
                .is_none_or(|(_, rest)| rest.is_empty() || rest.starts_with('/'))
            || !(1..=3600).contains(&timeout_seconds)
        {
            return Err(LocalInferenceError::InvalidRequest);
        }
        Ok(Self {
            limits: Limits::default(),
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            timeout_seconds,
            proxy: None,
            ca_bundle: None,
        })
    }

    pub fn from_environment() -> Result<Self, LocalInferenceError> {
        let mut adapter = Self::new(
            std::env::var("CG_LOCAL_INFERENCE_ENDPOINT")
                .unwrap_or_else(|_| "http://127.0.0.1:8091".into()),
            response::setting("TIMEOUT", 180, 3600)? as u32,
        )?;
        adapter.limits = Limits::from_environment()?;
        let setting = |name| {
            std::env::var_os(name)
                .map(|v| {
                    v.into_string()
                        .map_err(|_| LocalInferenceError::InvalidRequest)
                })
                .transpose()
        };
        if let Some(value) = setting("CG_LOCAL_INFERENCE_PROXY")? {
            adapter.proxy = Some(
                value
                    .parse::<std::net::SocketAddr>()
                    .ok()
                    .filter(|addr| addr.port() != 0)
                    .ok_or(LocalInferenceError::InvalidRequest)?,
            );
        }
        if let Some(path) = setting("CG_LOCAL_INFERENCE_CA_BUNDLE")? {
            if !std::path::Path::new(&path).is_absolute() || path.chars().any(char::is_control) {
                return Err(LocalInferenceError::InvalidRequest);
            }
            adapter.ca_bundle = Some(path);
        }
        Ok(adapter)
    }
}

impl LocalInferencePort for HttpLocalInferenceAdapter {
    fn infer(
        &self,
        request: &LocalInferenceRequest,
    ) -> Result<LocalInferenceProposal, LocalInferenceError> {
        self.infer_cancellable(request, &AtomicBool::new(false))
    }
}

impl HttpLocalInferenceAdapter {
    /// Set the flag to stop this transport call. The caller owns the flag
    /// and must keep it set until this method returns.
    pub fn infer_cancellable(
        &self,
        request: &LocalInferenceRequest,
        cancelled: &AtomicBool,
    ) -> Result<LocalInferenceProposal, LocalInferenceError> {
        if request.schema_version != "1.0"
            || request.role.is_empty()
            || request.prompt.is_empty()
            || request.prompt.len() > 16000
            || !request.output_schema.is_object()
        {
            return Err(LocalInferenceError::InvalidRequest);
        }
        self.send(request, Command::new(EXECUTABLE), cancelled)
    }

    fn send(
        &self,
        request: &LocalInferenceRequest,
        mut command: Command,
        cancelled: &AtomicBool,
    ) -> Result<LocalInferenceProposal, LocalInferenceError> {
        let _permit = Permit::acquire(self.limits.concurrent)?;
        let budget = response::Budget::new(self.timeout_seconds, cancelled);
        budget.check()?;
        let data =
            serde_json::to_string(request).map_err(|_| LocalInferenceError::InvalidRequest)?;
        // Keep deployment and request values off the process command line.
        let mut config = format!(
            "url = \"{}/v1/infer\"\ndata-binary = \"{}\"\nmax-time = {}\n",
            quoted(&self.endpoint),
            quoted(&data),
            self.timeout_seconds
        );
        config.push_str(&format!(
            "connect-timeout = {}\nmax-filesize = {}\n",
            self.limits.connect, self.limits.encoded
        ));
        let token = crate::curl::model_token(&self.endpoint, self.proxy.is_some())
            .map_err(|_| LocalInferenceError::InvalidRequest)?;
        if let Some(secret) = token.as_ref() {
            config.push_str(&format!("header = \"Authorization: Bearer {secret}\"\n"));
        }
        if let Some(proxy) = self.proxy {
            config.push_str(&format!("proxy = \"http://{proxy}\"\n"));
        }
        if let Some(path) = &self.ca_bundle {
            config.push_str(&format!("cacert = \"{}\"\n", quoted(path)));
        }
        command.env_clear();
        #[cfg(windows)]
        command.env("SystemRoot", r"C:\Windows");
        command
            .args([
                "-q", // Must be first to disable curlrc.
                "--silent",
                "--fail",
                "--globoff",
                "--proto",
                "=http,https",
                "--include",
                "--suppress-connect-headers",
                "--no-buffer",
                "--header",
                "Expect:",
                "--header",
                "Content-Type: application/json",
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let body = self.limits.read(command, config, &budget)?;
        if token.is_some_and(|s| body.windows(s.len()).any(|w| w == s.as_bytes())) {
            return Err(LocalInferenceError::InvalidProposal);
        }
        let proposal: LocalInferenceProposal =
            serde_json::from_slice(&body).map_err(|_| LocalInferenceError::InvalidProposal)?;
        budget.check()?;
        if proposal.schema_version != "1.0"
            || proposal.kind != "proposal"
            || proposal.model_id.is_empty()
            || !valid_digest(&proposal.artifact_digest)
            || !valid_digest(&proposal.provenance.template_digest)
            || !valid_digest(&proposal.provenance.system_digest)
            || proposal.provenance.model_version.is_empty()
            || proposal.provenance.runtime.is_empty()
            || proposal.provenance.runtime_version.is_empty()
            || proposal.provenance.prompt_version.is_empty()
            || !proposal.provenance.runtime_configuration.is_object()
            || proposal.provenance.input_contract != request.input_contract
            || proposal.provenance.output_contract != request.output_contract
        {
            return Err(LocalInferenceError::InvalidProposal);
        }
        Ok(proposal)
    }
}

fn valid_digest(value: &str) -> bool {
    value.starts_with("sha256:")
        && value.len() == 71
        && value[7..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn isolated_curl_transport() {
        // Put hostile ambient settings in a private process, never in the test runner.
        if std::env::var_os("CG_TEST_CURL_CHILD").is_none() {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "local_inference::tests::isolated_curl_transport"])
                .env_clear()
                .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
                .env("CG_TEST_CURL_CHILD", "1")
                .env("PATH", "/missing")
                .env("HOME", "/private")
                .env("GITHUB_TOKEN", "host-secret")
                .env("HTTPS_PROXY", "http://host-secret@localhost")
                .env("CURL_CA_BUNDLE", "/private/ambient.pem")
                .env("CG_LOCAL_INFERENCE_ENDPOINT", "https://localhost/private")
                .env("CG_LOCAL_INFERENCE_PROXY", "127.0.0.1:3128")
                .env("CG_LOCAL_INFERENCE_CA_BUNDLE", "/trusted/root ca.pem")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }

        let adapter = HttpLocalInferenceAdapter::from_environment().unwrap();
        let request = LocalInferenceRequest {
            schema_version: "1.0".into(),
            role: "test".into(),
            input_contract: "in".into(),
            output_contract: "out".into(),
            prompt: "prompt-secret".into(),
            output_schema: serde_json::json!({}),
        };
        let mut fake = Command::new("/usr/bin/python3");
        fake.args([
            "-IS",
            "-c",
            r#"
import sys
config = sys.stdin.read()
args = sys.argv[1:]
assert not open('/proc/self/environ', 'rb').read()
assert args[0] == '-q' and args[-2:] == ['--config', '-']
assert not any(x in str(args) for x in ('secret', 'private', '3128', 'root ca'))
assert 'host-secret' not in config and 'prompt-secret' in config
assert 'proxy = "http://127.0.0.1:3128"' in config
assert 'cacert = "/trusted/root ca.pem"' in config
print('prompt-secret', file=sys.stderr)
print('prompt-secret')
"#,
        ]);
        assert_eq!(
            adapter
                .send(&request, fake, &AtomicBool::new(false))
                .unwrap_err(),
            LocalInferenceError::InvalidProposal
        );
        let mut failure = Command::new("/usr/bin/python3");
        failure.args([
            "-IS",
            "-c",
            "import sys; sys.stdin.read(); sys.exit('prompt-secret')",
        ]);
        assert_eq!(
            adapter
                .send(&request, failure, &AtomicBool::new(false))
                .unwrap_err(),
            LocalInferenceError::Unavailable
        );
    }
}
