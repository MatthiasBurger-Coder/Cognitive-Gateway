//! EPIC-04.03 inbound local MCP infrastructure. No provider SDK or domain mutation.
mod contracts;
pub(crate) mod decode;
mod method_log;
pub mod runtime;
mod telemetry;
pub mod transport;
pub use runtime::RuntimeLimits;
pub use telemetry::DiagnosticFormat;

use gateway_application::codex::{CodexApplicationPort, CodexFacade};
use gateway_application::{
    codex::{ScopeBinding, security},
    observation::{Client, ObservationContext, Operation, Outcome},
    sessions::development::Assignment,
};
use method_log::{FinishResponse, ObserveResponse};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;
use transport::{Transport, TransportError};

pub const PROTOCOL_VERSION: &str = "2025-11-25";
/// Explicitly qualified transport versions; application contracts remain at v1.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[PROTOCOL_VERSION, "2025-06-18"];
pub const MAX_FRAME_BYTES: usize = 1_048_576;
const MAX_REQUESTS: usize = 10_000;

/// Shared bounded decoder for the headless operator path; no credential retention.
pub fn decode_request(bytes: &[u8]) -> Option<Value> {
    if bytes.len() >= MAX_FRAME_BYTES {
        return None;
    }
    let value = decode::decode(bytes).ok()?;
    security::credential_free(&value).then_some(value)
}

/// Inspect names only; no provider values or client authentication files are read.
pub fn environment_allowed(names: impl IntoIterator<Item = std::ffi::OsString>) -> bool {
    names.into_iter().all(|name| {
        name.to_str()
            .is_none_or(|name| !security::credential_name(name))
    })
}

/// Trusted launcher input, never constructed from MCP request claims.
#[derive(Debug, Clone)]
pub struct LaunchBinding {
    client_name: String,
    client_version: String,
    principal: String,
    scope: Value,
}
impl LaunchBinding {
    // Only evidence uses the logical client. Admission compares the exact launcher name.
    fn observation_client(&self) -> Option<Client> {
        match self.client_name.as_str() {
            "pi" => Some(Client::Pi),
            "codex" | "codex-mcp-client" => Some(Client::Codex),
            _ => None,
        }
    }

    pub fn new(
        client_name: &str,
        client_version: &str,
        principal: &str,
        workspace: &str,
        project: &str,
        binding: &str,
    ) -> Option<Self> {
        if ![
            client_name,
            client_version,
            principal,
            workspace,
            project,
            binding,
        ]
        .iter()
        .all(|text| contracts::token(text) && !security::credential_text(text))
        {
            return None;
        }
        Some(Self {
            client_name: client_name.into(),
            client_version: client_version.into(),
            principal: principal.into(),
            scope: json!({"workspace_id":workspace,"project_id":project,"binding_id":binding}),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    New,
    Initializing,
    Ready,
    Closed,
}

pub struct Server {
    binding: LaunchBinding,
    phase: Phase,
    seen: BTreeSet<String>,
    application: Box<dyn CodexApplicationPort + Send>,
    limits: RuntimeLimits,
    metrics: runtime::Metrics,
    method_log: method_log::MethodLog,
    context: Option<gateway_application::codex::RequestContext>,
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    let diagnostic = match code {
        -32700 => "CG_PARSE_ERROR",
        -32600 => "CG_INVALID_REQUEST",
        -32601 => "CG_UNKNOWN_METHOD",
        -32602 => "CG_INVALID_PARAMS",
        _ => "CG_SESSION_UNAVAILABLE",
    };
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message,"data":{"code":diagnostic,"class":"validation"}}})
}
fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn params_object(params: &Value, allowed: &[&str], required: &[&str]) -> bool {
    params.as_object().is_some_and(|object| {
        object.keys().all(|key| allowed.contains(&key.as_str()))
            && required.iter().all(|key| object.contains_key(*key))
    })
}
fn request_id(value: &Value) -> bool {
    value.as_str().is_some_and(|id| id.len() <= 128)
        || value
            .as_i64()
            .is_some_and(|id| id.unsigned_abs() <= 9_007_199_254_740_991)
        || value.as_u64().is_some_and(|id| id <= 9_007_199_254_740_991)
}

impl Server {
    pub fn new(binding: LaunchBinding) -> Self {
        let application = CodexFacade::unavailable(binding.scope.clone());
        Self::with_application(binding, Box::new(application))
    }

