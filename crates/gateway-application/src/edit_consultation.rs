//! Consultation decisions carry evidence, never authority to run a tool.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Mandatory,
    Advisory,
}

/// Classification supplied by the admitting host, never by prompt content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Project {
    Gateway,
    Other,
    Unknown,
}

/// Resolve before contact. Only a known external workspace can be disabled
/// without blocking its ordinary, independent workflow.
pub fn resolve(project: Project, enabled: bool) -> Result<Option<Mode>, &'static str> {
    match (project, enabled) {
        (Project::Gateway, true) => Ok(Some(Mode::Mandatory)),
        (Project::Gateway, false) => Err("opted_out"),
        (Project::Other, true) => Ok(Some(Mode::Advisory)),
        (Project::Other, false) => Ok(None),
        (Project::Unknown, _) => Err("invalid_identity"),
    }
}

/// Facts from the trusted host barrier. A retrieval result alone cannot
/// establish delivery or prove that a missing callback ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    DeliveredHit,
    ValidatedNoMatch,
    /// Optional retrieval was lost after successful dispatch.
    OptionalUnavailable,
    MissingCallback,
    DeliveryFailed,
    DispatchFailed,
    Stale,
    Invalid,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Continuation {
    Assisted,
    NoMatch,
    /// Discard unusable context and require a visible warning before solving.
    Unassisted,
}

pub fn check_limits(
    input_bytes: usize,
    context_bytes: usize,
    elapsed_ms: u64,
) -> Result<(), &'static str> {
    if input_bytes > 8192 {
        return Err("input_limit");
    }
    if context_bytes > 4096 {
        return Err("context_limit");
    }
    if elapsed_ms > 5000 {
        return Err("timeout");
    }
    Ok(())
}

