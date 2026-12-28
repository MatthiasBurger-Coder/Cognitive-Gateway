use super::*;
use crate::session_store::repair_attempts::journal_key;
use gateway_application::sessions::attempts::{recurrence::*, *};
use serde_json::Value;

struct ResultSource(Outcome);
impl ChangeVerifier for ResultSource {
    fn observe(&self, _: &Assignment) -> Result<Checks, SessionError> {
        Ok(Checks {
            ids: [1, 2, 3],
            results: [self.0, Outcome::Verified, Outcome::Verified],
            workflow: self.0,
        })
    }
}

fn reference_id(n: u64) -> AttemptRef {
    AttemptRef::try_from(format!("{n:064x}")).unwrap()
}

#[derive(Clone)]
struct Feed {
    reader: Reader,
    task: RepairTask,
    records: Vec<(AttemptRef, AttemptEvidence)>,
}

impl Feed {
    fn new(a: &Assignment) -> Self {
        Self {
            reader: Reader::Status,
            task: RepairTask {
                scope: a.scope.clone(),
                owner: a.owner.clone(),
                worktree: reference_id(10),
                session: a.session.clone(),
                run: a.run.clone(),
                repository: a.repository,
                issue: a.issue,
            },
            records: Vec::new(),
        }
    }
    fn add(
        &mut self,
        repo: &PostgresSessionStore,
        a: &Assignment,
        n: u64,
        result: Outcome,
    ) -> AttemptRef {
        let mut a = a.clone();
        a.attempt = n;
        a.head = format!("{:040x}", 100 + n);
        let receipt = repo.assess_development(&a, &ResultSource(result)).unwrap();
        let id = reference_id(n);
        self.records.push((
            id.clone(),
            AttemptEvidence {
                development_key: AttemptRef::try_from(receipt.key().to_owned()).unwrap(),
                hypothesis: reference_id(21),
                change: reference_id(n + 100),
                counterevidence: reference_id(n + 200),
                applicability: reference_id(24),
                check: reference_id(25),
                target: reference_id(26),
                failure_class: (result == Outcome::Failed).then(|| reference_id(27)),
                evidence_revision: reference_id(28),
                transient: false,
            },
        ));
        id
    }
}
impl AttemptSource for Feed {
    fn authorize(&self, task: &RepairTask) -> Result<(), SessionError> {
        if self.task == *task {
            Ok(())
        } else {
            Err(SessionError::ScopeDenied)
        }
    }
    fn current(
        &self,
        task: &RepairTask,
        id: &AttemptRef,
    ) -> Result<Option<AttemptEvidence>, SessionError> {
        self.authorize(task)?;
        Ok(self
            .records
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, e)| e.clone()))
    }
}

fn no_promotions(repo: &PostgresSessionStore) {
    for table in ["cg_verified_executions", "cg_memory_decisions"] {
        let row = repo
            .database()
            .get()
            .unwrap()
            .query_one(
                &format!("SELECT count(*) FROM {table} WHERE scope=$1"),
                &[&repo.store.scope().as_str()],
            )
            .unwrap();
        assert_eq!(row.get::<_, i64>(0), 0);
    }
}

// Rewrite only the disposable PostgreSQL fixture to force exact ties and expiry.
fn set_times(repo: &PostgresSessionStore, task: &RepairTask, ms: i64) {
    repo.store
        .transact(&journal_key(task).unwrap(), &Value::Null, |rows| {
            for row in rows.as_array_mut().unwrap() {
                row["received_ms"] = ms.into();
            }
            Ok::<_, SessionError>(())
        })
        .unwrap()
}