    /// Inject the shared application facade. Launch admission still owns identity.
    pub fn with_application(
        binding: LaunchBinding,
        application: Box<dyn CodexApplicationPort + Send>,
    ) -> Self {
        Self {
            binding,
            phase: Phase::New,
            seen: BTreeSet::new(),
            application,
            limits: RuntimeLimits::default(),
            metrics: runtime::Metrics::default(),
            context: None,
            method_log: method_log::MethodLog::default(),
        }
    }

    /// Synchronous protocol entrypoint for fixtures. Production uses `serve` to
    /// bound dispatch and observe cancellation. No mutation is retried.
    pub fn handle(&mut self, frame: &[u8]) -> Option<Value> {
        self.dispatch(frame, &method_log::Trace::default())
    }

    /// Opt in for serve(). A failed private mirror leaves stderr active.
    pub fn with_method_logging(mut self, mirror: Option<&std::path::Path>) -> Self {
        self.method_log = method_log::MethodLog::enabled(mirror, None, 1);
        self
    }

    /// Sample optional stderr method traces only. Each selected request
    /// retains its entire span tree. Mandatory diagnostics are independent.
    pub fn with_sampled_method_logging(mut self, every: std::num::NonZeroU16) -> Self {
        self.method_log = method_log::MethodLog::enabled(None, None, 1);
        self.method_log.sample_every = Some(every);
        self
    }

    /// Optional host evidence only. A missing or mismatched assignment never
    /// blocks the main operation and produces an explicitly unbound trace.
    pub fn with_development_logging(
        mut self,
        mirror: Option<&std::path::Path>,
        scope: &ScopeBinding,
        task: &Assignment,
    ) -> Self {
        let binding = self.assignment(scope, task);
        let attempt = binding.as_ref().map_or(1, |_| task.attempt as u32);
        self.method_log = method_log::MethodLog::enabled(mirror, binding, attempt);
        self
    }

    fn assignment(&self, scope: &ScopeBinding, task: &Assignment) -> Option<String> {
        let client = self.binding.observation_client()?;
        let owner = &task.owner;
        if self.binding.scope != scope.scope
            || self.binding.principal != scope.session.principal
            || task.scope != scope.canonical_scope
            || owner.principal.as_str() != scope.session.principal
            || owner.workspace.as_str() != scope.scope["workspace_id"]
            || owner.project.as_str() != scope.scope["project_id"]
            || owner.binding.as_str() != scope.session.connection_id
            || owner.binding.as_str() != scope.scope["binding_id"]
            || owner.client_owner.as_str() != scope.session.session_id
            || u32::try_from(task.attempt).is_err()
        {
            return None;
        }
        ObservationContext::binding(task, client)
    }

    pub fn with_method_assignment(
        self,
        mirror: Option<&std::path::Path>,
        scope: &ScopeBinding,
        path: &std::path::Path,
    ) -> Self {
        use std::io::Read;
        let load = || {
            if !path.is_absolute() {
                return None;
            }
            let file =
                crate::trusted_file::open(path, crate::trusted_file::Policy::Private).ok()?;
            let mut input = Vec::new();
            file.take(MAX_FRAME_BYTES as u64)
                .read_to_end(&mut input)
                .ok()?;
            if input.len() >= MAX_FRAME_BYTES {
                return None;
            }
            serde_json::from_slice::<Assignment>(&input).ok()
        };
        match load() {
            Some(task) => self.with_development_logging(mirror, scope, &task),
            None => self.with_method_logging(mirror),
        }
    }

    pub fn dropped_observations(&self) -> u64 {
        self.method_log.dropped()
    }

    fn logged_handle(&mut self, frame: &[u8], trace: &method_log::Trace) -> Option<Value> {
        let span = trace.enter(Operation::Handle);
        let response = self.dispatch(frame, span.trace());
        span.response(response.as_ref());
        response
    }

