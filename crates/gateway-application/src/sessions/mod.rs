//! Shared structured-task contracts, owned by EPIC-08 (#272).
//!
//! Transport adapters supply authenticated ownership separately from commands.
//! The coordinator owns lifecycle; trusted ports supply current authority and storage.
mod admission;
pub mod attempts;
mod authority;
pub mod boundary;
mod contracts;
mod coordinator;
pub mod development;
mod journal;
pub mod result;
mod semantic_artifact;
mod semantic_clarification;
pub use semantic_artifact::*;
mod verification;

/// Keep malformed persisted input distinct from failed authority or storage checks.
fn invalid_input<E>(_: E) -> SessionError {
    SessionError::InvalidInput
}
pub use admission::*;
pub use authority::*;
pub use contracts::*;
pub use coordinator::*;
pub use journal::*;
pub use semantic_clarification::*;
pub use verification::*;

mod connector_goals;
mod effect_claim;
mod goal_observation;
mod pre_execution_goal;
mod pre_execution_source;
mod proposal_generation;
mod resources;
pub mod scoped_snapshots;
pub use connector_goals::*;
pub use effect_claim::*;
pub use goal_observation::*;
pub use pre_execution_goal::*;
pub use pre_execution_source::{ConnectorRequestIdentity, connector_request_digest};
pub use proposal_generation::*;
pub use resources::*;

mod before_snapshot;
pub use before_snapshot::*;
