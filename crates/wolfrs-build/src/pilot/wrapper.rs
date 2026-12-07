//! `RUSTC_WRAPPER` entry point.
//!
//! Cargo invokes `<wrapper> <rustc> <rustc-args...>` for every compiler launch.
//! WOLFRS repoints `RUSTC_WRAPPER` at its own executable, which then:
//!
//! 1. admits the launch through the slot pool (shrunk when memory is tight),
//! 2. samples the compiler process's resident set size,
//! 3. records the crate's peak RSS locally when telemetry is enabled, and
//! 4. propagates the compiler's exit code unchanged.
//!
//! Compiler diagnostics are inherited, so `cargo` and the user still see them
//! verbatim. Telemetry failures are swallowed: they must never fail a build.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use sysinfo::{Pid, ProcessesToUpdate, System};
use wolfrs_config::ResourceProfile;

use crate::pilot::admission;
use crate::pilot::controller::{self, Pressure};
use crate::pilot::telemetry::CrateProfiles;
use crate::pilot::{ProcessPriority, budget, cgroup, monitor};

/// Set to `1`/`true` to make the wrapper a transparent passthrough.
pub const DISABLE_ENV: &str = "WOLFRS_PILOT_DISABLE";
/// Number of compiler slots the parent granted.
pub const SLOTS_ENV: &str = "WOLFRS_PILOT_SLOTS";
/// Active resource profile.
pub const PROFILE_ENV: &str = "WOLFRS_PILOT_PROFILE";
/// Directory holding the slot pool.
pub const STATE_ENV: &str = "WOLFRS_PILOT_STATE";
/// `1` when per-crate telemetry should be recorded.
pub const TELEMETRY_ENV: &str = "WOLFRS_PILOT_TELEMETRY";
/// Path to the profile database.
pub const DATABASE_ENV: &str = "WOLFRS_PILOT_DATABASE";
/// Absolute path to the `nice` utility, when low process priority is enabled.
pub const NICE_ENV: &str = "WOLFRS_PILOT_NICE";
/// Requested compiler priority (`normal` or `low`).
pub const PRIORITY_ENV: &str = "WOLFRS_PILOT_PRIORITY";

/// Windows `BELOW_NORMAL_PRIORITY_CLASS` creation flag.
///
/// `CommandExt::creation_flags` is safe, unlike calling `SetPriorityClass`
/// after spawn, so Windows priority control needs no `unsafe` block.
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
/// How long a launch waits for a slot before running unadmitted.
pub const ADMISSION_TIMEOUT: Duration = Duration::from_secs(300);
/// Priority increment applied through `nice` for the `low` priority setting.
pub const LOW_PRIORITY_INCREMENT: u8 = 10;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);

/// Extra time a finished compiler holds its admission token before releasing
/// it back to the pool.
///
/// This is the withholding mechanism: under pressure the token is not reissued
/// immediately, so the running compilation wave drains instead of being
/// replaced one-for-one at a moment when memory is already tight.
#[must_use]
pub fn drain_window(pressure: Pressure) -> Duration {
    match pressure {
        Pressure::Calm => Duration::ZERO,
        Pressure::Elevated => Duration::from_millis(40),
        Pressure::Critical => Duration::from_millis(120),
    }
}

/// Configuration the wrapper reads from the environment Cargo passed down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrapperEnvironment {
    /// Granted compiler slots.
    pub slots: usize,
    /// Active resource profile.
    pub profile: ResourceProfile,
    /// Slot pool directory.
    pub state_dir: Option<PathBuf>,
    /// Profile database to write, when telemetry is enabled.
    pub telemetry: Option<PathBuf>,
    /// Trusted `nice` executable used to lower compiler priority.
    pub nice: Option<PathBuf>,
    /// Requested compiler priority.
    pub priority: ProcessPriority,
}

impl WrapperEnvironment {
    /// Reads the wrapper configuration from the process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var_os(key))
    }

    /// Reads the wrapper configuration through `lookup`, for tests.
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let slots = lookup(SLOTS_ENV)
            .and_then(|value| value.to_str().and_then(|text| text.trim().parse().ok()))
            .unwrap_or(1)
            .max(1);
        let profile = lookup(PROFILE_ENV)
            .and_then(|value| {
                value
                    .to_str()
                    .and_then(|text| ResourceProfile::parse(text).ok())
            })
            .unwrap_or_default();
        let state_dir = lookup(STATE_ENV).map(PathBuf::from);
        let telemetry = lookup(TELEMETRY_ENV)
            .filter(|value| is_truthy(value))
            .and_then(|_| lookup(DATABASE_ENV))
            .map(PathBuf::from);
        let nice = lookup(NICE_ENV)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file());
        let priority = lookup(PRIORITY_ENV)
            .and_then(|value| {
                value
                    .to_str()
                    .and_then(|text| ProcessPriority::parse(text).ok())
            })
            .unwrap_or_default();
        Self {
            slots,
            profile,
            state_dir,
            telemetry,
            nice,
            priority,
        }
    }

    /// Returns whether the wrapper was explicitly disabled.
    #[must_use]
    pub fn disabled(&self) -> bool {
        self.disabled_flag(std::env::var_os(DISABLE_ENV))
    }

    fn disabled_flag(&self, value: Option<OsString>) -> bool {
        value.is_some_and(|value| is_truthy(&value))
    }
}