#[test]
fn postgres_repair_order_replay_and_zero_success_projection() {
    let Some(repo) = repository() else { return };
    let task = completed_task(&repo);
    let mut feed = Feed::new(&task);
    let a = feed.add(&repo, &task, 1, Outcome::Failed);
    let b = feed.add(&repo, &task, 2, Outcome::Verified);
    // A verified development receipt alone has no #526 attempt identity.
    assert!(repo.diagnostics(&feed.task, &feed).unwrap().is_empty());
    assert_eq!(repo.record_attempt(&feed.task, &a, &feed), Ok(1));
    assert_eq!(repo.record_attempt(&feed.task, &b, &feed), Ok(2));
    repo.archive_terminal().unwrap();
    let first = repo.diagnostics(&feed.task, &feed).unwrap();
    assert_eq!(first[0].head, format!("{:040x}", 101));
    assert_eq!(first[1].head, format!("{:040x}", 102));
    set_times(&repo, &feed.task, first[1].received_ms);
    let peer = reconnect(&repo);
    assert_eq!(peer.record_attempt(&feed.task, &b, &feed), Ok(2));
    assert_eq!(peer.record_attempt(&feed.task, &a, &feed), Ok(1));
    let rows = peer.diagnostics(&feed.task, &feed).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].received_ms, rows[1].received_ms);
    assert_eq!(rows[0].id, a);
    assert_eq!(rows[1].id, b);
    assert_eq!(rows[0].result, Outcome::Failed);
    assert_eq!(rows[1].result, Outcome::Verified);
    assert_eq!(rows[0].evidence, feed.records[0].1);
    assert_eq!(rows[1].evidence, feed.records[1].1);
    no_promotions(&repo);
}

#[test]
fn postgres_repair_serializes_simultaneous_failures_and_expires_cached_refs() {
    let Some(repo) = repository() else { return };
    let task = completed_task(&repo);
    let mut feed = Feed::new(&task);
    let ids = [
        feed.add(&repo, &task, 1, Outcome::Failed),
        feed.add(&repo, &task, 2, Outcome::Failed),
    ];
    let barrier = std::sync::Barrier::new(2);
    let mut positions = std::thread::scope(|s| {
        let handles = ids.each_ref().map(|id| {
            let peer = reconnect(&repo);
            let feed = &feed;
            let barrier = &barrier;
            s.spawn(move || {
                barrier.wait();
                peer.record_attempt(&feed.task, id, feed).unwrap()
            })
        });
        handles.map(|h| h.join().unwrap())
    });
    let time = repo.diagnostics(&feed.task, &feed).unwrap()[0].received_ms;
    set_times(&repo, &feed.task, time);
    let peer = reconnect(&repo);
    assert_eq!(
        peer.record_attempt(&feed.task, &ids[0], &feed),
        Ok(positions[0])
    );
    positions.sort();
    assert_eq!(positions, [1, 2]);
    let cached = peer.diagnostics(&feed.task, &feed).unwrap();
    assert_eq!(cached.len(), 2);
    assert_eq!(cached[0].received_ms, cached[1].received_ms);
    set_times(&repo, &feed.task, cached[0].received_ms - 30 * 86_400_000);
    assert!(peer.diagnostics(&feed.task, &feed).unwrap().is_empty());
    assert!(
        peer.record_attempt(&feed.task, &cached[0].id, &feed)
            .is_err()
    );
    no_promotions(&repo);
}

#[test]
fn postgres_repair_rejects_foreign_incomplete_cancelled_revoked_and_quarantined() {
    let Some(repo) = repository() else { return };
    let mut task = completed_task(&repo);
    let mut feed = Feed::new(&task);
    let sentinel = "REDACTED_SECRET_SENTINEL";
    task.paths.insert(sentinel.to_string());
    let cancelled = feed.add(&repo, &task, 1, Outcome::Cancelled);
    assert_eq!(
        repo.record_attempt(&feed.task, &cancelled, &feed),
        Err(SessionError::InvalidState)
    );
    let a = feed.add(&repo, &task, 2, Outcome::Failed);
    let b = feed.add(&repo, &task, 3, Outcome::Failed);
    assert!(AttemptRef::try_from(sentinel.to_owned()).is_err());
    let mut foreign = feed.task.clone();
    foreign.worktree = reference_id(999);
    assert_eq!(
        repo.record_attempt(&foreign, &a, &feed),
        Err(SessionError::ScopeDenied)
    );
    assert_eq!(
        repo.record_attempt(&feed.task, &reference_id(700), &feed),
        Err(SessionError::AuthorityDenied)
    );
    assert_eq!(repo.record_attempt(&feed.task, &a, &feed), Ok(1));
    assert_eq!(repo.record_attempt(&feed.task, &b, &feed), Ok(2));
    assert_eq!(
        repo.diagnostics(&foreign, &feed),
        Err(SessionError::ScopeDenied)
    );
    let mut alias = feed.clone();
    alias.records[1].0 = reference_id(60);
    assert_eq!(
        repo.record_attempt(&feed.task, &reference_id(60), &alias),
        Err(SessionError::Duplicate)
    );
    let mut disputed = feed.clone();
    disputed.records[1].1.change = reference_id(555);
    assert_eq!(
        repo.record_attempt(&feed.task, &a, &disputed),
        Err(SessionError::StaleRevision)
    );
    let mut revoked = feed.clone();
    revoked.records.remove(1);
    let rows = repo.diagnostics(&feed.task, &revoked).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, b);
    assert_eq!(rows[0].ordinal, 2);
    assert!(!format!("{rows:?}").contains(sentinel));
    repo.store
        .inspect(&journal_key(&feed.task).unwrap(), |row| {
            assert!(!row.unwrap().0.contains(sentinel));
            Ok::<_, SessionError>(())
        })
        .unwrap();
    assert!(repo.record_attempt(&feed.task, &a, &feed).is_err());
    task.attempt = 3;
    task.head = format!("{:040x}", 103);
    assert_eq!(
        repo.assess_development(&task, &Source(3)),
        Err(SessionError::StaleRevision)
    );
    assert_eq!(
        repo.diagnostics(&feed.task, &feed),
        Err(SessionError::StaleRevision)
    );
    no_promotions(&repo);
}

