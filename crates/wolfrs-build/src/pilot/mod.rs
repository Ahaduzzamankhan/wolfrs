//! `WolfPilot`: adaptive compilation scheduling (Stage 2).
//!
//! Stage 1 delegates to `cargo --offline` with a static job count.
//! `WolfPilot` adds the Stage 2 interposition described in the roadmap:
//!
//! - **Telemetry** ([`monitor`], [`cgroup`]): host RAM, swap, logical CPUs, and
//!   container cgroup v2/v1 limits.
//! - **Scheduling** ([`controller`]): a deterministic token-budget state
//!   machine for the `fast`, `balanced`, and `low-resource` profiles that
//!   halves concurrency under critical memory pressure and ramps back one slot
//!   at a time.
//! - **Admission** ([`admission`], [`wrapper`]): `RUSTC_WRAPPER` repointed at
//!   `wolfrs`, so every compiler launch passes through a slot pool that shrinks
//!   with live pressure and records per-crate peak RSS.
//! - **Linker selection** ([`linker`]): `rust-lld` (default), `mold`, or `wild`,
//!   resolved only from absolute `PATH` directories — never from `.`.
//!
//! Everything is local: the profile database is SQLite under
//! `$WOLFRS_HOME/telemetry`, and no network client is involved.

mod admission;
mod budget;
mod cgroup;
mod controller;
mod linker;
mod monitor;
mod telemetry;
mod wrapper;

pub use admission::{
    AdmissionError, RETRY_INTERVAL, STALE_AFTER, SlotGuard, acquire as acquire_slot,
};
pub use budget::{BUDGET_FILE, WATCH_INTERVAL, Watch, path as budget_path, read as read_budget};
pub use cgroup::{CgroupLimits, parse_bytes, parse_cpu_max, parse_memory_max, parse_v1_memory};
pub use controller::{Pressure, Schedule, TokenController, classify};
pub use linker::{
    LinkerChoice, LinkerError, LinkerRequest, detect as detect_linker, find_executable, link_flags,
    path_directories,
};
pub use monitor::{HostSnapshot, sample as sample_host};
pub use telemetry::{
    CrateProfile, CrateProfiles, HEAVY_CRATE_BYTES, TelemetryError, default_path as telemetry_path,
};
pub use wrapper::{
    ADMISSION_TIMEOUT, DATABASE_ENV, DISABLE_ENV, LOW_PRIORITY_INCREMENT, NICE_ENV, PRIORITY_ENV,
    PROFILE_ENV, SLOTS_ENV, STATE_ENV, TELEMETRY_ENV, WrapperEnvironment, WrapperError, crate_name,
    drain_window, effective_slots, granted_slots, run as run_wrapper,
};

/// Process priority applied to compiler launches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProcessPriority {
    /// Compile at the inherited priority.
    #[default]
    Normal,
    /// Compile at a lowered priority so interactive work stays responsive.
    Low,
}

/// An unrecognized process-priority setting.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown process priority `{0}`; expected `normal` or `low`")]
pub struct PriorityError(pub String);

impl ProcessPriority {
    /// Parses the configuration spelling (`normal` or `low`).
    pub fn parse(raw: &str) -> Result<Self, PriorityError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "normal" | "" => Ok(Self::Normal),
            "low" => Ok(Self::Low),
            other => Err(PriorityError(other.to_owned())),
        }
    }

    /// Returns the configuration spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Low => "low",
        }
    }
}

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use wolfrs_config::ResourceProfile;

/// Cargo's job-count environment variable.
pub const CARGO_JOBS_ENV: &str = "CARGO_BUILD_JOBS";
/// Cargo's compiler wrapper variable.
pub const RUSTC_WRAPPER_ENV: &str = "RUSTC_WRAPPER";

