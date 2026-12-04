//! Human-readable and machine-readable diagnostic rendering.
//!
//! This crate owns presentation only. It never decides process exit codes and
//! never writes directly to the process streams; `wolfrs-cli` supplies the
//! writer for stdout or stderr.

use std::fmt;
use std::io::{self, Write};
use std::str::FromStr;

use serde::Serialize;
use thiserror::Error;
use wolfrs_core::WolfError;

/// Version of the NDJSON diagnostic schema emitted by [`MessageFormat::Json`].
pub const SCHEMA_VERSION: u8 = 1;

const ANSI_RESET: &str = "\x1b[0m";
const ANSI_BOLD_RED: &str = "\x1b[1;31m";
const ANSI_CYAN: &str = "\x1b[36m";

/// Output format selected by `--message-format`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MessageFormat {
    /// Human-oriented output intended for a terminal.
    #[default]
    Human,
    /// One JSON object per line (NDJSON) for editors and CI.
    Json,
}

impl fmt::Display for MessageFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Human => formatter.write_str("human"),
            Self::Json => formatter.write_str("json"),
        }
    }
}

/// Error returned when parsing an unknown message format.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("unknown message format `{value}`; expected `human` or `json`")]
pub struct ParseMessageFormatError {
    /// The rejected value.
    pub value: String,
}

impl FromStr for MessageFormat {
    type Err = ParseMessageFormatError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.eq_ignore_ascii_case("human") {
            Ok(Self::Human)
        } else if value.eq_ignore_ascii_case("json") {
            Ok(Self::Json)
        } else {
            Err(ParseMessageFormatError {
                value: value.to_owned(),
            })
        }
    }
}

#[derive(Serialize)]
struct ErrorEvent<'a> {
    schema_version: u8,
    #[serde(rename = "type")]
    event_type: &'static str,
    level: &'static str,
    code: String,
    exit_code: u8,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    remediation: Option<&'a str>,
}

/// Renders diagnostics to a caller-provided writer.
pub struct DiagnosticSink<W> {
    writer: W,
    format: MessageFormat,
    color: bool,
}

impl<W> fmt::Debug for DiagnosticSink<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DiagnosticSink")
            .field("format", &self.format)
            .field("color", &self.color)
            .finish_non_exhaustive()
    }
}

impl<W: Write> DiagnosticSink<W> {
    /// Creates a sink using the requested format and color policy.
    ///
    /// Callers are responsible for resolving `--color` and `NO_COLOR` before
    /// setting `color` and for flushing the writer when appropriate.
    pub fn new(writer: W, format: MessageFormat, color: bool) -> Self {
        Self {
            writer,
            format,
            color,
        }
    }

    /// Emits one error. Human mode writes a styled block; JSON mode writes one
    /// NDJSON object terminated by a newline.
    pub fn emit_error(&mut self, error: &WolfError) -> io::Result<()> {
        match self.format {
            MessageFormat::Human => self.emit_human_error(error),
            MessageFormat::Json => self.emit_json_error(error),
        }
    }

    fn emit_human_error(&mut self, error: &WolfError) -> io::Result<()> {
        let code = error.code();
        if self.color {
            writeln!(
                self.writer,
                "{ANSI_BOLD_RED}error[{code}]{ANSI_RESET}: {}",
                error.message()
            )?;
        } else {
            writeln!(self.writer, "error[{code}]: {}", error.message())?;
        }

        if let Some(remediation) = error.remediation() {
            if self.color {
                writeln!(self.writer, "  {ANSI_CYAN}help{ANSI_RESET}: {remediation}")?;
            } else {
                writeln!(self.writer, "  help: {remediation}")?;
            }
        }
        Ok(())
    }

    fn emit_json_error(&mut self, error: &WolfError) -> io::Result<()> {
        let event = ErrorEvent {
            schema_version: SCHEMA_VERSION,
            event_type: "error",
            level: "error",
            code: error.code().to_string(),
            exit_code: error.exit_code().as_u8(),
            message: error.message(),
            remediation: error.remediation(),
        };
        serde_json::to_writer(&mut self.writer, &event).map_err(io::Error::other)?;
        self.writer.write_all(b"\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_error() -> WolfError {
        WolfError::not_implemented("wolfrs build")
    }

    #[test]
    fn message_formats_parse_case_insensitively() {
        assert_eq!(
            MessageFormat::from_str("human").expect("valid format"),
            MessageFormat::Human
        );
        assert_eq!(
            MessageFormat::from_str("JSON").expect("valid format"),
            MessageFormat::Json
        );
        assert!(MessageFormat::from_str("yaml").is_err());
        assert_eq!(MessageFormat::Human.to_string(), "human");
        assert_eq!(MessageFormat::Json.to_string(), "json");
    }

    #[test]
    fn human_errors_include_code_and_remediation() {
        let mut output = Vec::new();
        {
            let mut sink = DiagnosticSink::new(&mut output, MessageFormat::Human, false);
            sink.emit_error(&sample_error()).expect("render error");
        }
        let rendered = String::from_utf8(output).expect("utf-8 output");
        assert!(rendered.contains("error[WOLF-CLI-001]: `wolfrs build` is not implemented yet"));
        assert!(rendered.contains("  help: "));
        assert!(!rendered.contains("\x1b["));
    }

    #[test]
    fn colored_human_errors_emit_ansi_only_when_enabled() {
        let mut output = Vec::new();
        {
            let mut sink = DiagnosticSink::new(&mut output, MessageFormat::Human, true);
            sink.emit_error(&sample_error()).expect("render error");
        }
        let rendered = String::from_utf8(output).expect("utf-8 output");
        assert!(rendered.contains(ANSI_BOLD_RED));
        assert!(rendered.contains(ANSI_RESET));
    }

    #[test]
    fn json_errors_are_single_ndjson_objects() {
        let mut output = Vec::new();
        {
            let mut sink = DiagnosticSink::new(&mut output, MessageFormat::Json, true);
            sink.emit_error(&sample_error()).expect("render error");
        }
        let rendered = String::from_utf8(output).expect("utf-8 output");
        assert_eq!(rendered.lines().count(), 1);
        let value: serde_json::Value =
            serde_json::from_str(rendered.trim_end()).expect("valid json event");
        assert_eq!(value["schema_version"], SCHEMA_VERSION);
        assert_eq!(value["type"], "error");
        assert_eq!(value["level"], "error");
        assert_eq!(value["code"], "WOLF-CLI-001");
        assert_eq!(value["exit_code"], 2);
        assert_eq!(value["message"], "`wolfrs build` is not implemented yet");
        assert!(value["remediation"].is_string());
    }
}
