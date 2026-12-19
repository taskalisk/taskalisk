//! Opt-in Axio shadow observation for `taskalisk admit`.
//!
//! The shadow service depends on [`ports::AxioEvaluator`] and
//! [`ports::AxioArtifactStore`]. Process and filesystem adapters encode and
//! decode at that boundary. The service itself performs no I/O.

mod ports;
mod process;
mod shadow;
mod store;
mod wire;

pub use process::ProcessAxio;
pub use shadow::{ReviewEvidence, ShadowInput, run};
pub use store::FsArtifactStore;
