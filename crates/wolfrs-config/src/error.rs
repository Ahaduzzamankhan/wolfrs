//! Typed errors for configuration discovery, parsing, and editing.

use std::io;
use std::path::PathBuf;

use thiserror::Error;
use wolfrs_core::{ErrorCode, ErrorDomain, WolfError};

/// Error code for a malformed configuration key or table path.
pub const INVALID_KEY: ErrorCode = ErrorCode::new(ErrorDomain::Config, 1);
/// Error code for a value that cannot be interpreted for its key.
pub const INVALID_VALUE: ErrorCode = ErrorCode::new(ErrorDomain::Config, 2);
/// Error code for configuration file I/O and parsing failures.
pub const CONFIG_IO: ErrorCode = ErrorCode::new(ErrorDomain::Config, 3);
/// Error code for a requested key that is not present.
pub const MISSING_KEY: ErrorCode = ErrorCode::new(ErrorDomain::Config, 4);
/// Error code for a dotted path whose intermediate value is not a table.
pub const NOT_A_TABLE: ErrorCode = ErrorCode::new(ErrorDomain::Config, 5);

/// Failure raised while loading, inspecting, or editing configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// A key is empty, too long, or contains unsupported characters.
    #[error("invalid configuration key `{key}`: {reason}")]
    InvalidKey {
        /// The rejected key.
        key: String,
        /// Why the key was rejected.
        reason: &'static str,
    },
    /// A value cannot be represented as TOML or parsed for a typed setting.
    #[error("invalid value for configuration key `{key}`: {reason}")]
    InvalidValue {
        /// The affected key.
        key: String,
        /// Why the value was rejected.
        reason: String,
    },
    /// A configuration file could not be read.
    #[error("could not read configuration file `{path}`")]
    Read {
        /// Path that failed to read.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// A configuration file is not valid TOML.
    #[error("could not parse configuration file `{path}`")]
    Parse {
        /// Path that failed to parse.
        path: PathBuf,
        /// Underlying TOML failure.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// A configuration file could not be written atomically.
    #[error("could not write configuration file `{path}`")]
    Write {
        /// Path that failed to write.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// A configuration document could not be created or edited.
    #[error("could not edit configuration file `{path}`: {reason}")]
    Edit {
        /// Path that failed to edit.
        path: PathBuf,
        /// Parser or shape failure.
        reason: String,
    },
    /// The requested key is not set in any configuration layer.
    #[error("configuration key `{key}` is not set")]
    MissingKey {
        /// The missing key.
        key: String,
    },
    /// A dotted path traversed a scalar or array instead of a table.
    #[error("configuration key `{key}` does not refer to a table")]
    NotATable {
        /// The offending key.
        key: String,
    },
}

impl ConfigError {
    /// Returns the stable machine-readable code for this failure.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidKey { .. } | Self::NotATable { .. } => INVALID_KEY,
            Self::InvalidValue { .. } => INVALID_VALUE,
            Self::Read { .. } | Self::Parse { .. } | Self::Write { .. } | Self::Edit { .. } => {
                CONFIG_IO
            }
            Self::MissingKey { .. } => MISSING_KEY,
        }
    }

    /// Returns an actionable remediation hint where one is known.
    #[must_use]
    pub const fn remediation(&self) -> Option<&'static str> {
        match self {
            Self::InvalidKey { .. } => {
                Some("Use a dotted key such as `build.linker` or `security.trust-policy`.")
            }
            Self::InvalidValue { .. } => {
                Some("Values are parsed as TOML; quote strings that contain spaces.")
            }
            Self::Read { .. } | Self::Parse { .. } | Self::Write { .. } | Self::Edit { .. } => {
                Some("Check the file permissions and TOML syntax, then retry.")
            }
            Self::MissingKey { .. } => {
                Some("Run `wolfrs config list` to inspect the keys currently in effect.")
            }
            Self::NotATable { .. } => {
                Some("Choose a key below an existing table, or unset the conflicting scalar first.")
            }
        }
    }
}

impl From<ConfigError> for WolfError {
    fn from(error: ConfigError) -> Self {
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
