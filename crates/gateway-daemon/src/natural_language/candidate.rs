//! Ordinary-prompt proposals. No utterance approval, execution or session entry point.
use super::*;

const SPEC: &str = include_str!("../../../../models/suites/ordinary-candidate-v1.json");

/// Operator-owned defaults, independent of any sentence or target.
#[derive(serde::Serialize)]
pub struct CandidateProfile {
    pub kind: TargetKind,
    pub output: SemanticOutputContract,
}

pub enum CandidateOutcome {
    Proposed {
        task: Box<SemanticTaskIR>,
        basis: Box<CompletenessResult>,
    },
    ClarifyTarget,
    Advisory(Advisory),
}

/// Source-grounded hints. No target, task or authority is attached.
#[derive(serde::Serialize)]
pub struct Advisory {
    pub intent: &'static str,
    pub reference: &'static str,
    pub restrictions: Vec<String>,
    // Only an independently parsed operand can reach focus resolution.
    #[serde(skip)]
    operand: Option<(usize, usize)>,
}

fn hint(
    intent: &'static str,
    reference: &'static str,
    inputs: &[SemanticTaskInput],
) -> CandidateOutcome {
    CandidateOutcome::Advisory(Advisory {
        intent,
        reference,
        operand: None,
        restrictions: inputs.iter().map(|i| i.role.as_str().to_owned()).collect(),
    })
}

fn unresolved(
    action: Intent,
    reference: &'static str,
    inputs: &[SemanticTaskInput],
) -> CandidateOutcome {
    let intent = match action {
        Intent::Inspect => "inspect",
        Intent::Analyze => "analyze",
        Intent::Optimize => "optimize",
        Intent::AsksJson => "asks_json",
        Intent::Unknown => return CandidateOutcome::ClarifyTarget,
    };
    hint(intent, reference, inputs)
}

// The pinned extractor only understands named operations. Identify other
// speech acts from the current input before attempting project resolution.
fn speech_act(text: &str, missing: bool) -> Option<CandidateOutcome> {
    let lower = text.to_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | '?' | '!'))
        .filter(|s| !s.is_empty())
        .collect();
    let question = text.trim_end().ends_with('?');
    let core = words
        .strip_prefix(&["please"])
        .or_else(|| words.strip_prefix(&["bitte"]))
        .unwrap_or(&words);
    if let ["implement" | "implementiere", number] = core
        && number.strip_prefix('#').is_some_and(|s| {
            s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok_and(|n| n > 0)
        })
        && !question
    {
        return Some(hint("implement", "issue", &[]));
    }
    if !question
        && matches!(core.first(), Some(&"without" | &"ohne"))
        && let Ok(inputs) = restrictions(core)
    {
        return Some(hint("restriction", "current_task", &inputs));
    }
    let mut contextual = false;
    // Try only a single literal operand when the extractor abstains. This
    // can retain an intent but can never create a task or supply a target.
    let mut offset = 0;
    for (index, token) in text.split_whitespace().enumerate() {
        let start = offset + text[offset..].find(token)?;
        offset = start + token.len();
        let token = token.trim_end_matches([',', '.', '?', '!']);
        let personal = pronoun(&token.to_lowercase());
        contextual |= personal;
        if (personal || (missing && index == 1 && token.chars().all(char::is_alphanumeric)))
            && !token.is_empty()
            && let Ok((intent, inputs)) = source_inputs(text, (start, start + token.len()))
        {
            let reference = if personal {
                "conversation"
            } else {
                "unknown_target"
            };
            let mut outcome = unresolved(intent, reference, &inputs);
            if personal && let CandidateOutcome::Advisory(hint) = &mut outcome {
                hint.operand = Some((start, start + token.len()));
            }
            return Some(outcome);
        }
    }
    let diagnostic = matches!(
        core.first(),
        Some(&"why" | &"warum" | &"wieso" | &"weshalb")
    );
    if question
        && (diagnostic
            || missing
            || matches!(
                core.first(),
                Some(&"what" | &"was" | &"wie" | &"how" | &"wenn" | &"if" | &"ohne" | &"without")
            ))
    {
        let intent = if diagnostic { "analyze" } else { "question" };
        return Some(hint(
            intent,
            if contextual {
                "conversation"
            } else {
                "unspecified"
            },
            &[],
        ));
    }
    None
}

