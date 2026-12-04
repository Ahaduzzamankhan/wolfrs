//! Command dispatch.

use wolfrs_core::WolfError;

use crate::cli::Cli;

/// Dispatches a parsed invocation.
///
/// Phase 1 intentionally has no completed subcommands. Every command returns an
/// explicit [`WolfError::not_implemented`] error rather than faking success.
pub fn execute(cli: &Cli) -> Result<(), WolfError> {
    Err(WolfError::not_implemented(cli.command.label()))
}