// Feed the #482/#483 system scenario. The existing independent review of B
// must remain the only path to a positive result, including after restart.
#[cfg(unix)]
pub(super) fn bind_repair(repo: &PostgresSessionStore, task: &Assignment) {
    let mut feed = Feed::new(task);
    let failed = feed.add(repo, task, 1, Outcome::Failed);
    let receipt = repo.development_history(task).unwrap();
    let mut evidence = feed.records[0].1.clone();
    evidence.development_key = AttemptRef::try_from(receipt.key().to_owned()).unwrap();
    evidence.change = reference_id(102);
    evidence.counterevidence = reference_id(202);
    evidence.failure_class = None;
    let repaired = reference_id(2);
    feed.records.push((repaired.clone(), evidence));
    assert_eq!(repo.record_attempt(&feed.task, &failed, &feed), Ok(1));
    assert_eq!(repo.record_attempt(&feed.task, &repaired, &feed), Ok(2));
    let rows = reconnect(repo).diagnostics(&feed.task, &feed).unwrap();
    assert_eq!(rows[0].result, Outcome::Failed);
    assert_eq!(rows[1].result, Outcome::Verified);
}

impl AdvisorySource for Feed {
    fn reader(&self, task: &RepairTask) -> Result<Reader, SessionError> {
        self.authorize(task)?;
        Ok(self.reader)
    }
}

fn series(repo: &PostgresSessionStore, task: &Assignment, feed: &mut Feed, outcomes: &[Outcome]) {
    for &result in outcomes {
        let n = feed.records.len() as u64 + 1;
        let id = feed.add(repo, task, n, result);
        assert_eq!(repo.record_attempt(&feed.task, &id, feed), Ok(n));
    }
}

fn fixture_times(repo: &PostgresSessionStore, task: &RepairTask, offsets: &[i64]) {
    repo.store
        .transact(&journal_key(task).unwrap(), &Value::Null, |rows| {
            let rows = rows.as_array_mut().unwrap();
            assert_eq!(rows.len(), offsets.len());
            let start = rows[0]["received_ms"].as_i64().unwrap() - 700_000;
            for (row, offset) in rows.iter_mut().zip(offsets) {
                row["received_ms"] = (start + offset).into();
            }
            Ok::<_, SessionError>(())
        })
        .unwrap()
}