fn pronoun(word: &str) -> bool {
    matches!(
        word,
        "it" | "that" | "this" | "them" | "das" | "es" | "sie" | "ihn" | "diese" | "dies"
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    action: Intent,
    target: Option<String>,
    ambiguous: bool,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Intent {
    Inspect,
    Analyze,
    Optimize,
    AsksJson,
    Unknown,
}

fn inherit_limits(inputs: &mut Vec<SemanticTaskInput>, limits: &[String]) -> Result<(), Rejection> {
    for limit in limits {
        let role = match limit.as_str() {
            "no-push" => "no-push",
            "preserve-api" => "preserve-api",
            _ => return Err(Rejection::InvalidContext),
        };
        if !inputs.iter().any(|i| i.role.as_str() == role) {
            inputs.push(restriction(role));
        }
    }
    inputs.sort_by_key(|i| i.role.as_str() != "no-push");
    Ok(())
}

impl CandidateProfile {
    pub fn propose(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        text: &str,
        model: &impl LocalInferencePort,
        pin: &ModelPin,
    ) -> Result<CandidateOutcome, Rejection> {
        self.propose_turn(host, context, at, text, (model, pin), None)
    }

    pub(super) fn propose_turn(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        text: &str,
        (model, pin): (&impl LocalInferencePort, &ModelPin),
        focus_limits: Option<&[String]>,
    ) -> Result<CandidateOutcome, Rejection> {
        if text.len() > 4096 {
            return Err(Rejection::ResourceLimit);
        }
        if text.trim().is_empty() || text.contains('\0') {
            return Err(Rejection::InvalidText);
        }
        let binding = context.binding();
        binding.task.as_ref().ok_or(Rejection::BindingMismatch)?;
        if self.output.schema.scope != binding.scope
            || format!("{:x}", Sha256::digest(text)) != binding.input.digest.as_str()
        {
            return Err(Rejection::BindingMismatch);
        }
        context
            .revalidate(host, at)
            .map_err(|_| Rejection::InvalidContext)?;
        let proposal: Proposal = infer_annotation(&LocalSemanticAdapter(model), pin, text, SPEC)?;
        context
            .revalidate(host, at)
            .map_err(|_| Rejection::InvalidContext)?;
        let missing =
            proposal.action == Intent::Unknown || proposal.ambiguous || proposal.target.is_none();
        let (query, intent, inputs, missing) = if let Some(outcome) = speech_act(text, missing) {
            let (Some(limits), CandidateOutcome::Advisory(hint)) = (focus_limits, &outcome) else {
                return Ok(outcome);
            };
            let Some(span) = hint.operand else {
                return Ok(outcome);
            };
            let operand = &text[span.0..span.1];
            // A singular artifact cannot stand in for people, plural references,
            // a question about a statement, or a request for permission.
            if binding.conversation.is_none()
                || !matches!(
                    operand.to_lowercase().as_str(),
                    "das" | "es" | "dies" | "it" | "this" | "that"
                )
            {
                return Ok(outcome);
            }
            let query = target_expression(binding, self.kind, span, ReferenceExpression::Focus)?;
            let (intent, mut inputs) = source_inputs(text, span)?;
            if proposal.action != Intent::Unknown && proposal.action != intent
                || proposal
                    .target
                    .as_deref()
                    .is_some_and(|label| !label.eq_ignore_ascii_case(operand))
            {
                return Err(Rejection::Conflict);
            }
            inherit_limits(&mut inputs, limits)?;
            (query, intent, inputs, outcome)
        } else {
            if proposal.ambiguous {
                return Ok(CandidateOutcome::ClarifyTarget);
            }
            if proposal.action == Intent::Unknown {
                return Err(Rejection::UnsupportedIntent);
            }
            let Some(label) = proposal.target else {
                return Ok(CandidateOutcome::ClarifyTarget);
            };
            if pronoun(&label.to_lowercase()) {
                return Ok(CandidateOutcome::ClarifyTarget);
            }
            let query = match target_query(binding, text, label, self.kind) {
                Err(Rejection::AmbiguousInput) => return Ok(CandidateOutcome::ClarifyTarget),
                result => result?,
            };
            let (intent, inputs) = source_inputs(text, query.span)?;
            if intent != proposal.action {
                return Err(Rejection::InvalidMeaning);
            }
            let missing = unresolved(intent, "unknown_target", &inputs);
            (query, intent, inputs, missing)
        };
        let (basis, task) = self.compile(host, context, at, query, intent, inputs)?;
        match task {
            Some(task) => Ok(CandidateOutcome::Proposed {
                task: Box::new(task),
                basis: Box::new(basis),
            }),
            None if matches!(basis.decisions.as_slice(), [d] if matches!(d.resolution, SemanticResolution::Ambiguous(_))) =>
            {
                // Resolution cannot select an operand, but the source still
                // establishes the operation and its restrictions.
                let mut ambiguous = missing;
                if let CandidateOutcome::Advisory(hint) = &mut ambiguous {
                    hint.reference = "ambiguous_target";
                }
                Ok(ambiguous)
            }
            None if matches!(basis.decisions.as_slice(), [d] if matches!(d.resolution, SemanticResolution::Unresolved(_))) => {
                Ok(missing)
            }
            None => Err(Rejection::InvalidMeaning),
        }
    }

    fn compile(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        query: InterpretationQuery,
        intent: Intent,
        inputs: Vec<SemanticTaskInput>,
    ) -> Result<(CompletenessResult, Option<SemanticTaskIR>), Rejection> {
        let identity = context
            .binding()
            .task
            .as_ref()
            .ok_or(Rejection::BindingMismatch)?;
        let bytes = serde_json::to_vec(&("ordinary/1.0", context.digest(), self, intent, &inputs))
            .expect("typed candidate manifest");
        let revision = ContentDigest::new(format!("{:x}", Sha256::digest(bytes))).expect("SHA-256");
        let lookup = CapturedInterpretationLookup::default();
        let validator = CompletenessValidator {
            resolver: DeterministicInterpretationResolver {
                host,
                registry: &lookup,
                project: &lookup,
            },
        };
        let field = SemanticField {
            query,
            requirement: SemanticFieldRequirement::Mandatory,
            depends_on: vec![],
        };
        let (basis, task) = validator.compile(context, &revision, &[field], at, |decisions| {
            let [decision] = decisions else {
                return Err(CompletenessError::Compilation);
            };
            let Ok(InterpretationValue::Target(target)) = decision.resolution.require_resolved()
            else {
                return Err(CompletenessError::Compilation);
            };
            self.build(identity.id.clone(), intent, target.clone(), inputs)
        })?;
        Ok((basis, task))
    }

    // A proposal cannot choose between different admitted operand spans.
    // The resolver still checks all evidence for the selected label.
    fn named_operand(
        &self,
        context: &InterpretationContext,
        text: &str,
    ) -> Result<InterpretationQuery, Rejection> {
        let mut found = None;
        for label in context.alias_labels(self.kind) {
            if pronoun(&label.to_lowercase()) || !text.contains(label) {
                continue;
            }
            let Ok(query) = target_query(context.binding(), text, label.to_owned(), self.kind)
            else {
                continue;
            };
            if source_inputs(text, query.span).is_err() {
                continue;
            }
            if found.as_ref().is_some_and(|prior| prior != &query) {
                return Err(Rejection::AmbiguousInput);
            }
            found = Some(query);
        }
        found.ok_or(Rejection::InvalidMeaning)
    }

    /// Reconstruct the entire task from source and current evidence without
    /// consulting inference. The returned proof is private to this turn.
    pub fn validate(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        text: &str,
        focus_limits: Option<&[String]>,
        candidate: (Box<SemanticTaskIR>, &CompletenessResult),
    ) -> Result<gateway_application::natural_language::Outcome, Rejection> {
        use gateway_application::natural_language::{Outcome, validate_interpretation};
        let (task, basis) = candidate;
        let binding = context.binding();
        if text.len() > 4096
            || text.contains('\0')
            || text.trim().is_empty()
            || format!("{:x}", Sha256::digest(text)) != binding.input.digest.as_str()
            || self.output.schema.scope != binding.scope
            || basis.clarification.binding != *binding
            || basis.clarification.capture_digest != context.digest()
        {
            return Err(Rejection::BindingMismatch);
        }
        let [decision] = basis.decisions.as_slice() else {
            return Err(Rejection::InvalidMeaning);
        };
        let (expected, rebuilt) =
            self.rebuild(host, context, at, text, decision.span, focus_limits)?;
        if &expected != basis || rebuilt.as_ref() != Some(task.as_ref()) {
            return Err(Rejection::Conflict);
        }
        let revision = expected.clarification.semantic_revision;
        validate_interpretation(host, context, at, &revision, basis, &task)?;
        Ok(Outcome::Validated {
            task,
            revision,
            input: binding.input.clone(),
            capture_digest: ContentDigest::new(context.digest())
                .map_err(|_| Rejection::InvalidContext)?,
        })
    }

    fn rebuild(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        text: &str,
        span: (usize, usize),
        focus_limits: Option<&[String]>,
    ) -> Result<(CompletenessResult, Option<SemanticTaskIR>), Rejection> {
        let (start, end) = span;
        let binding = context.binding();
        let operand = text
            .get(start..end)
            .filter(|s| !s.is_empty())
            .ok_or(Rejection::InvalidMeaning)?;
        let query = if pronoun(&operand.to_lowercase()) {
            if binding.conversation.is_none()
                || !matches!(
                    operand.to_lowercase().as_str(),
                    "das" | "es" | "dies" | "it" | "this" | "that"
                )
            {
                return Err(Rejection::InvalidMeaning);
            }
            target_expression(binding, self.kind, span, ReferenceExpression::Focus)?
        } else {
            self.named_operand(context, text)?
        };
        let (intent, mut inputs) = source_inputs(text, query.span)?;
        if matches!(query.expression, ReferenceExpression::Focus) {
            inherit_limits(&mut inputs, focus_limits.ok_or(Rejection::InvalidContext)?)?;
        }
        self.compile(host, context, at, query, intent, inputs)
    }

    /// Recompute the delivery proof from the current input and capture alone.
    pub(super) fn for_delivery(
        &self,
        host: &impl SemanticProposalHost,
        context: &InterpretationContext,
        at: UnixTimestamp,
        text: &str,
        focus_limits: Option<&[String]>,
    ) -> Result<gateway_application::natural_language::Outcome, Rejection> {
        use gateway_application::natural_language::{Outcome, validate_interpretation};
        let span = match speech_act(text, false) {
            Some(CandidateOutcome::Advisory(hint)) => {
                hint.operand.ok_or(Rejection::InvalidMeaning)?
            }
            Some(_) => return Err(Rejection::InvalidMeaning),
            None => self.named_operand(context, text)?.span,
        };
        let (basis, task) = self.rebuild(host, context, at, text, span, focus_limits)?;
        let task = Box::new(task.ok_or(Rejection::InvalidMeaning)?);
        let revision = basis.clarification.semantic_revision.clone();
        validate_interpretation(host, context, at, &revision, &basis, &task)?;
        Ok(Outcome::Validated {
            task,
            revision,
            input: context.binding().input.clone(),
            capture_digest: ContentDigest::new(context.digest())
                .map_err(|_| Rejection::InvalidContext)?,
        })
    }

    fn build(
        &self,
        id: TaskId,
        intent: Intent,
        target: SemanticTarget,
        inputs: Vec<SemanticTaskInput>,
    ) -> Result<SemanticTaskIR, CompletenessError> {
        let (task_type, outcome, description) = match intent {
            Intent::Inspect => (SemanticTaskType::Inspect, "properties", "Report properties"),
            Intent::Analyze => (SemanticTaskType::Analyze, "analysis", "Analyze the target"),
            Intent::Optimize => (
                SemanticTaskType::Modify,
                "improve-performance",
                "Improve performance",
            ),
            Intent::AsksJson => (
                SemanticTaskType::Inspect,
                "json-output",
                "Does the target return JSON?",
            ),
            Intent::Unknown => return Err(CompletenessError::Compilation),
        };
        SemanticTaskIR::new(SemanticTaskData {
            schema_version: SchemaVersion::V1,
            id,
            task_type,
            target,
            goal: SemanticGoal {
                outcome: ReferenceId::new(outcome).expect("fixed outcome"),
                description: description.into(),
            },
            inputs,
            context_refs: vec![],
            current_state: None,
            desired_state: None,
            observations: vec![],
            history: vec![],
            capability_requirements: vec![],
            constraints: vec![],
            policy_refs: vec![],
            evidence_refs: vec![],
            assumptions: vec![],
            output_contract: self.output.clone(),
            verification_contract: SemanticVerificationContract {
                checks: vec![
                    SemanticVerificationCheck::OutputSchemaValid,
                    SemanticVerificationCheck::NoUnresolvedReference,
                ],
            },
            process: None,
        })
        .map_err(|_| CompletenessError::Compilation)
    }
}

// Task v1 has no ConstraintKind for these prohibitions. Preserve them as
// typed semantic inputs, never as a weaker consent requirement.
fn source_inputs(
    text: &str,
    (start, end): (usize, usize),
) -> Result<(Intent, Vec<SemanticTaskInput>), Rejection> {
    // A proposed name must occupy a whole operand. Do not let a substring
    // of a different identifier consume an action or a qualifier.
    let boundary = |c: char| c.is_whitespace() || matches!(c, ',' | '?' | '.' | '!');
    if text[start..end].to_lowercase().split(boundary).any(|w| {
        matches!(
            w,
            "without"
                | "ohne"
                | "not"
                | "nicht"
                | "never"
                | "kein"
                | "keine"
                | "no"
                | "and"
                | "und"
        )
    }) || text.contains('@')
        || text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !boundary(c))
        || text[end..].chars().next().is_some_and(|c| !boundary(c))
    {
        return Err(Rejection::InvalidMeaning);
    }
    let source = format!("{} @ {}", &text[..start], &text[end..]).to_lowercase();
    let words = source
        .split(boundary)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let split = words
        .iter()
        .position(|w| matches!(*w, "ohne" | "without"))
        .unwrap_or(words.len());
    let (request, rest) = words.split_at(split);
    Ok((verify_relation(request)?, restrictions(rest)?))
}

fn restriction(role: &str) -> SemanticTaskInput {
    SemanticTaskInput {
        role: ReferenceId::new(role).expect("fixed restriction"),
        value: SemanticInputValue::Literal(TypedValue::Boolean(true)),
    }
}

fn restrictions(mut restrictions: &[&str]) -> Result<Vec<SemanticTaskInput>, Rejection> {
    let mut inputs = vec![];
    while !restrictions.is_empty() {
        let (role, rest) = match restrictions {
            ["ohne", "push", rest @ ..] | ["without", "pushing", rest @ ..] => ("no-push", rest),
            ["ohne", "die", "api", "zu", "ändern", rest @ ..]
            | ["without", "changing", "the", "api", rest @ ..] => ("preserve-api", rest),
            _ => return Err(Rejection::UnsupportedIntent),
        };
        inputs.push(restriction(role));
        restrictions = match rest {
            ["und" | "and", next @ ..] if !next.is_empty() => next,
            _ => rest,
        };
    }

    Ok(inputs)
}

// Independently account for the action, its operand and the question.
// Politeness and word order can vary without admitting arbitrary extra verbs.
fn verify_relation(request: &[&str]) -> Result<Intent, Rejection> {
    let words: Vec<_> = request
        .iter()
        .copied()
        .filter(|w| {
            !matches!(
                *w,
                "please"
                    | "bitte"
                    | "the"
                    | "die"
                    | "das"
                    | "den"
                    | "der"
                    | "kindly"
                    | "mal"
                    | "einmal"
                    | "doch"
                    | "gerne"
            )
        })
        .collect();
    let core = match words.as_slice() {
        ["can" | "could" | "would", "you", rest @ ..]
        | ["kannst" | "könntest" | "würdest", "du", rest @ ..]
        | ["können" | "könnten" | "würden", "sie", rest @ ..] => rest,
        other => other,
    };
    let Some(index) = core.iter().position(|w| *w == "@") else {
        return Err(Rejection::InvalidMeaning);
    };
    let (before, after) = (&core[..index], &core[index + 1..]);
    // German infinitives can follow the operand. Separate the predicate
    // from the property phrase so each can be varied independently.
    let expected = match (before, after) {
        (["liefert"], ["json"])
        | (["gibt"], ["json", "aus"])
        | (["does"], ["return" | "produce" | "output", "json"]) => Intent::AsksJson,
        (["speed"], ["up"]) | (["make"], ["faster"]) | (["mach"], ["schneller"]) => {
            Intent::Optimize
        }
        (predicate, []) | ([], predicate) => predicate_intent(predicate)?,
        (property, [verb]) => property_intent(verb, property)?,
        _ => return Err(Rejection::UnsupportedIntent),
    };
    Ok(expected)
}

fn predicate_intent(words: &[&str]) -> Result<Intent, Rejection> {
    match words {
        ["speed", "up"] | ["schneller", "machen"] => Ok(Intent::Optimize),
        [verb, property @ ..] => property_intent(verb, property),
        _ => Err(Rejection::UnsupportedIntent),
    }
}

fn property_intent(verb: &str, property: &[&str]) -> Result<Intent, Rejection> {
    match (verb, property) {
        (
            "inspect" | "check" | "prüfe" | "prüfen" | "überprüfe" | "überprüfen",
            [] | ["properties", "of"] | ["eigenschaften", "von"],
        ) => Ok(Intent::Inspect),
        ("analyze" | "analyse" | "analysiere" | "analysieren", []) => Ok(Intent::Analyze),
        (
            "optimize" | "optimise" | "beschleunige" | "optimiere" | "beschleunigen" | "optimieren",
            [],
        ) => Ok(Intent::Optimize),
        (
            "improve" | "boost" | "verbessere" | "verbessern" | "steigere" | "steigern",
            ["performance" | "speed", "of"] | ["leistung" | "geschwindigkeit", "von"],
        ) => Ok(Intent::Optimize),
        _ => Err(Rejection::UnsupportedIntent),
    }
}
