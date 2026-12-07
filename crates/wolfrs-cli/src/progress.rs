//! Deno-inspired live progress for long-running commands.
//!
//! `wolfrs` renders its own phase transitions (resolve, fetch, download,
//! build) as short, coloured status lines on stderr so a slow dependency
//! graph never looks like a frozen process. Cargo's own per-crate output
//! still streams verbatim, so this layer only frames the phases wolfrs owns.
//!
//! The look is deliberately wolf-flavoured rather than a copy of any other
//! tool: a small paw glyph marks the opening line, arrows mark transfers,
//! and the closing line is a single check or cross.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wolfrs_diagnostics::MessageFormat;

static ENABLED: AtomicBool = AtomicBool::new(true);

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";

/// Enables or disables progress for this run.
///
/// Progress is suppressed for `--quiet` and for machine-readable NDJSON
/// output so stdout stays a clean event stream.
pub(crate) fn configure(quiet: bool, format: MessageFormat) {
    ENABLED.store(!quiet && format == MessageFormat::Human, Ordering::Relaxed);
}

fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn use_color() -> bool {
    io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn paint(text: &str, style: &str) -> String {
    if use_color() {
        format!("{style}{text}{RESET}")
    } else {
        text.to_owned()
    }
}

fn emit(symbol: &str, symbol_style: &str, label: &str, detail: &str) {
    if !is_enabled() {
        return;
    }
    let mut stderr = io::stderr().lock();
    let line = format!(
        "  {}  {} {}",
        paint(symbol, symbol_style),
        paint(label, BOLD),
        paint(detail, DIM)
    );
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}

/// A phase is starting: resolving, fetching, downloading, building.
pub(crate) fn phase(symbol: &str, label: &str, detail: &str) {
    emit(symbol, CYAN, label, detail);
}

/// A transfer (index fetch or crate download) is starting.
pub(crate) fn transfer(label: &str, detail: &str) {
    emit("↓", CYAN, label, detail);
}

/// The run is over; print one closing line with the elapsed time.
pub(crate) fn finish(success: bool, detail: &str, elapsed: Duration) {
    if !is_enabled() {
        return;
    }
    let symbol = if success { "✔" } else { "✖" };
    let style = if success { GREEN } else { RED };
    let verb = if success { "Finished" } else { "Failed" };
    let time = format!("{:.2}s", elapsed.as_secs_f64());
    emit(symbol, style, verb, &format!("{detail} in {time}"));
}