#[test]
fn postgres_repair_recurrence_window_clock_and_equivalence() {
    let Some(repo) = repository() else { return };
    let task = completed_task(&repo);
    let mut feed = Feed::new(&task);
    series(&repo, &task, &mut feed, &[Outcome::Failed; 3]);
    fixture_times(&repo, &feed.task, &[0, 240_000, 600_000]);
    assert!(
        reconnect(&repo)
            .repair_advisories(&feed.task, &feed)
            .unwrap()
            .is_empty()
    );
    fixture_times(&repo, &feed.task, &[0, 240_000, 120_000]);
    assert_eq!(
        repo.repair_advisories(&feed.task, &feed),
        Err(SessionError::StaleRevision)
    );
    fixture_times(&repo, &feed.task, &[0, 240_000, 540_000]);
    let rows = repo.diagnostics(&feed.task, &feed).unwrap();
    assert!(active(&feed.task, &rows[..2]).unwrap().is_empty());
    assert_eq!(active(&feed.task, &rows).unwrap().len(), 1);
    let mut foreign = rows.clone();
    foreign[1].task_digest = reference_id(700);
    assert_eq!(active(&feed.task, &foreign), Err(SessionError::ScopeDenied));
    let mut incomplete = rows.clone();
    incomplete[2].ordinal += 1;
    assert!(active(&feed.task, &incomplete).unwrap().is_empty());
    for change in 0..6 {
        let mut changed = rows.clone();
        let e = &mut changed[1].evidence;
        match change {
            0 => e.hypothesis = reference_id(700),
            1 => e.target = reference_id(700),
            2 => e.check = reference_id(700),
            3 => e.failure_class = Some(reference_id(700)),
            4 => e.evidence_revision = reference_id(700),
            _ => e.transient = true,
        }
        assert!(active(&feed.task, &changed).unwrap().is_empty());
    }
}

#[test]
fn postgres_repair_one_shared_advisory_until_verified_reset() {
    let Some(repo) = repository() else { return };
    let task = completed_task(&repo);
    let mut feed = Feed::new(&task);
    series(&repo, &task, &mut feed, &[Outcome::Failed; 4]);
    fixture_times(&repo, &feed.task, &[0, 240_000, 540_000, 570_000]);
    let before = repo.load(&task.owner, &task.session).unwrap();
    let barrier = std::sync::Barrier::new(4);
    let observed = std::thread::scope(|s| {
        let handles = [Reader::Pi, Reader::Codex, Reader::Pi, Reader::Codex].map(|reader| {
            let peer = reconnect(&repo);
            let mut client = feed.clone();
            client.reader = reader;
            let barrier = &barrier;
            s.spawn(move || {
                barrier.wait();
                peer.repair_advisories(&client.task, &client).unwrap()
            })
        });
        handles.map(|h| h.join().unwrap())
    });
    let status = repo.repair_advisories(&feed.task, &feed).unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(
        status[0].attempts,
        [reference_id(1), reference_id(2), reference_id(3)]
    );
    assert!(status[0].review.contains("root cause"));
    for (a, b) in [(0, 2), (1, 3)] {
        assert_eq!(observed[a].len() + observed[b].len(), 1);
        assert!(observed[a] == status || observed[b] == status);
    }
    let peer = reconnect(&repo);
    assert_eq!(
        peer.record_attempt(&feed.task, &reference_id(3), &feed),
        Ok(3)
    );
    for reader in [Reader::Pi, Reader::Codex] {
        feed.reader = reader;
        assert!(
            peer.repair_advisories(&feed.task, &feed)
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(repo.load(&task.owner, &task.session).unwrap(), before);
    feed.reader = Reader::Status;
    let mut foreign = feed.task.clone();
    foreign.worktree = reference_id(777);
    assert_eq!(
        peer.repair_advisories(&foreign, &feed),
        Err(SessionError::ScopeDenied)
    );
    // Removing supporting evidence cannot substitute [2,3,4] for [1,2,3].
    feed.records[0].0 = reference_id(900);
    assert!(
        peer.repair_advisories(&feed.task, &feed)
            .unwrap()
            .is_empty()
    );
    series(
        &peer,
        &task,
        &mut feed,
        &[Outcome::Verified, Outcome::Failed],
    );
    assert!(
        peer.repair_advisories(&feed.task, &feed)
            .unwrap()
            .is_empty()
    );
    series(&peer, &task, &mut feed, &[Outcome::Failed; 2]);
    let reopened = reconnect(&peer)
        .repair_advisories(&feed.task, &feed)
        .unwrap();
    assert_eq!(reopened.len(), 1);
    assert_ne!(reopened[0].id, status[0].id);
    assert_eq!(
        reopened[0].attempts,
        [reference_id(6), reference_id(7), reference_id(8)]
    );
    no_promotions(&repo);
}