    fn dispatch(&mut self, frame: &[u8], trace: &method_log::Trace) -> Option<Value> {
        if frame.len().saturating_add(1) > self.limits.inbound_bytes() {
            return Some(rpc_error(Value::Null, -32000, "Request limit exceeded"));
        }
        let value = match decode::decode(frame) {
            Ok(value) => value,
            Err(_) => return Some(rpc_error(Value::Null, -32700, "Parse error")),
        };
        if !security::credential_free(&value) {
            // Do not echo request IDs or retain credential-bearing notifications.
            return value
                .get("id")
                .map(|_| rpc_error(Value::Null, -32600, "Invalid Request"));
        }
        let id = value.get("id").cloned();
        if !params_object(
            &value,
            &["jsonrpc", "id", "method", "params"],
            &["jsonrpc", "method"],
        ) || value["jsonrpc"] != "2.0"
            || !value["method"].is_string()
            || id.as_ref().is_some_and(|id| !request_id(id))
            || value
                .get("params")
                .is_some_and(|params| !params.is_object())
        {
            return Some(rpc_error(Value::Null, -32600, "Invalid Request"));
        }
        let method = value["method"].as_str().unwrap();
        let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
        let Some(id) = id else {
            if method == "notifications/initialized"
                && self.phase == Phase::Initializing
                && params_object(&params, &[], &[])
            {
                self.phase = Phase::Ready;
            }
            // Cancellation reasons are never retained. Inline requests are already
            // complete by the time a cancellation notification is consumed.
            return None;
        };
        if self.phase == Phase::Closed {
            return None;
        }
        if self.seen.len() >= self.limits.requests {
            self.phase = Phase::Closed;
            return Some(rpc_error(id, -32000, "Request limit exceeded"));
        }
        if !self.seen.insert(id.to_string()) {
            return Some(rpc_error(id, -32600, "Invalid Request"));
        }
        if method == "initialize" {
            return Some(trace.observe(Operation::Dispatch, || self.initialize(id, &params)));
        }
        if method == "ping" {
            return Some(if params_object(&params, &[], &[]) {
                result(id, json!({}))
            } else {
                rpc_error(id, -32602, "Invalid params")
            });
        }
        if self.phase != Phase::Ready {
            return Some(rpc_error(id, -32000, "Session not initialized"));
        }
        let response = match method {
            "tools/list"
                if params_object(&params, &["cursor", "_meta"], &[])
                    && params.get("cursor").is_none()
                    && params.get("_meta").is_none_or(Value::is_object) =>
            {
                let mut tools = contracts::tools();
                if self.application.session_v2_enabled() {
                    tools
                        .as_array_mut()
                        .unwrap()
                        .extend(gateway_application::sessions::boundary::tools());
                }
                if self.application.text_enabled() {
                    tools
                        .as_array_mut()
                        .unwrap()
                        .push(crate::natural_language::tool());
                }
                result(id, json!({"tools":tools}))
            }
            "resources/list"
                if params_object(&params, &["cursor", "_meta"], &[])
                    && params.get("cursor").is_none()
                    && params.get("_meta").is_none_or(Value::is_object) =>
            {
                let resources: Vec<Value> = ["catalog", "common.schema.json", "request.schema.json", "response.schema.json", "resource.schema.json", "catalog.schema.json"].iter()
                    .map(|name| json!({"uri":format!("cg://contracts/1.0/{name}"),"name":name,"mimeType":"application/json"})).collect();
                let mut resources = resources;
                if self.application.session_v2_enabled() {
                    resources.extend(["catalog", "common.schema.json", "request.schema.json", "response.schema.json", "resource.schema.json", "catalog.schema.json"].iter()
                    .map(|name|json!({"uri":format!("cg://contracts/2.0/{name}"),"name":name,"mimeType":"application/json"})));
                }
                resources.push(json!({"uri":"cg://runtime/health","name":"Local runtime health","mimeType":"application/json"}));
                result(id, json!({"resources":resources}))
            }
            "resources/templates/list"
                if params_object(&params, &["_meta"], &[])
                    && params.get("_meta").is_none_or(Value::is_object) =>
            {
                let catalog = contracts::artifact("catalog").unwrap();
                let mut templates: Vec<_> = catalog["resources"].as_array().unwrap().iter()
                    .filter(|resource| resource["kind"] == "template")
                    .map(|resource| json!({"uriTemplate":resource["uri"],"name":resource["uri"],"mimeType":"application/json"}))
                    .collect();
                if self.application.session_v2_enabled() {
                    templates.push(
                        json!({"uriTemplate":gateway_application::sessions::result::URI_TEMPLATE,
                        "name":"Session result","mimeType":"application/json"}),
                    );
                }
                result(id, json!({"resourceTemplates":templates}))
            }
            "tools/call" => self.call(id, &params, trace),
            "resources/read" => trace.observe(Operation::Dispatch, || self.read(id, &params)),
            "tools/list" | "resources/list" | "resources/templates/list" => {
                rpc_error(id, -32602, "Invalid params")
            }
            _ => rpc_error(id, -32601, "Method not found"),
        };
        Some(response)
    }

