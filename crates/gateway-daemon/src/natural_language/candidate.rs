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
        if text.len() > 4096 {
            return Err(Rejection::ResourceLimit);
        }
        if text.trim().is_empty() || text.contains('\0') {
            return Err(Rejection::InvalidText);
        }
        let binding = context.binding();
        let identity = binding.task.as_ref().ok_or(Rejection::BindingMismatch)?;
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
        if proposal.ambiguous {
            return Ok(CandidateOutcome::ClarifyTarget);
        }
        if proposal.action == Intent::Unknown {
            return Err(Rejection::UnsupportedIntent);
        }
        let Some(label) = proposal.target else {
            return Ok(CandidateOutcome::ClarifyTarget);
        };
        if matches!(
            label.to_lowercase().as_str(),
            "it" | "that" | "this" | "them" | "das" | "es" | "sie" | "ihn" | "diese" | "dies"
        ) {
            return Ok(CandidateOutcome::ClarifyTarget);
        }
        let query = match target_query(binding, text, label, self.kind) {
            Err(Rejection::AmbiguousInput) => return Ok(CandidateOutcome::ClarifyTarget),
            result => result?,
        };
        let inputs = source_inputs(text, query.span, proposal.action)?;
        let bytes = serde_json::to_vec(&(
            "ordinary/1.0",
            context.digest(),
            self,
            proposal.action,
            &inputs,
        ))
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
            self.build(identity.id.clone(), proposal.action, target.clone(), inputs)
        })?;
        match task {
            Some(task) => Ok(CandidateOutcome::Proposed {
                task: Box::new(task),
                basis: Box::new(basis),
            }),
            None if matches!(basis.decisions.as_slice(), [d] if matches!(d.resolution, SemanticResolution::Ambiguous(_))) => {
                Ok(CandidateOutcome::ClarifyTarget)
            }
            None => Err(Rejection::InvalidMeaning),
        }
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
    action: Intent,
) -> Result<Vec<SemanticTaskInput>, Rejection> {
    // A proposed name must occupy a whole operand. Do not let a substring
    // of a different identifier consume an action or a qualifier.
    let boundary = |c: char| c.is_whitespace() || matches!(c, ',' | '?' | '.' | '!');
    if text.contains('@')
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
    let (request, mut restrictions) = words.split_at(split);
    let mut inputs = vec![];
    while !restrictions.is_empty() {
        let (role, rest) = match restrictions {
            ["ohne", "push", rest @ ..] | ["without", "pushing", rest @ ..] => ("no-push", rest),
            ["ohne", "die", "api", "zu", "ändern", rest @ ..]
            | ["without", "changing", "the", "api", rest @ ..] => ("preserve-api", rest),
            _ => return Err(Rejection::UnsupportedIntent),
        };
        inputs.push(SemanticTaskInput {
            role: ReferenceId::new(role).expect("fixed restriction"),
            value: SemanticInputValue::Literal(TypedValue::Boolean(true)),
        });
        restrictions = match rest {
            ["und" | "and", next @ ..] if !next.is_empty() => next,
            _ => rest,
        };
    }
    // Check the proposed relation and argument order against the source.
    // Unknown clauses must never disappear when building the domain task.
    let core: Vec<_> = request
        .iter()
        .copied()
        .filter(|w| {
            !matches!(
                *w,
                "please" | "bitte" | "the" | "die" | "das" | "den" | "der"
            )
        })
        .collect();
    let core = match core.as_slice() {
        ["can" | "could" | "would", "you", rest @ ..]
        | ["kannst" | "könntest", "du", rest @ ..] => rest,
        other => other,
    };
    let expected = match core {
        ["inspect" | "check" | "prüfe" | "überprüfe", "@"]
        | ["@", "prüfen" | "überprüfen"]
        | ["inspect" | "check", "properties", "of", "@"]
        | ["prüfe" | "überprüfe", "eigenschaften", "von", "@"] => Intent::Inspect,
        ["analyze" | "analyse" | "analysiere", "@"] | ["@", "analysieren"] => Intent::Analyze,
        ["optimize" | "optimise" | "beschleunige" | "optimiere", "@"]
        | ["@", "beschleunigen" | "optimieren"]
        | ["speed", "up", "@"]
        | ["speed", "@", "up"]
        | ["make", "@", "faster"]
        | ["mach", "@", "schneller"]
        | ["@", "schneller", "machen"] => Intent::Optimize,
        ["liefert", "@", "json"]
        | ["gibt", "@", "json", "aus"]
        | ["does", "@", "return" | "produce" | "output", "json"] => Intent::AsksJson,
        _ => return Err(Rejection::UnsupportedIntent),
    };
    if expected != action {
        return Err(Rejection::InvalidMeaning);
    }
    Ok(inputs)
}
