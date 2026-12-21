//! Trusted host ports for local deadlines and synchronous waves.
use std::{fmt::Debug, time::Instant};

/// All samples and supplied deadlines must use the same monotonic time base.
pub trait Clock: Debug + Send + Sync {
    fn monotonic(&self) -> Instant;
}

pub type Job<'a> = Box<dyn FnOnce() + Send + 'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutionFailed;

/// Consume each job once, in any order. Drain started work before returning
/// even after a panic or admission failure. Zero capacity means unavailable.
pub trait Executor: Send + Sync {
    fn capacity(&self) -> usize;
    fn execute(&self, jobs: Vec<Job<'_>>) -> Result<(), ExecutionFailed>;
}

#[cfg(test)]
#[path = "../tests/support/manual_clock.rs"]
pub(crate) mod manual_clock;