/// Inputs used to compute one [`PilotPlan`].
#[derive(Clone, Debug, PartialEq)]
pub struct PilotRequest {
    /// Selected scheduling profile.
    pub profile: ResourceProfile,
    /// Explicit `--jobs` value, which wins over the profile ceiling.
    pub explicit_jobs: Option<u32>,
    /// Logical CPU count override (defaults to the detected count).
    pub cores: Option<usize>,
    /// Container limits.
    pub cgroup: CgroupLimits,
    /// Host memory snapshot.
    pub snapshot: HostSnapshot,
    /// Number of crates with a heavy recorded peak RSS.
    pub heavy_crates: usize,
    /// Requested linker policy.
    pub linker: LinkerRequest,
    /// Directories searched for a linker.
    pub path_dirs: Vec<PathBuf>,
    /// Target OS used to choose linker flags.
    pub target_os: String,
    /// Whether per-crate telemetry may be recorded.
    pub telemetry: bool,
    /// Whether the `RUSTC_WRAPPER` admission gate is enabled.
    pub wrapper: bool,
    /// Requested process priority for compiler launches.
    pub priority: ProcessPriority,
}

/// The scheduling decision applied to one build invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PilotPlan {
    /// Profile the decision used.
    pub profile: ResourceProfile,
    /// Compiler slots granted.
    pub jobs: usize,
    /// Profile ceiling before pressure and history adjustments.
    pub cap: usize,
    /// Slots withheld by pressure and history.
    pub withheld: usize,
    /// Pressure band observed at planning time.
    pub pressure: Pressure,
    /// Linker selected from trusted `PATH` entries.
    pub linker: Option<LinkerChoice>,
    /// `RUSTFLAGS` tokens that select the linker.
    pub rustflags: Vec<String>,
    /// Whether the admission gate should be installed.
    pub wrapper: bool,
    /// Whether per-crate telemetry is enabled.
    pub telemetry: bool,
    /// Effective process priority (lowered only when `nice` was found).
    pub priority: ProcessPriority,
    /// Trusted `nice` executable that applies [`Self::priority`].
    pub nice: Option<PathBuf>,
}

impl PilotPlan {
    /// Renders the one-line plan note shown before the build starts.
    #[must_use]
    pub fn describe(&self) -> String {
        let linker = self.linker.map_or("system", LinkerChoice::as_str);
        format!(
            "wolfpilot: profile {}, jobs {}{}, pressure {}, linker {}, priority {}, telemetry {}, wrapper {}",
            self.profile,
            self.jobs,
            if self.withheld > 0 {
                format!(" ({} withheld)", self.withheld)
            } else {
                String::new()
            },
            self.pressure.as_str(),
            linker,
            self.priority.as_str(),
            if self.telemetry { "on" } else { "off" },
            if self.wrapper { "on" } else { "off" },
        )
    }

    /// Builds the environment variables that install this plan.
    ///
    /// `wrapper` is the `wolfrs` executable Cargo should call, `state_dir` holds
    /// the slot pool, and `database` is the profile database.
    #[must_use]
    pub fn environment(
        &self,
        wrapper: Option<&Path>,
        state_dir: &Path,
        database: Option<&Path>,
    ) -> Vec<(OsString, OsString)> {
        let mut environment = vec![
            (
                OsString::from(SLOTS_ENV),
                OsString::from(self.jobs.to_string()),
            ),
            (
                OsString::from(CARGO_JOBS_ENV),
                OsString::from(self.jobs.to_string()),
            ),
            (
                OsString::from(PROFILE_ENV),
                OsString::from(self.profile.as_str()),
            ),
        ];
        let wrapper = match (self.wrapper, wrapper) {
            (true, Some(wrapper)) => Some(wrapper),
            _ => None,
        };
        let Some(wrapper) = wrapper else {
            return environment;
        };
        environment.push((
            OsString::from(RUSTC_WRAPPER_ENV),
            wrapper.as_os_str().to_os_string(),
        ));
        environment.push((
            OsString::from(STATE_ENV),
            state_dir.as_os_str().to_os_string(),
        ));
        if let Some(nice) = &self.nice {
            environment.push((OsString::from(NICE_ENV), nice.as_os_str().to_os_string()));
        }
        if self.priority == ProcessPriority::Low {
            environment.push((
                OsString::from(PRIORITY_ENV),
                OsString::from(self.priority.as_str()),
            ));
        }
        if self.telemetry
            && let Some(database) = database
        {
            environment.push((OsString::from(TELEMETRY_ENV), OsString::from("1")));
            environment.push((
                OsString::from(DATABASE_ENV),
                database.as_os_str().to_os_string(),
            ));
        }
        environment
    }
}

