//! Typed errors for registry configuration, transport, and index handling.

use std::io;
use std::path::PathBuf;

use thiserror::Error;
use wolfrs_core::{ErrorCode, ErrorDomain, WolfError};

/// Error code for registry cache or local metadata I/O failures.
pub const REGISTRY_IO: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 1);
/// Error code for malformed registry configuration or index data.
pub const INVALID_INDEX: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 2);
/// Error code for transport that violates the HTTPS security policy.
pub const INSECURE_TRANSPORT: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 3);
/// Error code for HTTP and network failures.
pub const REGISTRY_NETWORK: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 4);
/// Error code for a cache miss while offline.
pub const OFFLINE_MISS: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 5);
/// Error code for a crate absent from the registry index.
pub const CRATE_NOT_FOUND: ErrorCode = ErrorCode::new(ErrorDomain::Registry, 6);

/// Failure raised while querying a registry Backend or its cache.
#[derive(Debug, Error)]
pub enum RegistryError {
    /// A registry cache file could not be read or written.
    #[error("could not access registry cache `{path}`")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// Registry configuration or index data is malformed.
    #[error("invalid registry data for `{name}`: {reason}")]
    InvalidIndex {
        /// Crate name or logical label.
        name: String,
        /// Why the data was rejected.
        reason: String,
    },
    /// Transport would use an unapproved, insecure URL.
    #[error("refusing insecure registry transport `{url}`")]
    InsecureTransport {
        /// Rejected URL.
        url: String,
    },
    /// The registry responded with an unexpected HTTP status.
    #[error("registry request to `{url}` failed with HTTP {status}")]
    Http {
        /// Requested URL.
        url: String,
        /// Status code returned by the server.
        status: u16,
    },
    /// The HTTP transport failed.
    #[error("registry request to `{url}` failed: {source}")]
    Transport {
        /// Requested URL.
        url: String,
        /// Underlying transport failure.
        #[source]
        source: reqwest::Error,
    },
    /// A cache-only operation could not find a cached entry.
    #[error("registry cache entry `{name}` is unavailable offline")]
    Offline {
        /// Crate name or logical cache key.
        name: String,
    },
    /// The crate does not exist in the configured registry.
    #[error("crate `{name}` was not found in the registry index")]
    NotFound {
        /// Missing crate name.
        name: String,
    },
    /// A blocking cache task failed to join.
    #[error("blocking registry task failed")]
    Task {
        /// Underlying task failure.
        #[source]
        source: tokio::task::JoinError,
    },
}

impl RegistryError {
    /// Returns the stable machine-readable code for this failure.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Io { .. } | Self::Task { .. } => REGISTRY_IO,
            Self::InvalidIndex { .. } => INVALID_INDEX,
            Self::InsecureTransport { .. } => INSECURE_TRANSPORT,
            Self::Http { .. } | Self::Transport { .. } => REGISTRY_NETWORK,
            Self::Offline { .. } => OFFLINE_MISS,
            Self::NotFound { .. } => CRATE_NOT_FOUND,
        }
    }

    /// Returns an actionable remediation hint where one is known.
    #[must_use]
    pub const fn remediation(&self) -> Option<&'static str> {
        match self {
            Self::Io { .. } => {
                Some("Check registry cache permissions and available disk space, then retry.")
            }
            Self::InvalidIndex { .. } => Some("Check the registry URL and index data, then retry."),
            Self::InsecureTransport { .. } => {
                Some("Use an https:// sparse index, or explicitly allow a localhost test registry.")
            }
            Self::Http { status, .. } if *status == 429 => {
                Some("The registry rate-limited this request; wait and retry.")
            }
            Self::Http { .. } | Self::Transport { .. } => {
                Some("Check network connectivity and registry availability, then retry.")
            }
            Self::Offline { .. } => {
                Some("Run the command online once to warm the index cache, or omit --offline.")
            }
            Self::NotFound { .. } => Some("Check the crate name and the configured registry."),
            Self::Task { .. } => Some("Retry the command; if it persists, report the failure."),
        }
    }
}

impl From<RegistryError> for WolfError {
    fn from(error: RegistryError) -> Self {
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
