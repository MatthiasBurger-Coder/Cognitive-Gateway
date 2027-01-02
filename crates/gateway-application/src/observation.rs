//! Host-issued identifiers only. No method names, wire IDs or payloads.
mod guard;
use crate::sessions::development::Assignment;
pub use guard::{OperationGuard, OperationTrace};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    Pi,
    Codex,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationContext {
    pub binding: Option<String>,
    pub instance: u64,
    pub request: u64,
    pub attempt: u32,
}

impl ObservationContext {
    /// Correlation is not authorization. Resolve the assignment independently.
    pub fn binding(assignment: &Assignment, client: Client) -> Option<String> {
        assignment.validate().ok()?;
        digest(&("cg.trace.v1", client, assignment))
    }
}

pub(crate) fn digest(value: &impl Serialize) -> Option<String> {
    Some(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).ok()?)
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Delivery,
    Worker,
    Dispatch,
    Handle,
    Tool,
    Facade,
    OutputCheck,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Returned,
    Cancelled,
    Denied,
    Timeout,
    Panic,
    Unknown,
    Validation,
    Failed,
    Transport,
}

/// Sequence is local to one request. A start has neither outcome nor duration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub context: ObservationContext,
    pub span: u64,
    pub parent: Option<u64>,
    pub operation: Operation,
    pub sequence: u64,
    pub elapsed_us: Option<u64>,
    pub outcome: Option<Outcome>,
}

/// Implementors must be nonblocking and panic-free, including on loss.
/// The port is optional and cannot report a decision to the caller.
pub trait ObservabilityPort: Send + Sync {
    fn observe(&self, event: Event);
}