    fn initialize(&mut self, id: Value, params: &Value) -> Value {
        if self.phase != Phase::New {
            return rpc_error(id, -32600, "Invalid Request");
        }
        if !params_object(
            params,
            &["protocolVersion", "capabilities", "clientInfo", "_meta"],
            &["protocolVersion", "capabilities", "clientInfo"],
        ) || !params["capabilities"].is_object()
            || !params["clientInfo"].is_object()
        {
            self.phase = Phase::Closed;
            return rpc_error(id, -32602, "Invalid params");
        }
        let Some(protocol) = params["protocolVersion"]
            .as_str()
            .filter(|version| SUPPORTED_PROTOCOL_VERSIONS.contains(version))
        else {
            self.phase = Phase::Closed;
            return rpc_error(id, -32602, "Unsupported protocol version");
        };
        if params["clientInfo"]["name"] != self.binding.client_name
            || params["clientInfo"]["version"] != self.binding.client_version
            || self.binding.principal.is_empty()
        {
            self.phase = Phase::Closed;
            return rpc_error(id, -32000, "Client admission denied");
        }
        self.phase = Phase::Initializing;
        result(
            id,
            json!({"protocolVersion":protocol,"capabilities":{"tools":{},"resources":{}},
            "serverInfo":{"name":"cognitive-gateway","version":env!("CARGO_PKG_VERSION")},
            "instructions":"Contract discovery is available. Application tools delegate to the shared CG facade and require admitted host services; scoped resources require an admitted workspace host."}),
        )
    }

    fn call(&self, id: Value, params: &Value, trace: &method_log::Trace) -> Value {
        let tool = trace.enter(Operation::Tool);
        let response = self.execute_tool(id, params, tool.trace());
        tool.response(Some(&response));
        response
    }

