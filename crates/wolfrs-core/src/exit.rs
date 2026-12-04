//! Deterministic process exit codes.

use std::fmt;

use thiserror::Error;

/// Process exit code contract shared by every WOLFRS command.
///
/// The numeric values are stable public API: scripts and CI pipelines may rely
/// on them. `wolfrs-cli` is the only crate allowed to turn an [`ExitCode`] into
/// an actual process exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ExitCode {
    /// The command completed successfully.
    Success = 0,
    /// General/operational failure (tests, lints, audits, diagnostics).
    General = 1,
    /// CLI, configuration, or manifest error.
    Cli = 2,
    /// Dependency resolution failure.
    Resolution = 3,
    /// Network or registry failure.
    Network = 4,
    /// Integrity or security violation.
    Integrity = 5,
    /// Compilation, linker, or `build.rs` failure.
    Build = 6,
}

impl ExitCode {
    /// Returns the stable numeric value of this exit code.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Returns `true` when this code represents success.
    #[must_use]
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Success)
    }
}

impl fmt::Display for ExitCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_u8().fmt(formatter)
    }
}

impl From<ExitCode> for std::process::ExitCode {
    fn from(code: ExitCode) -> Self {
        Self::from(code.as_u8())
    }
}

/// Error returned when converting an integer outside `0..=6` into an [`ExitCode`].
#[derive(Debug, Error, PartialEq, Eq)]
#[error("`{0}` is not a valid WOLFRS exit code (expected 0..=6)")]
pub struct ExitCodeParseError(pub u8);

impl TryFrom<u8> for ExitCode {
    type Error = ExitCodeParseError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Success),
            1 => Ok(Self::General),
            2 => Ok(Self::Cli),
            3 => Ok(Self::Resolution),
            4 => Ok(Self::Network),
            5 => Ok(Self::Integrity),
            6 => Ok(Self::Build),
            other => Err(ExitCodeParseError(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_values_match_the_contract() {
        assert_eq!(ExitCode::Success.as_u8(), 0);
        assert_eq!(ExitCode::General.as_u8(), 1);
        assert_eq!(ExitCode::Cli.as_u8(), 2);
        assert_eq!(ExitCode::Resolution.as_u8(), 3);
        assert_eq!(ExitCode::Network.as_u8(), 4);
        assert_eq!(ExitCode::Integrity.as_u8(), 5);
        assert_eq!(ExitCode::Build.as_u8(), 6);
    }

    #[test]
    fn every_recorded_value_round_trips() {
        for value in 0..=6 {
            let code = ExitCode::try_from(value).expect("recorded exit code must be valid");
            assert_eq!(code.as_u8(), value);
            assert_eq!(code.to_string(), value.to_string());
        }
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        assert_eq!(ExitCode::try_from(7), Err(ExitCodeParseError(7)));
        assert_eq!(ExitCode::try_from(255), Err(ExitCodeParseError(255)));
    }

    #[test]
    fn only_success_is_successful() {
        assert!(ExitCode::Success.is_success());
        assert!(!ExitCode::General.is_success());
    }
}
