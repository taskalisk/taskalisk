//! Ports the shadow service depends on. Adapters implement them.

use crate::axio_domain::{MergeBundle, ShadowAudit};

/// Name the artifact store uses to publish one invocation's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactName {
    /// Repository owner.
    pub owner: String,
    /// Repository name.
    pub name: String,
    /// Pull request number.
    pub pull_request: u64,
    /// Expected head SHA.
    pub head: String,
}

/// Published bundle identity returned by the artifact store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedBundle {
    /// Filename recorded in the audit.
    pub filename: String,
}

/// Evaluates one typed merge bundle.
pub trait AxioEvaluator {
    /// Runs Axio, or a test fake, and returns a decoded outcome.
    fn evaluate(&self, bundle: &MergeBundle) -> crate::axio_domain::Evaluation;
}

/// Publishes shadow artifacts. Encoding happens inside the adapter.
pub trait AxioArtifactStore {
    /// Publishes the bundle and returns the filename the audit records.
    ///
    /// # Errors
    /// The adapter could not publish a complete bundle.
    fn publish_bundle(
        &self,
        name: &ArtifactName,
        bundle: &MergeBundle,
    ) -> Result<PublishedBundle, String>;

    /// Publishes the audit beside an already published bundle.
    ///
    /// # Errors
    /// The adapter could not publish a complete audit. A published bundle stays.
    fn publish_audit(&self, published: &PublishedBundle, audit: &ShadowAudit)
    -> Result<(), String>;
}
