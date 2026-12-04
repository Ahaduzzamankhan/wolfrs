//! Unified error taxonomy and stable machine error codes.

use std::error::Error;
use std::fmt;

use crate::exit::ExitCode;

/// Subsystem that owns an [`ErrorCode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorDomain {
    /// Shared domain primitives.
    Core,
    /// Command-line parsing and dispatch.
    Cli,
    /// Configuration loading and merging.
    Config,
    /// Manifest and lockfile handling.
    Manifest,
    /// Dependency resolution.
    Resolve,
    /// Registry transport and index handling.
    Registry,
    /// Archive download transport.
    Download,
    /// Content-addressed package storage.
    Store,
    /// Trust policies, audits, and sandboxing.
    Security,
    /// Build orchestration and tool execution.
    Build,
    /// Artifact caching.
    Cache,
    /// Diagnostic rendering.
    Diagnostics,
}

impl ErrorDomain {
    /// Returns the stable uppercase code used in machine-readable errors.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "CORE",
            Self::Cli => "CLI",
            Self::Config => "CFG",
            Self::Manifest => "MAN",
            Self::Resolve => "RES",
            Self::Registry => "REG",
            Self::Download => "DL",
            Self::Store => "STORE",
            Self::Security => "SEC",
            Self::Build => "BLD",
            Self::Cache => "CACHE",
            Self::Diagnostics => "DIAG",
        }
    }

    /// Returns the default exit code for failures in this subsystem.
    #[must_use]
    pub const fn default_exit_code(self) -> ExitCode {
        match self {
            Self::Core | Self::Diagnostics => ExitCode::General,
            Self::Cli | Self::Config | Self::Manifest => ExitCode::Cli,
            Self::Resolve => ExitCode::Resolution,
            Self::Registry | Self::Download => ExitCode::Network,
            Self::Store | Self::Security => ExitCode::Integrity,
            Self::Build | Self::Cache => ExitCode::Build,
        }
    }
}

/// Stable machine-readable error identifier such as `WOLF-RES-003`.
///
/// Codes are part of the public CLI contract and must not be renumbered once
/// released. The numeric component occupies three digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorCode {
    domain: ErrorDomain,
    number: u16,
}

impl ErrorCode {
    /// Error code returned by commands whose implementation ships in a later
    /// roadmap phase.
    pub const NOT_IMPLEMENTED: Self = Self::new(ErrorDomain::Cli, 1);

    /// Error code used when a diagnostic could not be written to its sink.
    pub const DIAGNOSTIC_IO: Self = Self::new(ErrorDomain::Diagnostics, 1);

    /// Creates a machine error code.
    ///
    /// `number` must be in `1..=999`; WOLFRS uses named constants rather than
    /// ad-hoc values so released codes remain stable.
    #[must_use]
    pub const fn new(domain: ErrorDomain, number: u16) -> Self {
        Self { domain, number }
    }

    /// Returns the owning subsystem.
    #[must_use]
    pub const fn domain(self) -> ErrorDomain {
        self.domain
    }

    /// Returns the numeric component of the code.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.number
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "WOLF-{}-{:03}",
            self.domain.as_str(),
            self.number
        )
    }
}

/// Unified error type carried across crate boundaries.
///
/// Messages are expected to be pre-scrubbed of credentials. Construct subsystem
/// errors with [`WolfError::new`], attach an actionable hint with
/// [`WolfError::with_remediation`], and wrap the underlying cause with
/// [`WolfError::with_source`].
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct WolfError {
    code: ErrorCode,
    exit_code: ExitCode,
    message: String,
    remediation: Option<String>,
    #[source]
    source: Option<Box<dyn Error + Send + Sync + 'static>>,
}

impl WolfError {
    /// Creates an error with an explicit code and exit code.
    #[must_use]
    pub fn new(code: ErrorCode, exit_code: ExitCode, message: impl Into<String>) -> Self {
        Self {
            code,
            exit_code,
            message: message.into(),
            remediation: None,
            source: None,
        }
    }