/// Failure to launch or supervise the compiler.
#[derive(Debug, thiserror::Error)]
pub enum WrapperError {
    /// The compiler could not be started.
    #[error("could not start `{}`: {source}", program.display())]
    Spawn {
        /// Compiler that failed to start.
        program: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Waiting for the compiler failed.
    #[error("could not wait for `{}`: {source}", program.display())]
    Wait {
        /// Compiler being supervised.
        program: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
}

/// Runs one compiler launch on behalf of Cargo.
///
/// `arguments` excludes the compiler path, which Cargo supplies first.
pub fn run(
    rustc: &Path,
    arguments: &[OsString],
    environment: &WrapperEnvironment,
) -> Result<u8, WrapperError> {
    if environment.disabled() {
        return supervise(rustc, arguments, environment, None);
    }
    let guard = environment.state_dir.as_ref().and_then(|directory| {
        let snapshot = monitor::sample();
        let limits = cgroup::CgroupLimits::read();
        let pressure = controller::classify(&snapshot, environment.profile, &limits);
        let live = budget::read(directory);
        let slots = granted_slots(environment.slots, live, pressure);
        admission::acquire(&directory.join("slots"), slots, ADMISSION_TIMEOUT).ok()
    });
    supervise(rustc, arguments, environment, guard)
}

/// Returns the slot ceiling for one launch.
///
/// The live budget written by the build driver bounds the static plan, then
/// the pressure reading taken at launch shrinks it further. A missing budget
/// leaves the static plan untouched.
#[must_use]
pub fn granted_slots(configured: usize, live: Option<usize>, pressure: Pressure) -> usize {
    let ceiling = live
        .filter(|live| *live > 0)
        .map_or(configured, |live| configured.min(live));
    effective_slots(ceiling, pressure)
}

/// Returns the slot count to use for a pressure reading.
#[must_use]
pub fn effective_slots(slots: usize, pressure: Pressure) -> usize {
    let slots = slots.max(1);
    match pressure {
        Pressure::Calm => slots,
        Pressure::Elevated => slots.saturating_sub(1).max(1),
        Pressure::Critical => (slots / 2).max(1),
    }
}

/// Extracts `--crate-name <name>` from compiler arguments.
#[must_use]
pub fn crate_name(arguments: &[OsString]) -> Option<&str> {
    let mut previous_was_flag = false;
    for argument in arguments {
        if previous_was_flag {
            return argument.to_str();
        }
        previous_was_flag = argument == OsStr::new("--crate-name");
    }
    None
}

fn supervise(
    rustc: &Path,
    arguments: &[OsString],
    environment: &WrapperEnvironment,
    slot: Option<admission::SlotGuard>,
) -> Result<u8, WrapperError> {
    let started = Instant::now();
    let mut command = match &environment.nice {
        Some(nice) => {
            let mut command = Command::new(nice);
            command
                .arg("-n")
                .arg(LOW_PRIORITY_INCREMENT.to_string())
                .arg(rustc);
            command
        }
        None => Command::new(rustc),
    };
    #[cfg(windows)]
    if environment.priority == ProcessPriority::Low {
        // The child is created below normal priority directly, so there is no
        // window where a compiler runs at full priority.
        command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = command
        .args(arguments)
        .spawn()
        .map_err(|source| WrapperError::Spawn {
            program: rustc.to_path_buf(),
            source,
        })?;
    let pid = Pid::from_u32(child.id());
    let mut system = System::new();
    let mut peak = 0u64;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
                if let Some(process) = system.process(pid) {
                    peak = peak.max(process.memory());
                }
                std::thread::sleep(SAMPLE_INTERVAL);
            }
            Err(source) => {
                return Err(WrapperError::Wait {
                    program: rustc.to_path_buf(),
                    source,
                });
            }
        }
    };
    // Hold the admission token for a drain window under pressure before
    // releasing it, so the next compilation wave is admitted gradually.
    if slot.is_some() {
        let drain = drain_window(current_pressure(environment));
        if !drain.is_zero() {
            std::thread::sleep(drain);
        }
    }
    drop(slot);
    record_observation(environment, arguments, peak, started.elapsed());
    Ok(exit_code(status))
}

/// Samples live pressure for the active profile.
fn current_pressure(environment: &WrapperEnvironment) -> Pressure {
    let snapshot = monitor::sample();
    let limits = cgroup::CgroupLimits::read();
    controller::classify(&snapshot, environment.profile, &limits)
}

/// Records one crate observation, ignoring every failure.
fn record_observation(
    environment: &WrapperEnvironment,
    arguments: &[OsString],
    peak_rss_bytes: u64,
    wall: Duration,
) {
    let Some(database) = &environment.telemetry else {
        return;
    };
    let Some(name) = crate_name(arguments) else {
        return;
    };
    if let Ok(profiles) = CrateProfiles::open(database) {
        let _ = profiles.record(name, peak_rss_bytes, wall, environment.profile);
    }
}

