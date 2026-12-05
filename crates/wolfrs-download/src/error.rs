//! Typed download errors.

use thiserror::Error;
use wolfrs_core::{ErrorCode, ErrorDomain, WolfError};

/// SHA-256 authoritative verification failed.
pub const INTEGRITY_MISMATCH: ErrorCode = ErrorCode::new(ErrorDomain::Download, 1);
/// Network/transport failure.
pub const NETWORK: ErrorCode = ErrorCode::new(ErrorDomain::Download, 2);
/// Oversized `Content-Length` or stream.
pub const OVERSIZED: ErrorCode = ErrorCode::new(ErrorDomain::Download, 3);
/// Cancellation / cleanup failure.
pub const CANCELLED: ErrorCode = ErrorCode::new(ErrorDomain::Download, 4);
/// HTTPS-to-HTTP downgrade rejected.
pub const DOWNGRADE: ErrorCode = ErrorCode::new(ErrorDomain::Download, 5);
/// Local I/O failure.
pub const IO: ErrorCode = ErrorCode::new(ErrorDomain::Download, 6);
/// TLS configuration failure (bad root certificate or backend setup).
pub const TLS: ErrorCode = ErrorCode::new(ErrorDomain::Download, 7);

/// Failure raised by the download engine.
#[derive(Debug, Error)]
pub enum DownloadError {
    /// Stream SHA-256 does not match authoritative checksum.
    #[error("SHA-256 mismatch for `{url}`: expected {expected}, got {actual}")]
    IntegrityMismatch {
        /// URL.
        url: String,
        /// Expected lowercase hex.
        expected: String,
        /// Actual lowercase hex.
        actual: String,
    },
    /// Network/transport or HTTP error.
    #[error("network error for `{url}`: {reason}")]
    Network {
        /// URL.
        url: String,
        /// Reason.
        reason: String,
        /// Whether retryable.
        retryable: bool,
    },
    /// Oversized `Content-Length`/stream.
    #[error("oversized download `{url}`: {size} > {limit}")]
    Oversized {
        /// URL.
        url: String,
        /// Observed bytes.
        size: u64,
        /// Limit.
        limit: u64,
    },
    /// Cancelled.
    #[error("download `{url}` cancelled: {reason}")]
    Cancelled {
        /// URL.
        url: String,
        /// Reason.
        reason: String,
    },
    /// HTTPS-to-HTTP downgrade rejected.
    #[error("refusing insecure download transport `{url}`")]
    Downgrade {
        /// Rejected URL.
        url: String,
    },
    /// Local I/O.
    #[error("I/O error for `{path}`")]
    Io {
        /// Path.
        path: std::path::PathBuf,
        /// Underlying.
        #[source]
        source: std::io::Error,
    },
    /// TLS configuration failure.
    #[error("TLS configuration error: {reason}")]
    Tls {
        /// Reason.
        reason: String,
    },
}

impl DownloadError {
    /// Stable code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::IntegrityMismatch { .. } => INTEGRITY_MISMATCH,
            Self::Network { .. } => NETWORK,
            Self::Oversized { .. } => OVERSIZED,
            Self::Cancelled { .. } => CANCELLED,
            Self::Downgrade { .. } => DOWNGRADE,
            Self::Io { .. } => IO,
            Self::Tls { .. } => TLS,
        }
    }

    /// Whether retryable.
    #[must_use]
    pub fn retryable(&self) -> bool {
        match self {
            Self::Network { retryable, .. } => *retryable,
            Self::Cancelled { .. } | Self::Oversized { .. } => false,
            Self::Io { .. } => true,
            Self::IntegrityMismatch { .. } | Self::Downgrade { .. } | Self::Tls { .. } => false,
        }
    }

    /// Remediation.
    #[must_use]
    pub const fn remediation(&self) -> Option<&'static str> {
        match self {
            Self::IntegrityMismatch { .. } => {
                Some("Re-fetch the artifact; the stream did not match the authoritative SHA-256.")
            }
            Self::Network { .. } => {
                Some("Check connectivity and retry; HTTP 429 honors Retry-After.")
            }
            Self::Oversized { .. } => Some("Reduce artifact size or raise the configured limit."),
            Self::Cancelled { .. } => Some("Retry; `.part` files are removed on cancellation."),
            Self::Downgrade { .. } => Some("Use HTTPS; HTTPS-to-HTTP downgrades are rejected."),
            Self::Io { .. } => Some("Check permissions and disk space."),
            Self::Tls { .. } => {
                Some("Provide a PEM root certificate or use the platform trust store.")
            }
        }
    }
}

impl From<DownloadError> for WolfError {
    fn from(error: DownloadError) -> Self {
        let code = error.code();
        let message = error.to_string();
        let remediation = error.remediation();
        let mut wolf = WolfError::for_domain(code, message).with_source(error);
        if let Some(remediation) = remediation {
            wolf = wolf.with_remediation(remediation);
        }
        wolf
    }
}
