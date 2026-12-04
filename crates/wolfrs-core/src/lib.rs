//! Shared domain primitives for WOLFRS.
//!
//! This crate has no dependency on any other `wolfrs-*` crate. It owns the
//! deterministic exit-code contract, the unified error type, strongly typed
//! package/source identifiers, target triples, and credential-redaction
//! helpers used by every other crate.

pub mod error;
pub mod exit;
pub mod ids;
pub mod redaction;

pub use error::{ErrorCode, ErrorDomain, WolfError};
pub use exit::{ExitCode, ExitCodeParseError};
pub use ids::{IdError, PackageId, PackageName, SourceId, SourceKind, TargetTriple};
pub use redaction::{REDACTED, is_sensitive_key, redact_args, redact_env_vars, redact_key_value};