    fn execute_tool(&self, id: Value, params: &Value, trace: &method_log::Trace) -> Value {
        if !params_object(
            params,
            &["name", "arguments", "_meta"],
            &["name", "arguments"],
        ) || !params["name"].is_string()
            || !params["arguments"].is_object()
        {
            return rpc_error(id, -32602, "Invalid params");
        }
        let mut catalog = contracts::artifact("catalog").unwrap();
        if self.application.session_v2_enabled() {
            catalog["tools"].as_array_mut().unwrap().extend(
                gateway_application::sessions::boundary::artifact("catalog").unwrap()["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .cloned(),
            );
        }
        if self.application.text_enabled() {
            catalog["tools"].as_array_mut().unwrap().push(json!({"name":crate::natural_language::TOOL,"operation":crate::natural_language::OPERATION}));
        }
        let Some(tool) = catalog["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == params["name"])
        else {
            return rpc_error(id, -32602, "Invalid params");
        };
        let request = &params["arguments"];
        let v2 = tool["name"].as_str().unwrap().ends_with("_v2");
        let failure = |code| {
            if v2 {
                gateway_application::sessions::boundary::failure(code)
            } else {
                contracts::failure(code)
            }
        };
        let common = contracts::artifact("common.schema.json").unwrap();
        let envelope = if request["schema_version"] != if v2 { "2.0" } else { "1.0" } {
            failure("CG_UNSUPPORTED_VERSION")
        } else if request["schema_version"] == "1.0"
            && request["operation"] == tool["operation"]
            && contracts::valid(
                request,
                &contracts::artifact("request.schema.json").unwrap(),
                &common,
            )
            && request["scope"] != self.binding.scope
        {
            contracts::failure("CG_SCOPE_DENIED")
        } else {
            let facade = trace.enter(Operation::Facade);
            let envelope = match &self.context {
                Some(context) => self.application.execute_with_context(
                    tool["operation"].as_str().unwrap(),
                    request,
                    context,
                ),
                None => self
                    .application
                    .execute(tool["operation"].as_str().unwrap(), request),
            };
            if facade.enabled() {
                let class = runtime::envelope_class(&envelope);
                let outcome = if class == runtime::FailureClass::None && envelope["status"] != "ok"
                {
                    Outcome::Unknown
                } else {
                    method_log::classify(&envelope, class)
                };
                facade.finish(outcome);
            }
            envelope
        };
        let check = trace.enter(Operation::OutputCheck);
        let envelope = if runtime::bounded_json(&envelope, self.limits.outbound_bytes() / 2)
            .is_err()
        {
            check.finish(Outcome::Validation);
            failure("CG_LIMIT_EXCEEDED")
        } else if security::credential_free(&envelope)
            && (envelope["result"]["canonical_result"]["kind"] != "document"
                || (security::inline_allowed(&envelope["result"]["canonical_result"]["document"])
                    && !envelope["provenance"].as_array().is_some_and(|entries| {
                        entries.iter().any(|p| p["sensitivity"] == "SECRET")
                    })))
            && security::inline_allowed(&envelope["result"])
        {
            check.finish(Outcome::Returned);
            envelope
        } else {
            check.finish(Outcome::Denied);
            failure("CG_SENSITIVITY_DENIED")
        };
        result(
            id,
            json!({"structuredContent":envelope,"content":[{"type":"text","text":envelope.to_string()}],"isError":envelope["status"] != "ok"}),
        )
    }

    fn read(&self, id: Value, params: &Value) -> Value {
        if !params_object(params, &["uri", "_meta"], &["uri"]) || !params["uri"].is_string() {
            return rpc_error(id, -32602, "Invalid params");
        }
        let uri = params["uri"].as_str().unwrap();
        if uri == "cg://runtime/health" {
            return result(
                id,
                json!({"contents":[{"uri":uri,"mimeType":"application/json","text":self.health().to_string()}]}),
            );
        }
        if let Some(artifact) = uri
            .strip_prefix("cg://contracts/1.0/")
            .and_then(contracts::artifact)
        {
            return result(
                id,
                json!({"contents":[{"uri":uri,"mimeType":"application/json","text":artifact.to_string()}]}),
            );
        }
        if self.application.session_v2_enabled()
            && let Some(artifact) = uri
                .strip_prefix("cg://contracts/2.0/")
                .and_then(gateway_application::sessions::boundary::artifact)
        {
            return result(
                id,
                json!({"contents":[{"uri":uri,"mimeType":"application/json","text":artifact.to_string()}]}),
            );
        }
        let parts: Vec<_> = uri.splitn(13, '/').collect();
        if parts.get(8) == Some(&"sessions")
            && self.application.session_v2_enabled()
            && let Ok(document) = self
                .application
                .read_session_result(uri, self.context.as_ref())
            && runtime::bounded_json(&document, self.limits.outbound_bytes() / 2).is_ok()
            && security::credential_free(&document)
            && security::inline_allowed(&document)
        {
            return result(
                id,
                json!({"contents":[{"uri":uri,"mimeType":"application/json","text":document.to_string()}]}),
            );
        }
        if parts.len() == 12
            && parts[..3] == ["cg:", "", "workspaces"]
            && parts[4] == "projects"
            && parts[6] == "bindings"
            && parts[8] == "references"
            && [parts[3], parts[5], parts[7], parts[9], parts[10]]
                .iter()
                .all(|p| contracts::token(p))
        {
            let scope =
                json!({"workspace_id":parts[3],"project_id":parts[5],"binding_id":parts[7]});
            if scope == self.binding.scope {
                let resource = match &self.context {
                    Some(context) => self
                        .application
                        .read_with_context(&scope, parts[9], parts[10], parts[11], context),
                    None => self
                        .application
                        .read_resource(&scope, parts[9], parts[10], parts[11]),
                };
                if let Ok(resource) = resource
                    && runtime::bounded_json(&resource, self.limits.outbound_bytes() / 2).is_ok()
                    && security::credential_free(&resource)
                    && security::inline_allowed(&resource["document"])
                    && !resource["provenance"]
                        .as_array()
                        .is_some_and(|entries| entries.iter().any(|p| p["sensitivity"] == "SECRET"))
                {
                    return result(
                        id,
                        json!({"contents":[{"uri":uri,"mimeType":"application/json","text":resource.to_string()}]}),
                    );
                }
            }
        }
        // All rejections hide source existence and rejected URI content.
        let mut error = rpc_error(id, -32001, "Resource unavailable");
        error["error"]["data"] = contracts::failure("CG_SCOPE_DENIED")["diagnostics"][0].clone();
        error
    }

    /// Select only the stderr diagnostic projection after configuring method traces.
    pub fn set_diagnostic_format(&mut self, format: DiagnosticFormat) {
        self.method_log.format = format;
    }

    pub fn serve(
        &mut self,
        transport: &mut impl Transport,
        read_timeout: Duration,
        write_timeout: Duration,
    ) -> Result<(), TransportError> {
        self.method_log.start(None);
        let outcome = self.bounded_serve(transport, read_timeout, write_timeout);
        self.phase = Phase::Closed;
        if let Err(error) = &outcome {
            self.method_log.transport_failure(*error);
            self.method_log.transport_closed();
        }
        self.method_log.flush();
        outcome
    }
}

#[cfg(test)]
mod tests;