    /// Creates an error using the subsystem's default exit code.
    #[must_use]
    pub fn for_domain(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::new(code, code.domain().default_exit_code(), message)
    }

    /// Attaches an actionable remediation hint for `wolfrs-diagnostics`.
    #[must_use]
    pub fn with_remediation(mut self, remediation: impl Into<String>) -> Self {
        self.remediation = Some(remediation.into());
        self
    }

    /// Attaches the underlying cause of this error.
    #[must_use]
    pub fn with_source(mut self, source: impl Error + Send + Sync + 'static) -> Self {
        self.source = Some(Box::new(source));
        self
    }

    /// Builds the structured error returned by commands that are not part of
    /// the current implementation phase.
    ///
    /// WOLFRS never fakes success for an unimplemented command; callers receive
    /// this explicit error instead.
    #[must_use]
    pub fn not_implemented(command: &str) -> Self {
        Self::new(
            ErrorCode::NOT_IMPLEMENTED,
            ExitCode::Cli,
            format!("`{command}` is not implemented yet"),
        )
        .with_remediation(
            "This command is planned for a later roadmap phase; run `wolfrs --help` for the current command tree.",
        )
    }

    /// Returns the stable machine-readable error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    /// Returns the deterministic process exit code.
    #[must_use]
    pub const fn exit_code(&self) -> ExitCode {
        self.exit_code
    }

    /// Returns the human-readable error message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the optional remediation hint.
    #[must_use]
    pub fn remediation(&self) -> Option<&str> {
        self.remediation.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_render_with_three_digits() {
        assert_eq!(
            ErrorCode::new(ErrorDomain::Resolve, 3).to_string(),
            "WOLF-RES-003"
        );
        assert_eq!(
            ErrorCode::new(ErrorDomain::Download, 42).to_string(),
            "WOLF-DL-042"
        );
        assert_eq!(ErrorCode::NOT_IMPLEMENTED.to_string(), "WOLF-CLI-001");
    }

    #[test]
    fn domains_map_to_the_documented_exit_codes() {
        assert_eq!(ErrorDomain::Core.default_exit_code(), ExitCode::General);
        assert_eq!(ErrorDomain::Cli.default_exit_code(), ExitCode::Cli);
        assert_eq!(ErrorDomain::Config.default_exit_code(), ExitCode::Cli);
        assert_eq!(ErrorDomain::Manifest.default_exit_code(), ExitCode::Cli);
        assert_eq!(
            ErrorDomain::Resolve.default_exit_code(),
            ExitCode::Resolution
        );
        assert_eq!(ErrorDomain::Registry.default_exit_code(), ExitCode::Network);
        assert_eq!(ErrorDomain::Download.default_exit_code(), ExitCode::Network);
        assert_eq!(ErrorDomain::Store.default_exit_code(), ExitCode::Integrity);
        assert_eq!(
            ErrorDomain::Security.default_exit_code(),
            ExitCode::Integrity
        );
        assert_eq!(ErrorDomain::Build.default_exit_code(), ExitCode::Build);
        assert_eq!(ErrorDomain::Cache.default_exit_code(), ExitCode::Build);
    }

    #[test]
    fn not_implemented_error_is_explicit_and_actionable() {
        let error = WolfError::not_implemented("wolfrs build");
        assert_eq!(error.code(), ErrorCode::NOT_IMPLEMENTED);
        assert_eq!(error.exit_code(), ExitCode::Cli);
        assert_eq!(error.message(), "`wolfrs build` is not implemented yet");
        assert!(error.remediation().is_some());
    }

    #[test]
    fn source_chain_is_preserved() {
        let cause = std::io::Error::new(std::io::ErrorKind::NotFound, "missing index");
        let error = WolfError::for_domain(
            ErrorCode::new(ErrorDomain::Registry, 2),
            "could not read registry index",
        )
        .with_source(cause);
        assert!(error.source().is_some());
    }
}
