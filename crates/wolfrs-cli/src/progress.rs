//! Deno-inspired live progress for long-running commands.
//!
//! `wolfrs` renders its own phase transitions (resolve, fetch, download,
//! build) as short, lowercase status lines on stderr so a slow dependency
//! graph never looks like a frozen process. Cargo's own per-crate output
//! still streams verbatim, so this layer only frames the phases wolfrs owns.
//!
//! The shape follows Deno's calm terminal style: no boxes or spinners, one
//! dim line per action, and a single green summary when the run ends. The paw
//! keeps the tool's own identity.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wolfrs_diagnostics::MessageFormat;

static ENABLED: AtomicBool = AtomicBool::new(true);

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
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

fn emit(prefix: &str, prefix_style: &str, text: &str) {
    if !is_enabled() {
        return;
    }
    let mut stderr = io::stderr().lock();
    let line = format!("{}{}", paint(prefix, prefix_style), paint(text, DIM));
    let _ = writeln!(stderr, "  {line}");
    let _ = stderr.flush();
}

/// A phase is starting: resolving, fetching, downloading, building.
pub(crate) fn phase(symbol: &str, label: &str, detail: &str) {
    emit(
        symbol,
        "\x1b[36m",
        &format!(" {} {detail}", label.to_lowercase()),
    );
}

/// A transfer (index fetch or crate download) is starting.
pub(crate) fn transfer(label: &str, detail: &str) {
    emit("", "", &format!("{} {detail}", label.to_lowercase()));
}

/// The run is over; print one closing line with the elapsed time.
pub(crate) fn finish(success: bool, detail: &str, elapsed: Duration) {
    if !is_enabled() {
        return;
    }
    let time = format!("{:.2}s", elapsed.as_secs_f64());
    if success {
        emit("✔", GREEN, &format!(" {detail} ({time})"));
    } else {
        let mut stderr = io::stderr().lock();
        let _ = writeln!(
            stderr,
            "  {} {}",
            paint("✖", RED),
            paint(&format!("{detail} ({time})"), BOLD)
        );
        let _ = stderr.flush();
    }
}