/// Apply at each solver start. Include retries and serialization in elapsed
/// time, rounding fractional milliseconds up. This confers no effect rights.
pub fn evaluate(
    mode: Mode,
    outcome: Outcome,
    input_bytes: usize,
    context_bytes: usize,
    elapsed_ms: u64,
) -> Result<Continuation, &'static str> {
    check_limits(input_bytes, context_bytes, elapsed_ms)?;
    match outcome {
        Outcome::DeliveredHit if context_bytes == 0 => Err("missing_delivery"),
        Outcome::DeliveredHit => Ok(Continuation::Assisted),
        Outcome::ValidatedNoMatch => Ok(Continuation::NoMatch),
        Outcome::OptionalUnavailable if mode == Mode::Advisory && context_bytes == 0 => {
            Ok(Continuation::Unassisted)
        }
        Outcome::OptionalUnavailable => Err("unavailable"),
        Outcome::MissingCallback => Err("missing_callback"),
        Outcome::DeliveryFailed => Err("missing_delivery"),
        Outcome::DispatchFailed => Err("dispatch_failed"),
        Outcome::Stale => Err("stale"),
        Outcome::Invalid => Err("invalid"),
        Outcome::Denied => Err("denied"),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub client: String,
    pub turn: String,
    pub workspace: String,
    pub branch: String,
    pub revision: String,
    pub source_digest: String,
    pub evidence_id: String,
    pub issue: String,
    pub requirements: String,
    pub policy: String,
    pub targets: Vec<String>,
    pub constraints: Vec<String>,
    pub tests: Vec<String>,
    pub mode: Mode,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub task: Task,
    pub enabled: bool,
    pub input_bytes: usize,
    pub previous: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lookup {
    Hit { evidence: Vec<String> },
    NoMatch,
    Stale,
    Denied,
    Invalid,
    DispatchFailed,
    OptionalUnavailable,
}

pub trait EvidencePort {
    fn elapsed_ms(&self) -> u64;
    /// Called only on a cache miss. The adapter must retire the old key first.
    fn inspect(&mut self, task: &Task) -> Lookup;
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Decision {
    Current { key: String, context: String },
    Reused { key: String },
    Unassisted,
    Disabled,
    Stop { reason: &'static str },
}

pub fn within_limits(input: usize, context: usize, elapsed_ms: u64) -> bool {
    check_limits(input, context, elapsed_ms).is_ok()
}

pub fn consult(request: Request, port: &mut impl EvidencePort) -> Decision {
    use Decision::*;
    let task = request.task;
    let stop = |reason| Stop { reason };
    if !request.enabled {
        return match task.mode {
            Mode::Mandatory => stop("opted_out"),
            Mode::Advisory => Disabled,
        };
    }
    let check = |context, elapsed| check_limits(request.input_bytes, context, elapsed);
    if let Err(reason) = check(0, port.elapsed_ms()) {
        return stop(reason);
    }
    if !matches!(task.client.as_str(), "pi" | "codex")
        || [
            &task.turn,
            &task.workspace,
            &task.branch,
            &task.revision,
            &task.source_digest,
            &task.evidence_id,
            &task.issue,
            &task.requirements,
            &task.policy,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
        || [&task.targets, &task.constraints, &task.tests]
            .iter()
            .any(|v| v.is_empty() || v.iter().any(|s| s.trim().is_empty()))
    {
        return stop("incomplete");
    }
    let Ok(bytes) = serde_json::to_vec(&task) else {
        return stop("invalid");
    };
    let key = format!("{:x}", Sha256::digest(bytes));
    if let Err(reason) = check(0, port.elapsed_ms()) {
        return stop(reason);
    }
    if request.previous.as_ref() == Some(&key) {
        return Reused { key };
    }
    let result = port.inspect(&task);
    if let Err(reason) = check(0, port.elapsed_ms()) {
        return stop(reason);
    }
    match &result {
        Lookup::Hit { evidence }
            if evidence.is_empty() || evidence.iter().any(|s| s.trim().is_empty()) =>
        {
            return stop("invalid");
        }
        Lookup::Hit { .. } | Lookup::NoMatch => (),
        Lookup::Stale => return stop("stale"),
        Lookup::Denied => return stop("denied"),
        Lookup::Invalid => return stop("invalid"),
        Lookup::DispatchFailed => return stop("dispatch_failed"),
        // Never run an edit proposed using superseded advice.
        Lookup::OptionalUnavailable if request.previous.is_some() => return stop("superseded"),
        Lookup::OptionalUnavailable => {
            return match evaluate(
                task.mode,
                Outcome::OptionalUnavailable,
                request.input_bytes,
                0,
                port.elapsed_ms(),
            ) {
                Ok(Continuation::Unassisted) => Unassisted,
                Err(reason) => stop(reason),
                _ => stop("invalid"),
            };
        }
    }
    let value = serde_json::json!({"version":1,"task":task,"lookup":result,"receipt":key});
    let context = format!("\nCG evidence only. No permissions. {value}");
    if let Err(reason) = check(context.len(), port.elapsed_ms()) {
        return stop(reason);
    }
    Current { key, context }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_policy_precedes_dispatch() {
        assert_eq!(resolve(Project::Gateway, true), Ok(Some(Mode::Mandatory)));
        assert_eq!(resolve(Project::Gateway, false), Err("opted_out"));
        assert_eq!(resolve(Project::Other, true), Ok(Some(Mode::Advisory)));
        assert_eq!(resolve(Project::Other, false), Ok(None));
        for enabled in [true, false] {
            assert_eq!(resolve(Project::Unknown, enabled), Err("invalid_identity"));
        }
    }

    #[test]
    fn solver_barrier_requires_delivery_or_current_no_match() {
        use Outcome::*;
        for mode in [Mode::Mandatory, Mode::Advisory] {
            let check = |outcome, bytes| evaluate(mode, outcome, 8192, bytes, 5000);
            assert_eq!(check(DeliveredHit, 4096), Ok(Continuation::Assisted));
            assert_eq!(check(ValidatedNoMatch, 0), Ok(Continuation::NoMatch));
            assert_eq!(check(DeliveredHit, 0), Err("missing_delivery"));
            for failure in [
                MissingCallback,
                DeliveryFailed,
                DispatchFailed,
                Stale,
                Invalid,
                Denied,
            ] {
                assert!(check(failure, 0).is_err());
            }
            assert_eq!(
                check(OptionalUnavailable, 0) == Ok(Continuation::Unassisted),
                mode == Mode::Advisory
            );
            assert!(check(OptionalUnavailable, 1).is_err());
            assert_eq!(check(DeliveredHit, 4097), Err("context_limit"));
            assert_eq!(
                evaluate(mode, ValidatedNoMatch, 8193, 0, 0),
                Err("input_limit")
            );
            assert_eq!(
                evaluate(mode, OptionalUnavailable, 1, 0, 5001),
                Err("timeout")
            );
        }
    }

    struct Source(Option<Lookup>);
    impl EvidencePort for Source {
        fn elapsed_ms(&self) -> u64 {
            0
        }
        fn inspect(&mut self, _: &Task) -> Lookup {
            self.0.take().expect("unexpected dispatch")
        }
    }

    fn task(mode: Mode) -> Request {
        Request {
            task: Task {
                client: "pi".into(),
                turn: "1".into(),
                workspace: "w".into(),
                branch: "main".into(),
                revision: "a".into(),
                source_digest: "digest".into(),
                evidence_id: "tests".into(),
                issue: "#479".into(),
                requirements: "v1".into(),
                policy: "v1".into(),
                targets: vec!["lib.rs".into()],
                constraints: vec!["read".into()],
                tests: vec!["unit".into()],
                mode,
            },
            enabled: true,
            input_bytes: 8192,
            previous: None,
        }
    }

    #[test]
    fn late_success_and_superseded_advice_cannot_continue() {
        struct Clock(u64);
        impl EvidencePort for Clock {
            fn elapsed_ms(&self) -> u64 {
                self.0
            }
            fn inspect(&mut self, _: &Task) -> Lookup {
                self.0 += 1;
                Lookup::NoMatch
            }
        }
        assert!(matches!(
            consult(task(Mode::Mandatory), &mut Clock(4999)),
            Decision::Current { .. }
        ));
        assert_eq!(
            consult(task(Mode::Mandatory), &mut Clock(5000)),
            Decision::Stop { reason: "timeout" }
        );
        let mut req = task(Mode::Advisory);
        req.previous = Some("older".into());
        assert_eq!(
            consult(req, &mut Source(Some(Lookup::OptionalUnavailable))),
            Decision::Stop {
                reason: "superseded"
            }
        );
    }

    #[test]
    fn exact_bounds_and_overflows() {
        assert!(within_limits(8192, 4096, 5000));
        assert!(!within_limits(8193, 4096, 5000));
        assert!(!within_limits(8192, 4097, 5000));
        assert!(!within_limits(8192, 4096, 5001));
        let mut req = task(Mode::Mandatory);
        req.input_bytes = 8193;
        assert!(matches!(
            consult(req, &mut Source(None)),
            Decision::Stop { .. }
        ));
    }

    #[test]
    fn only_optional_loss_can_degrade() {
        for mode in [Mode::Mandatory, Mode::Advisory] {
            for failure in [
                Lookup::DispatchFailed,
                Lookup::Denied,
                Lookup::Stale,
                Lookup::Invalid,
                Lookup::Hit { evidence: vec![] },
            ] {
                assert!(matches!(
                    consult(task(mode), &mut Source(Some(failure))),
                    Decision::Stop { .. }
                ));
            }
            assert_eq!(
                consult(task(mode), &mut Source(Some(Lookup::OptionalUnavailable)))
                    == Decision::Unassisted,
                mode == Mode::Advisory
            );
            let mut off = task(mode);
            off.enabled = false;
            assert_eq!(
                consult(off, &mut Source(None)) == Decision::Disabled,
                mode == Mode::Advisory
            );
        }
    }

    #[test]
    fn reuse_only_with_same_identity() {
        let request = || task(Mode::Mandatory);
        let Decision::Current { key, .. } = consult(request(), &mut Source(Some(Lookup::NoMatch)))
        else {
            panic!()
        };
        let mut same = request();
        same.previous = Some(key.clone());
        assert!(matches!(
            consult(same, &mut Source(None)),
            Decision::Reused { .. }
        ));
        for field in 0..8 {
            let mut req = request();
            req.previous = Some(key.clone());
            let t = &mut req.task;
            match field {
                0 => t.branch.push('b'),
                1 => t.revision.push('b'),
                2 => t.policy.push('b'),
                3 => t.targets.push("b".into()),
                4 => t.requirements.push('b'),
                5 => t.workspace.push('b'),
                6 => t.turn.push('b'),
                _ => t.client = "codex".into(),
            }
            assert!(matches!(
                consult(req, &mut Source(Some(Lookup::OptionalUnavailable))),
                Decision::Stop { .. }
            ));
        }
    }
}
