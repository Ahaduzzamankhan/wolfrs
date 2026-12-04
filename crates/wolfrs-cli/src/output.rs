//! Stream rendering and exit-code plumbing for the CLI process boundary.

use std::io::{self, Write};

use wolfrs_core::{ExitCode, WolfError};
use wolfrs_diagnostics::{DiagnosticSink, MessageFormat};

/// Renders a `clap` parse error to the correct stream and returns its exit code.
pub(crate) fn render_parse_error(
    error: clap::Error,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let use_stderr = error.use_stderr();
    let exit_code = u8::try_from(error.exit_code()).unwrap_or(ExitCode::Cli.as_u8());
    let rendered = error.render().to_string();
    let writer: &mut dyn Write = if use_stderr { stderr } else { stdout };

    match write_and_flush(writer, &rendered) {
        Ok(()) => exit_code,
        // A closed pipe is an ordinary downstream termination, not a WOLFRS error.
        Err(write_error) if write_error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::Success.as_u8()
        }
        Err(_) => ExitCode::Cli.as_u8(),
    }
}

/// Renders a [`WolfError`] using the selected format and returns its exit code.
///
/// Human diagnostics go to stderr; NDJSON events go to stdout so editors and CI
/// can parse stdout without mixing prose.
pub(crate) fn emit_error(
    error: &WolfError,
    format: MessageFormat,
    color: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let exit_code = error.exit_code().as_u8();

    let result = match format {
        MessageFormat::Json => {
            let render_result = {
                let mut sink = DiagnosticSink::new(&mut *stdout, MessageFormat::Json, false);
                sink.emit_error(error)
            };
            render_result.and_then(|()| stdout.flush())
        }
        MessageFormat::Human => {
            let render_result = {
                let mut sink = DiagnosticSink::new(&mut *stderr, MessageFormat::Human, color);
                sink.emit_error(error)
            };
            render_result.and_then(|()| stderr.flush())
        }
    };

    match result {
        Ok(()) => exit_code,
        Err(write_error) if write_error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::Success.as_u8()
        }
        Err(_) => ExitCode::Cli.as_u8(),
    }
}

pub(crate) fn write_and_flush(writer: &mut dyn Write, text: &str) -> io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    writer.write_all(text.as_bytes())?;
    writer.flush()
}
