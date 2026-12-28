use super::*;
use crate::execution::manual_clock::ManualClock;
use std::{sync::Mutex, time::Duration};

struct Host {
    clock: std::sync::Arc<ManualClock>,
    reads: usize,
    reply: fn(&Binding) -> Read,
    staged: Vec<(String, String, bool)>,
    delay: Duration,
    delivered: bool,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            clock: std::sync::Arc::new(ManualClock(Mutex::new(Instant::now()))),
            reads: 0,
            reply: |b| Read::NoMatch(b.clone()),
            staged: vec![],
            delay: Duration::ZERO,
            delivered: true,
        }
    }
}

impl TurnPort for Host {
    fn inspect(&mut self, binding: &Binding) -> Read {
        self.reads += 1;
        (self.reply)(binding)
    }

    fn stage(&mut self, _: &Binding, original: &str, context: &str, warning: bool) -> bool {
        *self.clock.0.lock().unwrap() += self.delay;
        self.staged.push((original.into(), context.into(), warning));
        self.delivered
    }
}

impl Host {
    fn run(&mut self, turns: &mut Turns, req: Submission<'_>) -> Decision {
        turns.consult(req, &*self.clock.clone(), self)
    }
}

fn scope() -> Scope {
    Scope::Project {
        workspace: "w".into(),
        project: "p".into(),
        revision: "r".into(),
        issue: Some("#588".into()),
        targets: vec!["lib.rs".into()],
    }
}

fn human<'a>(turn: &'a str, scope: &'a Scope) -> Submission<'a> {
    Submission {
        event: Event::Human,
        original: "Private question?",
        turn,
        scope,
        policy: "v1",
        project: Project::Gateway,
        enabled: true,
        admitted: true,
    }
}

fn candidate(b: &Binding, id: &str, eligibility: Eligibility) -> Candidate {
    Candidate {
        binding: b.clone(),
        id: id.into(),
        eligibility,
        excerpt: format!("excerpt-{id}"),
    }
}

#[test]
fn distinct_submissions_retry_and_continuation() {
    for client in [Client::Pi, Client::Codex] {
        let mut turns = Turns::new(client, "s".into());
        let mut host = Host::default();
        let scope = scope();
        for id in ["first", "second"] {
            let req = || human(id, &scope);
            let Decision::Ready(r) = host.run(&mut turns, req()) else {
                panic!()
            };
            assert_eq!(r.binding.turn, id);
            assert_eq!(r.status, "no_match");
            assert_eq!(host.run(&mut turns, req()), Decision::Retry);
            assert_eq!(
                host.run(
                    &mut turns,
                    Submission {
                        original: "changed",
                        ..req()
                    }
                ),
                Decision::Stopped("conflicting_retry")
            );
            assert_eq!(
                host.run(
                    &mut turns,
                    Submission {
                        event: Event::Continuation,
                        ..req()
                    }
                ),
                Decision::Excluded("continuation")
            );
        }
        assert_eq!((host.reads, host.staged.len()), (2, 2));
    }
}

#[test]
fn mixed_evidence_and_session_isolation() {
    let mut turns = Turns::new(Client::Pi, "s".into());
    let mut host = Host {
        reply: |b| {
            let mut foreign = candidate(b, "other", Eligibility::CurrentFact);
            foreign.binding.session = "foreign".into();
            Read::Hits(vec![
                candidate(b, "fact", Eligibility::CurrentFact),
                candidate(b, "lesson", Eligibility::ValidatedLesson),
                candidate(b, "revoked", Eligibility::Withheld),
                foreign,
                candidate(b, "local", Eligibility::SessionFact),
            ])
        },
        ..Host::default()
    };
    let Decision::Ready(r) = host.run(&mut turns, human("a", &scope())) else {
        panic!()
    };
    assert_eq!(r.evidence, ["fact", "lesson"]);
    assert!(!serde_json::to_string(&r).unwrap().contains("Private"));
    assert_eq!(host.staged[0].0, "Private question?");
    assert!(!host.staged[0].1.contains("revoked"));
    assert!(!host.staged[0].1.contains("other"));
    let Decision::Ready(r) = host.run(
        &mut turns,
        Submission {
            project: Project::Other,
            ..human("b", &Scope::Session)
        },
    ) else {
        panic!()
    };
    assert_eq!(r.evidence, ["local"]);
    assert!(!host.staged[1].1.contains("lesson"));
}

