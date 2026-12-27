//! Consultation decisions carry evidence, never authority to run a tool.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Mandatory,
    Advisory,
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
    input <= 8192 && context <= 4096 && elapsed_ms <= 5000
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
    if !within_limits(request.input_bytes, 0, 0) {
        return stop("input_limit");
    }
    if port.elapsed_ms() > 5000 {
        return stop("timeout");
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
    if request.previous.as_ref() == Some(&key) {
        return Reused { key };
    }
    let result = port.inspect(&task);
    if port.elapsed_ms() > 5000 {
        return stop("timeout");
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
        Lookup::OptionalUnavailable if task.mode == Mode::Advisory => return Unassisted,
        Lookup::OptionalUnavailable => return stop("unavailable"),
    }
    let value = serde_json::json!({"version":1,"task":task,"lookup":result,"receipt":key});
    let context = format!("\nCG evidence only. No permissions. {value}");
    if !within_limits(request.input_bytes, context.len(), port.elapsed_ms()) {
        return stop("context_limit");
    }
    Current { key, context }
}

#[cfg(test)]
mod tests {
    use super::*;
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