/// Computes the scheduling plan for one build.
#[must_use]
pub fn plan(request: &PilotRequest) -> PilotPlan {
    let cores = request.cores.unwrap_or_else(monitor::detected_cores);
    let mut controller = TokenController::new(
        request.profile,
        cores,
        request.cgroup.cpu_max,
        request.explicit_jobs,
    );
    let pressure = classify(&request.snapshot, request.profile, &request.cgroup);
    let schedule = controller.observe(pressure);
    // Serialise a fraction of known-heavy crates: they dominate peak RSS, so
    // holding a slot back is cheaper than letting them collide.
    let history_withheld = (request.heavy_crates / 3).min(schedule.jobs.saturating_sub(1));
    let jobs = schedule.jobs.saturating_sub(history_withheld).max(1);
    let linker = detect_linker(request.linker, request.path_dirs.iter().cloned());
    let rustflags = linker
        .map(|choice| link_flags(choice, &request.target_os))
        .unwrap_or_default();
    // Unix lowers priority through `nice`; Windows sets the child's priority
    // class at spawn time instead, so no auxiliary binary is required.
    let nice = if cfg!(windows) {
        None
    } else {
        match request.priority {
            ProcessPriority::Low => find_executable("nice", request.path_dirs.iter().cloned()),
            ProcessPriority::Normal => None,
        }
    };
    let priority = match request.priority {
        ProcessPriority::Low if cfg!(windows) || nice.is_some() => ProcessPriority::Low,
        _ => ProcessPriority::Normal,
    };
    PilotPlan {
        profile: request.profile,
        jobs,
        cap: schedule.cap,
        withheld: schedule.cap.saturating_sub(jobs),
        pressure,
        linker,
        rustflags,
        wrapper: request.wrapper,
        telemetry: request.telemetry,
        priority,
        nice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(profile: ResourceProfile) -> PilotRequest {
        PilotRequest {
            profile,
            explicit_jobs: None,
            cores: Some(16),
            cgroup: CgroupLimits::none(),
            snapshot: HostSnapshot {
                total_memory: 16 * 1024 * 1024 * 1024,
                available_memory: 12 * 1024 * 1024 * 1024,
                total_swap: 0,
                used_swap: 0,
            },
            heavy_crates: 0,
            linker: LinkerRequest::System,
            path_dirs: Vec::new(),
            target_os: "linux".to_owned(),
            telemetry: false,
            wrapper: true,
            priority: ProcessPriority::Normal,
        }
    }

    #[test]
    fn calm_plan_grants_the_profile_ceiling() {
        let plan = plan(&request(ResourceProfile::Balanced));
        assert_eq!(plan.profile, ResourceProfile::Balanced);
        assert_eq!(plan.jobs, 14);
        assert_eq!(plan.cap, 14);
        assert_eq!(plan.withheld, 0);
        assert_eq!(plan.pressure, Pressure::Calm);
        assert!(plan.wrapper);
        assert!(!plan.telemetry);
    }

    #[test]
    fn low_memory_halves_the_plan_jobs() {
        let mut request = request(ResourceProfile::Balanced);
        request.snapshot.available_memory = 1024 * 1024 * 1024;
        let plan = plan(&request);
        assert_eq!(plan.pressure, Pressure::Critical);
        assert_eq!(plan.jobs, 7);
        assert_eq!(plan.withheld, 7);
    }

    #[test]
    fn heavy_crate_history_holds_a_slot_back() {
        let mut request = request(ResourceProfile::Fast);
        request.heavy_crates = 9;
        let plan = plan(&request);
        assert_eq!(plan.jobs, 13);
        assert!(plan.describe().contains("3 withheld"));
    }

    #[test]
    fn plan_description_reports_every_dimension() {
        let plan = plan(&request(ResourceProfile::LowResource));
        let description = plan.describe();
        assert!(description.starts_with("wolfpilot: profile low-resource, jobs 4"));
        assert!(description.contains("pressure calm"));
        assert!(description.contains("linker system"));
        assert!(description.contains("priority normal"));
        assert!(description.contains("telemetry off"));
        assert!(description.contains("wrapper on"));
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).expect("set permissions");
    }

    #[cfg(all(not(unix), not(windows)))]
    fn make_executable(_path: &Path) {}

    #[cfg(windows)]
    #[test]
    fn windows_low_priority_needs_no_auxiliary_binary() {
        let mut request = request(ResourceProfile::Balanced);
        request.priority = ProcessPriority::Low;
        let plan = plan(&request);
        assert_eq!(plan.priority, ProcessPriority::Low);
        assert_eq!(plan.nice, None);
        assert!(plan.describe().contains("priority low"));
    }

    #[cfg(not(windows))]
    #[test]
    fn low_priority_requires_a_trusted_nice() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let nice = directory.path().join("nice");
        std::fs::write(&nice, b"fake nice").expect("write nice");
        make_executable(&nice);
        let mut request = request(ResourceProfile::Balanced);
        request.priority = ProcessPriority::Low;
        request.path_dirs = vec![directory.path().to_owned()];
        let low = plan(&request);
        assert_eq!(low.priority, ProcessPriority::Low);
        assert_eq!(low.nice.as_deref(), Some(nice.as_path()));
        assert!(low.describe().contains("priority low"));

        // The working directory is never searched for `nice`.
        request.path_dirs = vec![PathBuf::from(".")];
        let untrusted = plan(&request);
        assert_eq!(untrusted.priority, ProcessPriority::Normal);
        assert_eq!(untrusted.nice, None);
    }

    #[test]
    fn environment_installs_the_wrapper_and_slots() {
        let mut request = request(ResourceProfile::Balanced);
        request.telemetry = true;
        let plan = plan(&request);
        let environment = plan.environment(
            Some(Path::new("/usr/bin/wolfrs")),
            Path::new("/work/target/wolfrs/pilot"),
            Some(Path::new(
                "/home/user/.wolfrs/telemetry/crate_profiles.sqlite",
            )),
        );
        let rendered: Vec<(String, String)> = environment
            .iter()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert!(rendered.contains(&(SLOTS_ENV.to_owned(), "14".to_owned())));
        assert!(rendered.contains(&(CARGO_JOBS_ENV.to_owned(), "14".to_owned())));
        assert!(rendered.contains(&(RUSTC_WRAPPER_ENV.to_owned(), "/usr/bin/wolfrs".to_owned())));
        assert!(rendered.contains(&(TELEMETRY_ENV.to_owned(), "1".to_owned())));
        assert_eq!(rendered.len(), 7);
    }

    #[cfg(windows)]
    #[test]
    fn windows_low_priority_is_published_to_the_wrapper() {
        let mut request = request(ResourceProfile::Balanced);
        request.priority = ProcessPriority::Low;
        let plan = plan(&request);
        let environment = plan.environment(
            Some(Path::new("C:\\bin\\wolfrs.exe")),
            Path::new("C:\\work\\target\\wolfrs\\pilot"),
            None,
        );
        let rendered: Vec<(String, String)> = environment
            .iter()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert!(rendered.contains(&(PRIORITY_ENV.to_owned(), "low".to_owned())));
    }

    #[test]
    fn environment_without_a_wrapper_keeps_only_the_budget() {
        let mut request = request(ResourceProfile::Fast);
        request.wrapper = false;
        let plan = plan(&request);
        let environment = plan.environment(None, Path::new("/work"), None);
        let keys: Vec<String> = environment
            .iter()
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        assert!(!keys.contains(&RUSTC_WRAPPER_ENV.to_owned()));
        assert!(keys.contains(&CARGO_JOBS_ENV.to_owned()));
        assert_eq!(keys.len(), 3);
    }
}