fn exit_code(status: ExitStatus) -> u8 {
    match status.code() {
        Some(code) => u8::try_from(code.clamp(0, 255)).unwrap_or(1),
        // Terminated by a signal: report a generic failure.
        None => 1,
    }
}

fn is_truthy(value: &OsStr) -> bool {
    match value.to_str().map(str::trim) {
        Some(text) => matches!(
            text.to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn crate_name_reads_the_flag_value() {
        let arguments: Vec<OsString> = ["--edition", "2024", "--crate-name", "serde_json"]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(crate_name(&arguments), Some("serde_json"));
        assert_eq!(crate_name(&[OsString::from("--crate-name")]), None);
        assert_eq!(crate_name(&[]), None);
    }

    #[test]
    fn slots_shrink_gradually_under_pressure() {
        assert_eq!(effective_slots(8, Pressure::Calm), 8);
        assert_eq!(effective_slots(8, Pressure::Elevated), 7);
        assert_eq!(effective_slots(8, Pressure::Critical), 4);
        assert_eq!(effective_slots(1, Pressure::Critical), 1);
        assert_eq!(effective_slots(0, Pressure::Calm), 1);
    }

    #[test]
    fn a_live_budget_overrides_the_static_plan() {
        assert_eq!(granted_slots(8, Some(3), Pressure::Calm), 3);
        assert_eq!(granted_slots(8, Some(3), Pressure::Critical), 1);
        // A live budget never raises the plan it belongs to.
        assert_eq!(granted_slots(4, Some(9), Pressure::Calm), 4);
        assert_eq!(granted_slots(4, None, Pressure::Calm), 4);
        assert_eq!(granted_slots(4, Some(0), Pressure::Calm), 4);
    }

    #[test]
    fn environment_is_read_from_known_keys_only() {
        let values: BTreeMap<&str, OsString> = BTreeMap::from([
            (SLOTS_ENV, OsString::from("6")),
            (PROFILE_ENV, OsString::from("low-resource")),
            (STATE_ENV, OsString::from("/tmp/state")),
            (TELEMETRY_ENV, OsString::from("1")),
            (DATABASE_ENV, OsString::from("/tmp/db.sqlite")),
            (PRIORITY_ENV, OsString::from("low")),
            ("SECRET_TOKEN", OsString::from("super-secret")),
        ]);
        let environment = WrapperEnvironment::from_lookup(|key| values.get(key).cloned());
        assert_eq!(environment.slots, 6);
        assert_eq!(environment.profile, ResourceProfile::LowResource);
        assert_eq!(environment.state_dir, Some(PathBuf::from("/tmp/state")));
        assert_eq!(environment.telemetry, Some(PathBuf::from("/tmp/db.sqlite")));
        assert_eq!(environment.nice, None);
        assert_eq!(environment.priority, ProcessPriority::Low);
        assert!(!environment.disabled_flag(None));
    }

    #[test]
    fn telemetry_requires_an_explicit_opt_in() {
        let values: BTreeMap<&str, OsString> =
            BTreeMap::from([(DATABASE_ENV, OsString::from("/tmp/db.sqlite"))]);
        let environment = WrapperEnvironment::from_lookup(|key| values.get(key).cloned());
        assert_eq!(environment.telemetry, None);
        let disabled = WrapperEnvironment::from_lookup(|key| match key {
            SLOTS_ENV => Some(OsString::from("3")),
            _ => None,
        });
        assert!(disabled.disabled_flag(Some(OsString::from("true"))));
        assert!(!disabled.disabled_flag(Some(OsString::from("0"))));
    }

    #[test]
    fn invalid_configuration_falls_back_to_safe_defaults() {
        let environment = WrapperEnvironment::from_lookup(|_| None);
        assert_eq!(environment.slots, 1);
        assert_eq!(environment.profile, ResourceProfile::Balanced);
        assert_eq!(environment.state_dir, None);
        assert_eq!(environment.telemetry, None);
        assert_eq!(
            environment,
            WrapperEnvironment {
                slots: 1,
                profile: ResourceProfile::Balanced,
                state_dir: None,
                telemetry: None,
                nice: None,
                priority: ProcessPriority::Normal,
            }
        );
    }

    #[test]
    fn drain_window_widens_with_pressure() {
        assert_eq!(drain_window(Pressure::Calm), Duration::ZERO);
        assert!(drain_window(Pressure::Elevated) > Duration::ZERO);
        assert!(drain_window(Pressure::Critical) > drain_window(Pressure::Elevated));
    }

    #[test]
    fn only_absolute_existing_nice_paths_are_accepted() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let nice = directory.path().join("nice");
        std::fs::write(&nice, b"fake nice").expect("write fake nice");
        let accepted = WrapperEnvironment::from_lookup(|key| match key {
            NICE_ENV => Some(nice.clone().into_os_string()),
            _ => None,
        });
        assert_eq!(accepted.nice, Some(nice));
        let relative = WrapperEnvironment::from_lookup(|key| match key {
            NICE_ENV => Some(OsString::from("./nice")),
            _ => None,
        });
        assert_eq!(relative.nice, None);
    }
}