#[test]
fn exclusions_and_failures() {
    let mut turns = Turns::new(Client::Codex, "s".into());
    let mut host = Host::default();
    let scope = scope();
    let req = || human("a", &scope);
    assert_eq!(
        host.run(
            &mut turns,
            Submission {
                event: Event::Inspection,
                ..req()
            }
        ),
        Decision::Excluded("inspection")
    );
    assert_eq!(
        host.run(
            &mut turns,
            Submission {
                admitted: false,
                ..req()
            }
        ),
        Decision::Stopped("denied")
    );
    assert_eq!(
        host.run(
            &mut turns,
            Submission {
                enabled: false,
                ..req()
            }
        ),
        Decision::Stopped("opted_out")
    );
    assert_eq!(host.reads, 0);
    host.reply = |_| Read::OptionalUnavailable;
    assert_eq!(
        host.run(&mut turns, req()),
        Decision::Stopped("unavailable")
    );
    let advisory = |id| Submission {
        project: Project::Other,
        ..human(id, &scope)
    };
    host.reply = |_| Read::DispatchFailed;
    assert_eq!(
        host.run(&mut turns, advisory("b")),
        Decision::Stopped("dispatch_failed")
    );
    host.reply = |_| Read::Denied;
    assert_eq!(
        host.run(&mut turns, advisory("c")),
        Decision::Stopped("denied")
    );
    host.reply = |b| {
        Read::NoMatch(Binding {
            policy: "old".into(),
            ..b.clone()
        })
    };
    assert_eq!(
        host.run(&mut turns, advisory("d")),
        Decision::Stopped("stale")
    );
    assert!(host.staged.is_empty());
    host.reply = |_| Read::OptionalUnavailable;
    assert!(matches!(
        host.run(&mut turns, advisory("e")),
        Decision::Ready(_)
    ));
    assert!(host.staged[0].2 && host.staged[0].1.is_empty());
    host.delivered = false;
    assert_eq!(
        host.run(&mut turns, advisory("f")),
        Decision::Stopped("missing_delivery")
    );
}

#[test]
fn inclusive_limits_and_late_stage() {
    for client in [Client::Pi, Client::Codex] {
        let mut turns = Turns::new(client, "s".into());
        let mut host = Host {
            reply: |b| {
                let mut item = candidate(b, "id", Eligibility::CurrentFact);
                let overhead =
                    serde_json::to_string(&serde_json::json!({"version":1,"advisory":[["id",""]]}))
                        .unwrap()
                        .len();
                item.excerpt = "z".repeat(4096 - overhead + usize::from(b.turn == "over"));
                Read::Hits(vec![item])
            },
            delay: Duration::from_secs(5),
            ..Host::default()
        };
        let scope = scope();
        let input = "ü".repeat(4096);
        let req = |id| Submission {
            original: &input,
            ..human(id, &scope)
        };
        assert_eq!(
            host.run(
                &mut turns,
                Submission {
                    original: &format!("{input}a"),
                    ..req("long")
                }
            ),
            Decision::Stopped("input_limit")
        );
        assert_eq!(
            host.run(&mut turns, req("over")),
            Decision::Stopped("context_limit")
        );
        assert!(matches!(
            host.run(&mut turns, req("exact")),
            Decision::Ready(_)
        ));
        assert_eq!(host.staged[0].1.len(), 4096);
        assert_eq!(host.run(&mut turns, req("exact")), Decision::Retry);
        host.delay += Duration::from_nanos(1);
        assert_eq!(
            host.run(&mut turns, req("late")),
            Decision::Stopped("timeout")
        );
        assert_eq!(
            host.run(&mut turns, req("exact")),
            Decision::Stopped("timeout")
        );
        assert_eq!(host.reads, 3);
    }
}
