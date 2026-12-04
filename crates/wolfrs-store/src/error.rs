//! Error type for the content-addressed store.

use std::path::{Path, PathBuf};

use thiserror::Error;

/// Failure modes of [`crate::Store`].
#[derive(Debug, Error)]
pub enum StoreError {
    /// A filesystem operation failed.
    #[error("store I/O failed at `{path}`: {source}")]
    Io {
        /// Path involved in the failure.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The SQLite metadata index failed.
    #[error("store index failure: {0}")]
    Database(#[from] rusqlite::Error),
    /// A digest was not 64 hexadecimal characters.
    #[error("invalid digest `{value}`: expected 64 hexadecimal characters")]
    InvalidDigest {
        /// Rejected value.
        value: String,
    },
    /// Archive bytes did not match the authoritative registry SHA-256.
    #[error("archive checksum mismatch: expected {expected}, got {actual}")]
    ArchiveMismatch {
        /// Expected lowercase hex SHA-256.
        expected: String,
        /// Actual lowercase hex SHA-256.
        actual: String,
    },
    /// An archive entry violated the extraction security policy.
    #[error("unsafe archive entry `{path}`: {reason}")]
    UnsafeEntry {
        /// Offending entry path.
        path: String,
        /// Why it was rejected.
        reason: String,
    },
    /// An archive entry used a type the store never extracts.
    #[error("archive entry `{path}` has unsupported type `{kind}`")]
    UnsupportedEntry {
        /// Offending entry path.
        path: String,
        /// Entry type name.
        kind: &'static str,
    },
    /// A decompression or size bound was exceeded.
    #[error("archive exceeds {kind} limit ({actual} > {limit})")]
    Limit {
        /// Bound that was exceeded.
        kind: &'static str,
        /// Configured limit.
        limit: u64,
        /// Observed value.
        actual: u64,
    },
    /// The gzip/tar stream could not be decoded.
    #[error("malformed `.crate` archive: {reason}")]
    MalformedArchive {
        /// Decoder message.
        reason: String,
    },
    /// The package has no manifest in the store.
    #[error("package `{name} {version}` is not in the store")]
    UnknownPackage {
        /// Package name.
        name: String,
        /// Package version.
        version: String,
    },
}

impl StoreError {
    /// Builds an [`StoreError::Io`] for `path`.
    pub(crate) fn io(path: impl AsRef<Path>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().to_path_buf(),
            source,
        }
    }
}
