//! Private launcher admission. Only a validated submission may request a session.
use super::*;
use crate::local_inference::HttpLocalInferenceAdapter;
use gateway_application::{
    codex::{FacadeError, RequestContext, ScopeBinding, contracts, security},
    natural_language::{Outcome, Submission},
    sessions::{RequestedExecution, SessionSnapshot},
};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const TOOL: &str = "cg_text_submit_v1";
pub(crate) const OPERATION: &str = "text.submit";
pub(crate) fn tool() -> Value {
    json!({"name":TOOL,"description":"Interpret a captured request. Set start_session to true only to start a registered read-only session.",
        "inputSchema":{"type":"object","additionalProperties":false,
        "required":["schema_version","operation","scope","input"],
        "properties":{"start_session":{"type":"boolean"},"schema_version":{"const":"1.0"},"operation":{"const":OPERATION},
        "scope":gateway_application::codex::contracts::artifact("common.schema.json").unwrap()["$defs"]["scope"],
        "input":{"type":"object","additionalProperties":false,
        "required":["version","scope","command_id","correlation_id","capture_digest","text"],
        "properties":{"version":{"const":"1.0"},"scope":{"type":"string","maxLength":128},
        "command_id":{"type":"string","maxLength":128,"pattern":"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$"},
        "correlation_id":{"type":"string","maxLength":128,"pattern":"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$"},
        "capture_digest":{"type":"string","pattern":"^[a-f0-9]{64}$"},
        "text":{"type":"string","minLength":1,"maxLength":4096}}}}}})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    start_session: bool,
    schema_version: String,
    operation: String,
    scope: Value,
    input: Submission,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Admission {
    capture: InterpretationContextData,
    cgsl: String,
    approval_digest: ContentDigest,
    model: Option<Model>,
    ordinary_model: Option<Model>,
    ordinary_focus: Option<OrdinaryFocus>,
    ordinary_turn: Option<OrdinaryTurn>,
    #[serde(skip)]
    focus_active: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrdinaryTurn {
    request: ContentDigest,
    input: ContentDigest,
    turn_id: Option<ReferenceId>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrdinaryFocus {
    // Provided only by the private per-turn admission, never by prompt JSON.
    binding: ContentDigest,
    input: ContentDigest,
    target: ReferenceId,
    issued: UnixTimestamp,
    expires: UnixTimestamp,
    restrictions: Vec<String>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    port: std::num::NonZeroU16,
    pin: ModelPin,
}

fn now() -> Result<UnixTimestamp, FacadeError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FacadeError::StaleRevision)?
        .as_secs();
    Ok(UnixTimestamp::new(seconds as i64))
}

fn delivery_failure(status: &str, reason: &str) -> Value {
    json!({"version":"1.0", "outcome":{"status":status,"reason":reason}})
}

fn delivery_rejection(reason: Rejection) -> Value {
    use Rejection::*;
    match reason {
        AmbiguousInput => delivery_failure("clarification", "ambiguous_target"),
        UnsupportedIntent => delivery_failure("unsupported", "unsupported_intent"),
        Unavailable => delivery_failure("unavailable", "service_unavailable"),
        ResourceLimit => delivery_failure("unavailable", "resource_limit"),
        BindingMismatch | InvalidContext => delivery_failure("rejected", "binding_mismatch"),
        InvalidText | UnsupportedVersion => delivery_failure("rejected", "invalid_input"),
        InvalidMeaning | Conflict => delivery_failure("rejected", "invalid_meaning"),
    }
}

impl Admission {
    /// Only a digest miss may use the separate opt-in proposal path.
    /// Never retry an exact submission following rejection or failure.
    pub(crate) fn describe(
        &self,
        text: &str,
        binding: &ScopeBinding,
        ctx: &RequestContext,
        current: impl Fn() -> Result<(), FacadeError>,
        submit: impl FnOnce(&Value) -> Value,
    ) -> Option<Value> {
        let captured = &self.capture.binding;
        if text.len() > 4096 || captured.scope != binding.canonical_scope {
            return None;
        }
        let digest = format!("{:x}", Sha256::digest(text));
        // Never reuse exact credentials on a shared origin, even if the
        // mapping changed between the hook's selection and local admission.
        let ordinary = std::env::var("CG_PROMPT_ORDINARY").as_deref() == Ok("1");
        let exact = digest == captured.input.digest.as_str();
        if ordinary == exact {
            return None;
        }
        if ordinary {
            let model = self.ordinary_model.as_ref()?;
            let stale = || {
                self.delivery_turn()
                    .map(|_| delivery_rejection(Rejection::BindingMismatch))
            };
            if current().is_err() {
                return stale();
            }
            let result = self.ordinary(text, digest, model, binding, ctx);
            return if current().is_ok() { result } else { stale() };
        }
        let context = InterpretationContext::admit(self.capture.clone(), self, now().ok()?).ok()?;
        let response = submit(&json!({
            "schema_version":"1.0", "operation":OPERATION, "start_session":false, "scope":binding.scope,
            "input":{"version":"1.0", "scope":binding.canonical_scope, "command_id":captured.request,
                     "correlation_id":"codex-prompt", "capture_digest":context.digest(), "text":text}
        }));
        let outcome = &response["result"]["outcome"];
        match outcome["status"].as_str() {
            Some("validated") if response["status"] == "ok" => {
                let host = GroundedHost::<_, HttpLocalInferenceAdapter>::configured(
                    self,
                    None,
                    &[self.cgsl.as_bytes()],
                )
                .ok()?;
                let data = host.shapes.first()?.data();
                let revision = host.revision(captured, data.task_type);
                if outcome["revision"] != revision.as_str() {
                    return None;
                }
                Some(json!({"status":"validated", "action":data.task_type,
                    "subject_kind":data.target.kind, "revision":revision}))
            }
            Some("clarification") => Some(json!({"status":"clarification"})),
            _ => Some(json!({"status":"unverified"})),
        }
    }

    fn admit_focus(&mut self, at: UnixTimestamp) -> Option<()> {
        let Some(focus) = &self.ordinary_focus else {
            return Some(());
        };
        let capture = &mut self.capture;
        if self.model.is_some()
            || capture.binding.conversation.is_some()
            || focus.input != capture.binding.input.digest
            || at < focus.issued
            || at >= focus.expires
            || focus
                .expires
                .seconds()
                .checked_sub(focus.issued.seconds())?
                > 300
            || focus.expires > capture.expires_at
            || focus.restrictions.len() > 2
        {
            return None;
        }
        let mut matches = capture
            .aliases
            .iter()
            .filter(|a| a.label.as_str() == focus.target.as_str());
        let alias = matches.next()?;
        let InterpretationValue::Target(target) = &alias.fact.value else {
            return None;
        };
        if matches.next().is_some()
            || alias.kind != TargetKind::Artifact
            || target.reference.id.as_str() != focus.target.as_str()
            || alias.fact.source != target.reference
            || alias.fact.valid_until < focus.expires
            || !capture.permitted_sources.iter().any(|s| {
                s.source == alias.fact.source
                    && s.tier == alias.fact.tier
                    && alias.fact.quality.trust() == s.trust
                    && alias.fact.quality.sensitivity() <= s.sensitivity_ceiling
            })
        {
            return None;
        }
        let pin = InterpretationPin {
            id: ReferenceId::new("ordinary-conversation").ok()?,
            contract: ReferenceId::new("cg.conversation").ok()?,
            digest: focus.binding.clone(),
            ..capture.binding.host_basis.clone()
        };
        let mut fact = alias.fact.clone();
        fact.id = ReferenceId::new("ordinary-focus").ok()?;
        fact.provenance = Provenance::new(
            ProvenanceId::new("ordinary-focus").ok()?,
            SourceKind::Caller,
            SourceId::new(pin.id.as_str()).ok()?,
            pin.digest.as_str(),
        )
        .ok()?;
        fact.source = pin.clone();
        fact.tier = InterpretationTier::ConversationFocus;
        fact.valid_until = focus.expires;
        capture.binding.conversation = Some(pin.clone());
        capture.basis_refs.push(pin);
        capture.relevant_facts.push(fact);
        self.focus_active = true;
        Some(())
    }

    fn ordinary_context(
        &self,
        digest: String,
        at: UnixTimestamp,
    ) -> Option<(Self, InterpretationContext, candidate::CandidateProfile)> {
        InterpretationContext::admit(self.capture.clone(), self, at).ok()?;
        let shapes = GroundedHost::<_, HttpLocalInferenceAdapter>::configured(
            self,
            None,
            &[self.cgsl.as_bytes()],
        )
        .ok()?;
        let data = shapes.shapes.first()?.data();
        let profile = candidate::CandidateProfile {
            kind: data.target.kind,
            output: data.output_contract.clone(),
        };
        // Discard previous utterance evidence. Only project aliases may be
        // reused, with their original pins, scope and expiration intact.
        let mut host = self.clone();
        let capture = &mut host.capture;
        let old = &capture.binding.input;
        capture.aliases.retain(|a| {
            a.fact.source != *old
                && matches!(
                    a.fact.tier,
                    InterpretationTier::VerifiedMemory | InterpretationTier::RetrievedEvidence
                )
        });
        if capture.aliases.iter().any(|a| a.fact.valid_until <= at) {
            return None;
        }
        capture.relevant_facts.clear();
        capture.temporal_anchors.clear();
        let pin = capture.basis_refs.iter_mut().find(|p| **p == *old)?;
        // The private hook reserves a session/turn once. Match this
        // invocation separately from the input pin before contacting Qwen.
        capture.binding.request = match (&self.ordinary_turn, std::env::var("CG_PROMPT_REQUEST")) {
            (Some(turn), Ok(request))
                if turn.request.as_str() == request && turn.input.as_str() == digest =>
            {
                ReferenceId::new(format!("ordinary-{request}")).ok()?
            }
            (None, Err(std::env::VarError::NotPresent)) if self.ordinary_focus.is_none() => {
                // Legacy direct callers can only receive unvalidated proposals.
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()?
                    .as_nanos();
                ReferenceId::new(format!("ordinary-{}-{nonce}", std::process::id())).ok()?
            }
            _ => return None,
        };
        capture.binding.input.digest = ContentDigest::new(digest).ok()?;
        *pin = capture.binding.input.clone();
        host.admit_focus(at)?;
        let context = InterpretationContext::admit(host.capture.clone(), &host, at).ok()?;
        Some((host, context, profile))
    }

    fn delivery_turn(&self) -> Option<&ReferenceId> {
        self.ordinary_turn.as_ref()?.turn_id.as_ref()
    }

    fn ordinary_current(&self, context: &InterpretationContext) -> Option<()> {
        let at = now().ok()?;
        context.revalidate(self, at).ok()?;
        (!self
            .ordinary_focus
            .as_ref()
            .is_some_and(|f| at < f.issued || at >= f.expires)
            && self.capture.aliases.iter().all(|a| a.fact.valid_until > at))
        .then_some(())
    }

    fn delivery_envelope(
        &self,
        context: &InterpretationContext,
        basis: &ScopeBinding,
        outcome: Outcome,
    ) -> Option<Value> {
        let turn_id = self.delivery_turn()?;
        let Outcome::Validated {
            task,
            revision,
            capture_digest,
            input,
        } = outcome
        else {
            return None;
        };
        let binding = context.binding();
        if input != binding.input
            || capture_digest.as_str() != context.digest()
            || binding.scope != basis.canonical_scope
        {
            return None;
        }
        // Candidate fields are source-derived closed literals and admitted pins.
        // The selected target also needs an explicit inline classification.
        let target = &task.data().target;
        let mut sources = self
            .capture
            .aliases
            .iter()
            .filter(
                |a| matches!(&a.fact.value, InterpretationValue::Target(value) if value == target),
            )
            .peekable();
        let disclosed_target = sources.peek().is_some()
            && sources.all(|a| {
                a.fact.quality.sensitivity() <= SensitivityClass::Normal && !a.fact.protected
            });
        let task_json: Value = serde_json::from_str(&task.to_canonical_json().ok()?).ok()?;
        if !disclosed_target
            || !security::credential_free(&task_json)
            || !security::inline_allowed(&task_json)
        {
            return Some(delivery_failure("rejected", "sensitive"));
        }
        Some(json!({"version":"1.0", "binding":{
            "turn_id":turn_id, "request_id":binding.request,
            "workspace_id":basis.scope["workspace_id"], "project_id":basis.scope["project_id"],
            "binding_id":basis.scope["binding_id"], "scope":binding.scope,
            "source_digest":input.digest, "capture_digest":capture_digest,
            "revision":revision, "task_digest":task.content_digest().ok()?
        }, "outcome":{"status":"validated", "task":task_json}}))
    }

    pub(crate) fn verify_delivery(
        &self,
        text: &str,
        envelope: &Value,
        binding: &ScopeBinding,
    ) -> Option<()> {
        self.delivery_turn()?;
        self.ordinary_model.as_ref()?;
        let digest = format!("{:x}", Sha256::digest(text));
        if text.len() > 4096 || digest == self.capture.binding.input.digest.as_str() {
            return None;
        }
        let at = now().ok()?;
        let (host, context, profile) = self.ordinary_context(digest, at)?;
        let outcome = profile
            .for_delivery(
                &host,
                &context,
                at,
                text,
                host.ordinary_focus
                    .as_ref()
                    .map(|f| f.restrictions.as_slice()),
            )
            .ok()?;
        host.ordinary_current(&context)?;
        (envelope["outcome"]["status"] == "validated"
            && host.delivery_envelope(&context, binding, outcome).as_ref() == Some(envelope))
        .then_some(())
    }

    fn ordinary(
        &self,
        text: &str,
        digest: String,
        model: &Model,
        binding: &ScopeBinding,
        ctx: &RequestContext,
    ) -> Option<Value> {
        use super::candidate::CandidateOutcome;
        let delivery = self.delivery_turn().is_some();
        let endpoint = format!("http://127.0.0.1:{}", model.port);
        if !security::credential_free(&json!({"text": text})) {
            return delivery.then(|| delivery_failure("rejected", "sensitive"));
        }
        if model.pin.id != "qwen3-1.7b-ordinary-candidate-v1"
            || std::env::var("CG_MODEL_TRUSTED_ORIGIN").ok()? != endpoint
            || std::env::var_os("CG_MODEL_TOKEN_FILE").is_none()
        {
            return delivery.then(|| delivery_failure("unavailable", "service_unavailable"));
        }
        let at = now().ok()?;
        let Some((host, context, profile)) = self.ordinary_context(digest, at) else {
            return delivery.then(|| delivery_rejection(Rejection::BindingMismatch));
        };
        let timeout = ctx
            .deadline
            .saturating_duration_since(std::time::Instant::now())
            .as_secs()
            .min(14);
        if timeout == 0 {
            return delivery.then(|| delivery_failure("unavailable", "timeout"));
        }
        let adapter = HttpLocalInferenceAdapter::new(endpoint, timeout as u32).ok()?;
        let outcome = profile.propose_turn(
            &host,
            &context,
            at,
            text,
            (&adapter, &model.pin),
            host.ordinary_focus
                .as_ref()
                .map(|f| f.restrictions.as_slice()),
        );
        if host.ordinary_current(&context).is_none() {
            return delivery.then(|| delivery_rejection(Rejection::BindingMismatch));
        }
        match outcome {
            Err(reason) if delivery => Some(delivery_rejection(reason)),
            Err(Rejection::UnsupportedIntent) => Some(json!({"status":"unsupported"})),
            Err(_) => None,
            Ok(CandidateOutcome::Advisory(hint)) => {
                let status = if hint.reference == "unspecified" {
                    "interpreted"
                } else {
                    "clarification"
                };
                Some(
                    json!({"status":status,"intent":hint.intent,"reference":hint.reference,"restrictions":hint.restrictions}),
                )
            }
            Ok(CandidateOutcome::ClarifyTarget) if delivery => {
                Some(delivery_failure("clarification", "missing_evidence"))
            }
            Ok(CandidateOutcome::ClarifyTarget) => Some(json!({"status":"clarification"})),
            Ok(CandidateOutcome::Proposed { task, basis }) => {
                let task = if self.ordinary_turn.is_some() {
                    let validation = profile.validate(
                        &host,
                        &context,
                        at,
                        text,
                        host.ordinary_focus
                            .as_ref()
                            .map(|f| f.restrictions.as_slice()),
                        (task, &basis),
                    );
                    let task = match validation {
                        Ok(outcome) if delivery => {
                            if host.ordinary_current(&context).is_none() {
                                return Some(delivery_rejection(Rejection::BindingMismatch));
                            }
                            return host.delivery_envelope(&context, binding, outcome);
                        }
                        Ok(Outcome::Validated { task, .. }) => task,
                        Err(reason) if delivery => return Some(delivery_rejection(reason)),
                        Err(Rejection::AmbiguousInput) => {
                            return Some(json!({"status":"clarification"}));
                        }
                        _ => return None,
                    };
                    context.revalidate(&host, now().ok()?).ok()?;
                    task
                } else {
                    task
                };
                let task = task.data();
                let restrictions: Vec<_> = task.inputs.iter().map(|i| i.role.as_str()).collect();
                let mut result = json!({"status":"proposed","goal":task.goal.outcome,
                    "subject_kind":task.target.kind,"restrictions":restrictions});
                if matches!(basis.decisions.as_slice(), [d] if d.selected_tier == Some(InterpretationTier::ConversationFocus))
                {
                    let name = task.target.reference.id.as_str();
                    if !matches!(name, "plan" | "process" | "projection" | "rules")
                        || name != host.ordinary_focus.as_ref()?.target.as_str()
                    {
                        return None;
                    }
                    result["focus_target"] = json!(name);
                }
                Some(result)
            }
        }
    }

    pub(crate) fn submit(
        &self,
        request: &Value,
        binding: &ScopeBinding,
        ctx: &RequestContext,
        start: impl FnOnce(
            &str,
            &SemanticTaskIR,
            &ContentDigest,
            &ReferenceId,
        ) -> Result<(SessionSnapshot, RequestedExecution), &'static str>,
        current: impl Fn() -> Result<(), FacadeError>,
    ) -> Result<Value, FacadeError> {
        // An ephemeral hook admission is never a text/session credential.
        if self.ordinary_turn.is_some() || self.ordinary_focus.is_some() {
            return Err(FacadeError::ScopeDenied);
        }
        if !security::credential_free(request) {
            return Err(FacadeError::SensitivityDenied);
        }
        let req: Request =
            serde_json::from_value(request.clone()).map_err(|_| FacadeError::InvalidInput)?;
        if req.schema_version != "1.0" || req.input.version != SchemaVersion::V1 {
            return Err(FacadeError::UnsupportedVersion);
        }
        if req.operation != OPERATION {
            return Err(FacadeError::InvalidInput);
        }
        if req.scope != binding.scope
            || req.input.scope != binding.canonical_scope
            || self.capture.binding.scope != binding.canonical_scope
        {
            return Err(FacadeError::ScopeDenied);
        }
        if req.input.text.len() > 4096 {
            return Err(FacadeError::LimitExceeded);
        }
        if !contracts::token(req.input.command_id.as_str())
            || !contracts::token(req.input.correlation_id.as_str())
        {
            return Err(FacadeError::InvalidInput);
        }
        let mut trace = json!({"contract":"cg.text-trace","version":"1.0",
            "command_id":req.input.command_id,"correlation_id":req.input.correlation_id,
            "stage":"admission","model":"not_requested","metrics":{"model_calls":0,"questions":0,"start_requests":0}});
        let process = || -> Result<Value, FacadeError> {
            current()?;
            let at = now()?;
            let capture = InterpretationContext::admit(self.capture.clone(), self, at)
                .map_err(|_| FacadeError::StaleRevision)?;
            let adapter = self
                .model
                .as_ref()
                .map(|m| {
                    let remaining = ctx
                        .deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .as_secs();
                    if remaining == 0 {
                        return Err(FacadeError::Timeout);
                    }
                    HttpLocalInferenceAdapter::new(
                        format!("http://127.0.0.1:{}", m.port),
                        remaining.min(30) as u32,
                    )
                    .map(|a| (a, m.pin.clone()))
                    .map_err(|_| FacadeError::InvalidInput)
                })
                .transpose()?;
            let host = GroundedHost::configured(
                self,
                adapter.as_ref().map(|(a, p)| (a, p.clone())),
                &[self.cgsl.as_bytes()],
            )
            .map_err(|_| FacadeError::InvalidInput)?;
            let lookup = CapturedInterpretationLookup::default();
            ctx.check()?;
            let text = req.input.text.clone();
            let response = CompletenessValidator {
                resolver: DeterministicInterpretationResolver {
                    host: &host,
                    registry: &lookup,
                    project: &lookup,
                },
            }
            .submit_text(&capture, req.input, at, None);
            let model = host
                .inference
                .get()
                .copied()
                .unwrap_or(InferenceStatus::NotRequested);
            trace["model"] = json!(model);
            trace["metrics"]["model_calls"] = json!(u8::from(matches!(
                model,
                InferenceStatus::Unavailable
                    | InferenceStatus::InvalidResponse
                    | InferenceStatus::PinVerified
            )));
            trace["stage"] = json!("revalidation");
            current()?;
            capture
                .revalidate(self, now()?)
                .map_err(|_| FacadeError::StaleRevision)?;
            trace["stage"] = json!("interpretation");
            // Never serialize the annotation, task, prompt, pins or question bodies.
            let outcome = match response.outcome {
                Outcome::Validated { task, revision, .. } => {
                    trace["stage"] = json!("ir");
                    trace["semantic_revision"] = json!(revision);
                    if req.start_session {
                        trace["stage"] = json!("session");
                        trace["metrics"]["start_requests"] = json!(1);
                        match start(&text, &task, &revision, &response.command_id) {
                            Ok((session, execution)) => {
                                session_trace(&mut trace, &binding.scope, &session, execution);
                                json!({"status":"started","session":{"id":session.session,"revision":session.revision,"state":session.state}})
                            }
                            Err(code) => return Ok(start_failure(code)),
                        }
                    } else {
                        json!({"status":"validated","revision":revision})
                    }
                }
                Outcome::Clarification { questions, .. } => {
                    trace["metrics"]["questions"] = json!(questions.len());
                    let reasons: Vec<_> = questions
                        .iter()
                        .take(4)
                        .map(|q| q.reason.diagnostic_code())
                        .collect();
                    json!({"status":"clarification","reasons":reasons})
                }
                Outcome::Rejected { reason } => {
                    json!({"status":"rejected","reason":reason})
                }
            };
            Ok(
                json!({"schema_version":"1.0","status":if outcome["status"]=="rejected" {"rejected"}else{"ok"},
            "result":{"version":response.version,"command_id":response.command_id,"correlation_id":response.correlation_id,"outcome":outcome}}),
            )
        };
        let mut envelope = process().unwrap_or_else(|e| contracts::failure(e.code()));
        let outcome = &envelope["result"]["outcome"];
        trace["status"] = outcome.get("status").unwrap_or(&envelope["status"]).clone();
        trace["reason"] = outcome
            .get("reason")
            .or_else(|| outcome["reasons"].get(0))
            .unwrap_or(&envelope["diagnostics"][0]["code"])
            .clone();
        if security::credential_free(&trace) && security::inline_allowed(&trace) {
            envelope["trace"] = trace;
        }
        Ok(envelope)
    }
}

fn session_trace(
    trace: &mut Value,
    scope: &Value,
    session: &SessionSnapshot,
    execution: RequestedExecution,
) {
    // Query by the original command, so the owner can verify the link even
    // after a later continue or approval moves the session forward.
    trace["inspect"] = json!({
        "schema_version":"2.0", "operation":"session.inspect", "scope":scope,
        "correlation":{"request_id":trace["correlation_id"]},
        "execution":{"operating_mode":execution.mode,"execution_profile":execution.profile},
        "input":{"command_id":trace["command_id"]}
    });
    trace["session"] = json!({
        "id":session.session, "run":session.run, "revision":session.revision,
        "state":session.state, "dispatch_knowledge":session.dispatch_knowledge
    });
}

// The v1 diagnostic catalog is closed. Session-only errors must not reach
// contracts::failure, which assumes a registered v1 code.
fn start_failure(code: &'static str) -> Value {
    match code {
        "CG_SESSION_UNAVAILABLE"
        | "CG_STORAGE_UNAVAILABLE"
        | "CG_INVALID_INTERACTION"
        | "CG_EXPIRED_INTERACTION" => {
            json!({"schema_version":"1.0","status":"error","diagnostics":[{"code":code}]})
        }
        _ => contracts::failure(code),
    }
}

impl InterpretationHost for Admission {
    fn authenticate(&self, b: &InterpretationBinding) -> Result<(), InterpretationError> {
        (b == &self.capture.binding)
            .then_some(())
            .ok_or(InterpretationError::Admission)
    }
    fn validate_basis(&self, p: &InterpretationPin, _: UnixTimestamp) -> bool {
        self.capture.basis_refs.contains(p)
    }
    fn validate_projection(&self, data: &InterpretationContextData) -> bool {
        data == &self.capture
    }
    fn validate_fact(
        &self,
        f: &InterpretationFact,
        _: UnixTimestamp,
    ) -> Result<(), SemanticGapReason> {
        if !now().is_ok_and(|time| time < f.valid_until) {
            return Err(SemanticGapReason::StaleReference);
        }
        (self.capture.relevant_facts.contains(f)
            || self.capture.aliases.iter().any(|a| &a.fact == f))
        .then_some(())
        .ok_or(SemanticGapReason::InvalidReference)
    }
    fn validate_query(&self, b: &InterpretationBinding, q: &InterpretationQuery) -> bool {
        self.authenticate(b).is_ok()
            && q.field.to_string() == "target"
            && (matches!(
                q.expression,
                ReferenceExpression::Entity(EntityQuery::Alias { .. })
            ) || (self.focus_active && matches!(q.expression, ReferenceExpression::Focus)))
    }
}
impl CompletenessHost for Admission {
    fn validate_requirements(
        &self,
        b: &InterpretationBinding,
        _: &ContentDigest,
        fields: &[SemanticField],
    ) -> bool {
        matches!(fields, [f] if f.requirement == SemanticFieldRequirement::Mandatory && self.validate_query(b, &f.query))
    }
}
impl SemanticReferenceValidator for Admission {
    fn validate(
        &self,
        _: &SemanticTaskData,
        r: &SemanticReferenceBinding,
    ) -> Result<(), ValidationError> {
        self.capture
            .basis_refs
            .iter()
            .any(|p| {
                p.scope == r.scope
                    && p.id.as_str() == r.id
                    && p.contract == r.contract
                    && p.contract_version == r.contract_version
                    && p.revision == r.revision
                    && p.digest == r.digest
            })
            .then_some(())
            .ok_or(ValidationError::InvalidStateCombination {
                reason: "unadmitted reference",
            })
    }
}
impl SemanticProposalHost for Admission {
    fn validate_meaning(&self, t: &SemanticTaskIR, b: &CompletenessResult) -> bool {
        b.is_complete()
            && matches!(b.decisions.as_slice(), [d] if d.resolution.require_resolved() == Ok(&InterpretationValue::Target(t.data().target.clone())))
    }
    fn validate_permissions(&self, t: &SemanticTaskIR, _: &CompletenessResult) -> bool {
        t.data().capability_requirements.is_empty() && t.data().process.is_none()
    }
}
impl UtteranceAuthority for Admission {
    fn confirms(&self, b: &InterpretationBinding, text: &str, canonical: &str) -> bool {
        // An operator attests the exact tuple independently of model output.
        let Ok(bytes) = serde_json::to_vec(&(b, text, canonical)) else {
            return false;
        };
        self.authenticate(b).is_ok()
            && format!("{:x}", Sha256::digest(text)) == b.input.digest.as_str()
            && format!("{:x}", Sha256::digest(bytes)) == self.approval_digest.as_str()
    }
}

impl Admission {
    /// Rebuild the operator-approved task without new inference. Admission
    /// fixes one shape, the exact utterance and the entire scoped capture.
    pub(crate) fn artifact_input(
        &self,
        text: &str,
        plan: &gateway_application::sessions::RecordRef,
    ) -> Result<(SemanticTaskIR, ContentDigest, ContentDigest), FacadeError> {
        let context = InterpretationContext::admit(self.capture.clone(), self, now()?)
            .map_err(|_| FacadeError::StaleRevision)?;
        let host = GroundedHost::<_, HttpLocalInferenceAdapter>::configured(
            self,
            None,
            &[self.cgsl.as_bytes()],
        )
        .map_err(|_| FacadeError::InvalidInput)?;
        let task = &host.shapes[0];
        let binding = context.binding();
        let at = now()?;
        // A live capture can outlast an individual target fact.
        let mut targets = self
            .capture
            .aliases
            .iter()
            .map(|a| &a.fact)
            .chain(&self.capture.relevant_facts)
            .filter(
                |f| matches!(&f.value, InterpretationValue::Target(t) if t == &task.data().target),
            )
            .peekable();
        if targets.peek().is_none()
            || targets.any(|f| self.validate_fact(f, at).is_err())
            || !self.confirms(
                binding,
                text,
                &task
                    .to_canonical_json()
                    .map_err(|_| FacadeError::InvalidInput)?,
            )
            || binding.host_basis.digest.as_str() != plan.digest().trim_start_matches("sha256:")
            || binding.task.as_ref().is_none_or(|t| t.id != task.data().id)
        {
            return Err(FacadeError::StaleRevision);
        }
        Ok((
            task.clone(),
            host.revision(binding, task.data().task_type),
            ContentDigest::new(context.digest()).map_err(|_| FacadeError::InvalidInput)?,
        ))
    }
}

impl gateway_application::semantic_planning::SemanticPlanningHost for Admission {
    fn validate_source(
        &self,
        task: &SemanticTaskIR,
        source: &DeclarativeContextSituationDocument,
        capabilities: &gateway_application::PlanningCapabilitySnapshot,
    ) -> Result<(), ValidationError> {
        // The launcher authenticates the complete source and capability
        // fingerprint via the registered Intent before accepting this mapping.
        if self.capture.binding.scope == task.data().target.reference.scope
            && capabilities.identity().strip_prefix("sha256:")
                == Some(self.capture.binding.host_basis.digest.as_str())
            && source
                .intent()
                .is_some_and(|i| Some(i.desired_state()) == task.data().desired_state.as_ref())
        {
            Ok(())
        } else {
            Err(ValidationError::InvalidStateCombination {
                reason: "unregistered semantic source",
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_application::sessions::content_reference;

    #[test]
    fn only_a_current_unique_artifact_can_supply_ordinary_focus() {
        let mut capture: InterpretationContextData = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/interpretation-v1/alias.json"
        ))
        .unwrap();
        capture.binding.conversation = None;
        capture.relevant_facts.clear();
        capture.aliases.truncate(1);
        let a = &mut capture.aliases[0];
        a.kind = TargetKind::Artifact;
        a.label = NonEmptyText::new("projection").unwrap();
        a.fact.source.id = ReferenceId::new("projection").unwrap();
        a.fact.value = InterpretationValue::Target(SemanticTarget {
            kind: a.kind,
            reference: a.fact.source.clone(),
        });
        capture.permitted_sources[0].source = a.fact.source.clone();
        capture.basis_refs.push(a.fact.source.clone());
        let focus = OrdinaryFocus {
            input: capture.binding.input.digest.clone(),
            binding: ContentDigest::new("b".repeat(64)).unwrap(),
            target: a.fact.source.id.clone(),
            issued: UnixTimestamp::new(101),
            expires: UnixTimestamp::new(150),
            restrictions: vec!["no-push".into()],
        };
        let host = Admission {
            capture,
            approval_digest: ContentDigest::new("0".repeat(64)).unwrap(),
            cgsl: String::new(),
            model: None,
            ordinary_model: None,
            ordinary_focus: Some(focus),
            ordinary_turn: None,
            focus_active: false,
        };
        let at = UnixTimestamp::new(102);
        for time in [100, 150] {
            assert!(host.clone().admit_focus(UnixTimestamp::new(time)).is_none());
        }
        let mut other = host.clone();
        other.capture.binding.input.digest = ContentDigest::new("c".repeat(64)).unwrap();
        assert!(other.admit_focus(at).is_none());
        let mut revoked = host.clone();
        revoked.capture.permitted_sources.clear();
        assert!(revoked.admit_focus(at).is_none());
        let mut ambiguous = host.clone();
        ambiguous
            .capture
            .aliases
            .push(host.capture.aliases[0].clone());
        assert!(ambiguous.admit_focus(at).is_none());
        let query = target_expression(
            &host.capture.binding,
            TargetKind::Artifact,
            (5, 8),
            ReferenceExpression::Focus,
        )
        .unwrap();
        assert!(!host.validate_query(&host.capture.binding, &query));
        let mut current = host;
        current.admit_focus(at).unwrap();
        assert!(current.validate_query(&current.capture.binding, &query));
        assert_eq!(
            current.capture.relevant_facts[0].tier,
            InterpretationTier::ConversationFocus
        );
        assert_eq!(
            current.capture.relevant_facts[0].value,
            current.capture.aliases[0].fact.value
        );
    }

    #[test]
    fn trace_inspects_the_original_command_without_releasing_consent() {
        use gateway_application::sessions::{
            DispatchKnowledge, InspectTarget, Revision, RunId, SessionId, SessionState, boundary,
        };
        let snapshot = SessionSnapshot {
            session: SessionId::new("session").unwrap(),
            run: RunId::new("run").unwrap(),
            revision: Revision::new(1).unwrap(),
            state: SessionState::PendingConsent,
            dispatch_knowledge: DispatchKnowledge::Prepared,
            dispatch: None,
            pending: None,
            command_outcome: None,
            final_evidence: None,
        };
        let mut trace = json!({"command_id":"request","correlation_id":"trace"});
        let scope =
            json!({"workspace_id":"workspace","project_id":"project","binding_id":"binding"});
        let execution = RequestedExecution {
            mode: OperatingMode::Development,
            profile: ExecutionProfile::NormalPath,
        };
        session_trace(&mut trace, &scope, &snapshot, execution);
        assert_eq!(trace["session"]["state"], "pending_consent");
        assert_eq!(trace["session"]["dispatch_knowledge"], "prepared");
        let inspect = &trace["inspect"];
        assert_eq!(inspect["correlation"]["request_id"], "trace");
        assert_eq!(boundary::execution(inspect).unwrap(), execution);
        assert!(matches!(boundary::decode("session.inspect",inspect),
            Ok(boundary::Decoded::Inspect(InspectTarget::Command(id))) if id.as_str()=="request"));
    }

    #[test]
    fn backend_and_governance_failures_keep_their_own_codes() {
        for (code, status) in [
            ("CG_STORAGE_UNAVAILABLE", "error"),
            ("CG_SESSION_UNAVAILABLE", "error"),
            ("CG_OUTCOME_UNKNOWN", "error"),
            ("CG_POLICY_DENIED", "denied"),
            ("CG_CONSENT_REQUIRED", "blocked"),
        ] {
            let response = start_failure(code);
            assert_eq!(response["status"], status);
            assert_eq!(response["diagnostics"][0]["code"], code);
        }
    }

    #[test]
    fn resume_rechecks_approved_input_plan_and_target_without_inference() {
        let text = "Inspect payments";
        let task = SemanticTaskIR::from_json(
            &include_str!("../../../../tests/fixtures/semantic-task-v1/minimal.json")
                .replace("project-x", "project-p")
                .replace("task-inspect", "task"),
        )
        .unwrap();
        let plan = content_reference("plan", b"registered").unwrap();
        let mut capture: InterpretationContextData = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/interpretation-v1/alias.json"
        ))
        .unwrap();
        capture.binding.input.digest =
            ContentDigest::new(format!("{:x}", Sha256::digest(text))).unwrap();
        capture.binding.host_basis.digest =
            ContentDigest::new(plan.digest().trim_start_matches("sha256:")).unwrap();
        for pin in [&capture.binding.input, &capture.binding.host_basis] {
            *capture
                .basis_refs
                .iter_mut()
                .find(|p| p.id == pin.id)
                .unwrap() = pin.clone();
        }
        capture.aliases.truncate(1);
        capture.relevant_facts.clear();
        capture.expires_at = UnixTimestamp::new(4_000_000_000);
        let alias = &mut capture.aliases[0];
        alias.kind = TargetKind::Artifact;
        alias.fact.value = InterpretationValue::Target(task.data().target.clone());
        alias.fact.valid_until = capture.expires_at;
        let bytes =
            serde_json::to_vec(&(&capture.binding, text, task.to_canonical_json().unwrap()))
                .unwrap();
        let mut admission = Admission {
            capture,
            approval_digest: ContentDigest::new(format!("{:x}", Sha256::digest(bytes))).unwrap(),
            cgsl: gateway_cgsl::serialize(&task).unwrap(),
            model: None,
            ordinary_model: None,
            ordinary_focus: None,
            ordinary_turn: None,
            focus_active: false,
        };
        assert_eq!(admission.artifact_input(text, &plan).unwrap().0, task);
        assert!(admission.artifact_input("Change payments", &plan).is_err());
        assert!(
            admission
                .artifact_input(text, &content_reference("plan", b"changed").unwrap())
                .is_err()
        );
        admission.capture.aliases[0].fact.valid_until = UnixTimestamp::new(200);
        assert_eq!(
            admission.artifact_input(text, &plan),
            Err(FacadeError::StaleRevision)
        );
    }
}

#[cfg(test)]
mod qualification;
