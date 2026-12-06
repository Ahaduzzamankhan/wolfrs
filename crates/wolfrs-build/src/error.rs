//! Build orchestration failures.

use std::path::PathBuf;

use wolfrs_store::StoreError;

/// Failure while preparing or running a Stage 1 Cargo build.
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// An I/O failure while preparing build inputs.
    #[error("could not access `{}`: {source}", path.display())]
    Io {
        /// Path being accessed.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The store rejected a package read or materialization.
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    /// A vendor checksum manifest could not be serialized.
    #[error("could not write vendor checksum manifest: {0}")]
    Checksum(String),
    /// The `cargo` process could not be started.
    #[error("could not start `{}`: {source}", program.display())]
    Spawn {
        /// Program that failed to start.
        program: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The Cargo invocation produced non-UTF-8 output that could not be kept.
    #[error("cargo output is not valid UTF-8: {0}")]
    Output(String),
}
