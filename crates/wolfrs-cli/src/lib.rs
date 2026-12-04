//! `wolfrs` command-line entry point.

use std::ffi::OsString;
use std::io::Write;

use clap::Parser;

mod cli;
mod dispatch;
mod output;
mod version;

pub use cli::{
    Cli, ColorMode, Command, GlobalArgs, MessageFormatArg, PassThroughArgs, ResourceProfile,
    SelfCommand, StubArgs, TrustPolicyArg,
};
pub use dispatch::execute;

use cli::Cli as ParsedCli;
use wolfrs_core::ExitCode;
use wolfrs_diagnostics::MessageFormat;

/// Parses and executes a WOLFRS invocation, writing diagnostics to the supplied
/// streams, and returns the process exit code.
///
/// The binary entry point passes the real process streams and terminal state.
/// Tests pass buffers and `false` for `stderr_is_terminal`.
pub fn run<I, T>(
    arguments: I,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    stderr_is_terminal: bool,
) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    match ParsedCli::try_parse_from(arguments) {
        Ok(parsed) => {
            let format: MessageFormat = parsed.global.message_format.into();
            let color = resolve_color(parsed.global.color, stderr_is_terminal);
            match execute(&parsed) {
                Ok(()) => ExitCode::Success.as_u8(),
                Err(error) => output::emit_error(&error, format, color, stdout, stderr),
            }
        }
        Err(error) => output::render_parse_error(error, stdout, stderr),
    }
}

fn resolve_color(mode: ColorMode, stderr_is_terminal: bool) -> bool {
    match mode {
        ColorMode::Always => true,
        ColorMode::Never => false,
        ColorMode::Auto => stderr_is_terminal && std::env::var_os("NO_COLOR").is_none(),
    }
}

/// Returns the version string printed by `--version`.
#[must_use]
pub fn version_string() -> &'static str {
    version::VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_COMMANDS: &[&[&str]] = &[
        &["init"],
        &["new"],
        &["add"],
        &["remove"],
        &["install"],
        &["uninstall"],
        &["update"],
        &["build"],
        &["check"],
        &["run"],
        &["test"],
        &["bench"],
        &["clean"],
        &["fix"],
        &["fmt"],
        &["clippy"],
        &["doc"],
        &["tree"],
        &["search"],
        &["info"],
        &["publish"],
        &["package"],
        &["audit"],
        &["metadata"],
        &["config"],
        &["cache"],
        &["analyze"],
        &["doctor"],
        &["self", "update"],
        &["self", "install-alias"],
    ];

    fn run_with(arguments: &[&str]) -> (u8, String, String) {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(
            std::iter::once("wolfrs")
                .chain(arguments.iter().copied())
                .map(OsString::from),
            &mut stdout,
            &mut stderr,
            false,
        );
        (
            code,
            String::from_utf8(stdout).expect("stdout is utf-8"),
            String::from_utf8(stderr).expect("stderr is utf-8"),
        )
    }

    #[test]
    fn every_planned_command_parses_and_reports_not_implemented() {
        for command in ALL_COMMANDS {
            let (code, stdout, stderr) = run_with(command);
            assert_eq!(code, ExitCode::Cli.as_u8(), "command: {command:?}");
            assert!(stdout.is_empty(), "command: {command:?}");
            assert!(
                stderr.contains("WOLF-CLI-001"),
                "command: {command:?} stderr: {stderr}"
            );
            assert!(
                stderr.contains("is not implemented yet"),
                "command: {command:?} stderr: {stderr}"
            );
        }
    }

    #[test]
    fn help_and_version_succeed_without_dispatch() {
        let (code, stdout, stderr) = run_with(&["--help"]);
        assert_eq!(code, ExitCode::Success.as_u8());
        assert!(stdout.contains("Usage: wolfrs [OPTIONS] <COMMAND>"));
        assert!(stderr.is_empty());

        let (code, stdout, stderr) = run_with(&["--version"]);
        assert_eq!(code, ExitCode::Success.as_u8());
        assert!(stdout.contains(version::VERSION));
        assert!(stdout.contains("wolfrs"));
        assert!(stderr.is_empty());
    }

    #[test]
    fn quiet_and_verbose_conflict() {
        let (code, _stdout, stderr) = run_with(&["-q", "-v", "build"]);
        assert_eq!(code, ExitCode::Cli.as_u8());
        assert!(stderr.contains("cannot be used with"));
    }

    #[test]
    fn invalid_values_are_cli_errors() {
        let (code, _stdout, stderr) = run_with(&["--message-format", "yaml", "build"]);
        assert_eq!(code, ExitCode::Cli.as_u8());
        assert!(stderr.contains("invalid value"));

        let (code, _stdout, _stderr) = run_with(&["--color", "sometimes", "build"]);
        assert_eq!(code, ExitCode::Cli.as_u8());
    }

    #[test]
    fn json_errors_go_to_stdout() {
        let (code, stdout, stderr) = run_with(&["--message-format", "json", "build"]);
        assert_eq!(code, ExitCode::Cli.as_u8());
        assert!(stderr.is_empty());
        let event: serde_json::Value =
            serde_json::from_str(stdout.trim_end()).expect("valid json event");
        assert_eq!(event["schema_version"], 1);
        assert_eq!(event["type"], "error");
        assert_eq!(event["code"], "WOLF-CLI-001");
        assert_eq!(event["exit_code"], 2);
    }

    #[test]
    fn pass_through_arguments_are_accepted_for_execution_commands() {
        for command in ["run", "test", "bench", "fmt", "clippy"] {
            let (code, _stdout, stderr) = run_with(&[command, "--", "--nocapture", "-q"]);
            assert_eq!(code, ExitCode::Cli.as_u8(), "command: {command}");
            assert!(
                stderr.contains("is not implemented yet"),
                "command: {command} stderr: {stderr}"
            );
        }
    }

    #[test]
    fn global_flags_are_accepted_after_the_subcommand() {
        let (code, stdout, _stderr) = run_with(&["build", "--message-format", "json"]);
        assert_eq!(code, ExitCode::Cli.as_u8());
        let event: serde_json::Value =
            serde_json::from_str(stdout.trim_end()).expect("valid json event");
        assert_eq!(event["type"], "error");
    }

    #[test]
    fn version_string_contains_build_metadata() {
        assert!(version::VERSION.contains(env!("CARGO_PKG_VERSION")));
        assert!(version::VERSION.starts_with(env!("CARGO_PKG_VERSION")));
    }
}
