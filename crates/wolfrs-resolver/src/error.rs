//! Typed errors for dependency resolution.

use thiserror::Error;
use wolfrs_core::{ErrorCode, ErrorDomain, WolfError};

/// Error code for an unsatisfiable version or feature conflict.
pub const NO_SOLUTION: ErrorCode = ErrorCode::new(ErrorDomain::Resolve, 1);
/// Error code for malformed version requirements or features.
pub const INVALID_REQUIREMENT: ErrorCode = ErrorCode::new(ErrorDomain::Resolve, 2);
/// Error code for a duplicate native `links` name.
pub const DUPLICATE_LINKS: ErrorCode = ErrorCode::new(ErrorDomain::Resolve, 3);
/// Error code for an unavailable or unknown package.
pub const UNKNOWN_PACKAGE: ErrorCode = ErrorCode::new(ErrorDomain::Resolve, 4);
/// Error code for resolver execution bounds being exceeded.
pub const RESOLVER_LIMIT: ErrorCode = ErrorCode::new(ErrorDomain::Resolve, 5);

/// Failure raised while resolving a dependency graph.
#[derive(Debug, Error)]
pub enum ResolveError {
    /// No assignment satisfies all constraints.
    #[error("no solution: {reason}")]
    NoSolution {
        /// Solver explanation or conflict summary.
        reason: String,
    },
    /// A version requirement cannot be parsed.
    #[error("invalid version requirement `{value}` for `{package}`: {reason}")]
    InvalidRequirement {
        /// Package carrying the requirement.
        package: String,
        /// Offending requirement text.
        value: String,
        /// Why parsing failed.
        reason: String,
    },
    /// Two selected crates use the same native `links` name.
    #[error("native library `{links}` is provided by both `{first}` and `{second}`")]
    DuplicateLinks {
        /// Conflicting `links` value.
        links: String,
        /// First provider.
        first: String,
        /// Second provider.
        second: String,
    },
    /// The registry has no data for a package.
    #[error("package `{name}` was not found in any configured registry")]
    UnknownPackage {
        /// Missing package name.
        name: String,
    },
    /// Resolver execution bounds were exceeded.
    #[error("resolver limit exceeded: {reason}")]
    Limit {
        /// Bound that was exceeded.
        reason: String,
    },
}

impl ResolveError {
    /// Returns the stable machine-readable code for this failure.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::NoSolution { .. } => NO_SOLUTION,
            Self::InvalidRequirement { .. } => INVALID_REQUIREMENT,
            Self::DuplicateLinks { .. } => DUPLICATE_LINKS,
            Self::UnknownPackage { .. } => UNKNOWN_PACKAGE,
            Self::Limit { .. } => RESOLVER_LIMIT,
        }
    }

    /// Returns an actionable remediation hint where one is known.
    #[must_use]
    pub const fn remediation(&self) -> Option<&'static str> {
        match self {
            Self::NoSolution { .. } => {
                Some("Loosen conflicting version requirements or remove conflicting features.")
            }
            Self::InvalidRequirement { .. } => Some("Use Cargo-compatible SemVer requirements."),
            Self::DuplicateLinks { .. } => {
                Some("Remove one of the crates providing the same `links` value.")
            }
            Self::UnknownPackage { .. } => {
                Some("Check the package name and configured registries.")
            }
            Self::Limit { .. } => {
                Some("Reduce graph depth or contact maintainers; the graph is pathological.")
            }
        }
    }
}

impl From<ResolveError> for WolfError {
    fn from(error: ResolveError) -> Self {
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
