//! Trust-policy preflight for compile-time code execution.
//!
//! The policy engine lives in `wolfrs-security`; this module adds the registry
//! download step used by `add`/`install` and re-exports the shared types.

use std::fmt;

use wolfrs_download::DownloadCoordinator;
use wolfrs_registry::{RegistryBackend, SparseHttpRegistry};

pub use wolfrs_security::{
    CompileTimeFacts as CrateFacts, PolicyDecision, SecurityError, decide, facts_from_crate_bytes,
};

/// Failure while inspecting a crate manifest or archive.
#[derive(Debug)]
pub enum PolicyError {
    /// An I/O failure while reading an archive or temporary file.
    Io(String),
    /// A registry lookup or download failed.
    Registry(String),
    /// The crate itself could not be inspected.
    Security(SecurityError),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(text) => formatter.write_str(&format!("io error: {text}")),
            Self::Registry(text) => formatter.write_str(&format!("registry error: {text}")),
            Self::Security(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PolicyError {}

impl From<SecurityError> for PolicyError {
    fn from(error: SecurityError) -> Self {
        Self::Security(error)
    }
}

/// Downloads a registry crate and extracts its compile-time facts.
///
/// The download is verified against the registry checksum before the archive
/// is inspected.
pub async fn check_registry_crate(
    registry: &SparseHttpRegistry,
    name: &str,
    version: &str,
    expected_cksum: &str,
) -> Result<CrateFacts, PolicyError> {
    let url = registry
        .download_url(name, version, expected_cksum)
        .await
        .map_err(|source| PolicyError::Registry(source.to_string()))?;
    let directory = tempfile::tempdir().map_err(|source| PolicyError::Io(source.to_string()))?;
    let destination = directory.path().join("crate");
    let coordinator = DownloadCoordinator::with_defaults(2);
    coordinator
        .download(&url, expected_cksum, &destination)
        .await
        .map_err(|source| PolicyError::Registry(source.to_string()))?;
    let bytes =
        std::fs::read(&destination).map_err(|source| PolicyError::Io(source.to_string()))?;
    facts_from_crate_bytes(&bytes).map_err(PolicyError::from)
}
