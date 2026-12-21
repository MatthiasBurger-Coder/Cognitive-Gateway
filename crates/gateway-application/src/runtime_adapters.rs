//! Standard-library defaults for trusted hosts.
use crate::execution::{Clock, ExecutionFailed, Executor, Job};
use std::{thread, time::Instant};

#[derive(Debug)]
pub struct SystemClock;
impl Clock for SystemClock {
    fn monotonic(&self) -> Instant {
        Instant::now()
    }
}

pub struct ScopedWorkers;
impl Executor for ScopedWorkers {
    fn capacity(&self) -> usize {
        32
    }

    fn execute(&self, jobs: Vec<Job<'_>>) -> Result<(), ExecutionFailed> {
        if jobs.len() > self.capacity() {
            return Err(ExecutionFailed);
        }
        thread::scope(|scope| {
            let mut workers = Vec::with_capacity(jobs.len());
            let mut failed = false;
            for job in jobs {
                match thread::Builder::new().spawn_scoped(scope, job) {
                    Ok(worker) => workers.push(worker),
                    Err(_) => {
                        failed = true;
                        break;
                    }
                }
            }
            // Never short-circuit joins. An unjoined second panic would unwind the scope.
            for worker in workers {
                failed |= worker.join().is_err();
            }
            if failed { Err(ExecutionFailed) } else { Ok(()) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn saturation_rejects_before_dispatch_and_panics_drain_all_workers() {
        let finished = AtomicBool::new(false);
        let mark = || finished.store(true, Ordering::SeqCst);
        let jobs = (0..=ScopedWorkers.capacity())
            .map(|_| Box::new(mark) as Job<'_>)
            .collect();
        assert_eq!(ScopedWorkers.execute(jobs), Err(ExecutionFailed));
        assert!(!finished.load(Ordering::SeqCst));
        let jobs: Vec<Job<'_>> = vec![
            Box::new(|| panic!("first")),
            Box::new(mark),
            Box::new(|| panic!("second")),
        ];
        assert_eq!(ScopedWorkers.execute(jobs), Err(ExecutionFailed));
        assert!(finished.load(Ordering::SeqCst));
    }
}
