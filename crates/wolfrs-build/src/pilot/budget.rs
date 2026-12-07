//! Live admission budget shared by the build driver and `RUSTC_WRAPPER`.
//!
//! The plan applied at build start is only a snapshot. While Cargo runs, a
//! background loop reclassifies memory pressure every [`WATCH_INTERVAL`] and
//! rewrites the granted slot count into the pilot state directory. Each
//! compiler launch reads that file, so a wave that started calm shrinks when
//! memory tightens mid-build without waiting for the next invocation.
//!
//! The file is a single decimal line. A torn or missing read is treated as "no
//! live budget", so a launch always falls back to the static plan rather than
//! failing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::pilot::controller::{self, TokenController};
use crate::pilot::{cgroup, monitor};

/// File name of the live budget inside the pilot state directory.
pub const BUDGET_FILE: &str = "budget";
/// Sampling period of the parent-side telemetry loop.
pub const WATCH_INTERVAL: Duration = Duration::from_millis(500);
/// Slice used to notice shutdown promptly instead of sleeping a full interval.
const STOP_SLICE: Duration = Duration::from_millis(25);

/// Returns the budget file path inside `state_dir`.
#[must_use]
pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(BUDGET_FILE)
}

/// Writes the granted slot count, creating the state directory on demand.
pub fn write(state_dir: &Path, slots: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(path(state_dir), format!("{}\n", slots.max(1)))
}

/// Reads the live slot count, if one was written.
#[must_use]
pub fn read(state_dir: &Path) -> Option<usize> {
    let raw = std::fs::read_to_string(path(state_dir)).ok()?;
    parse(&raw)
}

/// Parses a budget file body. Anything that is not a positive integer is
/// treated as absent so a torn write cannot stall the build.
#[must_use]
pub fn parse(raw: &str) -> Option<usize> {
    raw.trim().parse::<usize>().ok().filter(|slots| *slots > 0)
}

/// A running pressure sampler that keeps the budget file current.
///
/// Dropping the watch stops the loop and removes the budget file, so the next
/// build starts from its own plan instead of inheriting stale capacity.
pub struct Watch {
    state_dir: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Watch {
    /// Starts sampling for a build whose plan granted `controller`'s budget.
    #[must_use]
    pub fn start(state_dir: &Path, mut controller: TokenController) -> Self {
        let state_dir = state_dir.to_path_buf();
        // Publish the plan before the first compiler launch so the wrapper and
        // the plan agree even if pressure never changes.
        let _ = write(&state_dir, controller.current());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let directory = state_dir.clone();
        let handle = std::thread::spawn(move || {
            while tick(&flag) {
                let snapshot = monitor::sample();
                let limits = cgroup::CgroupLimits::read();
                let pressure = controller::classify(&snapshot, controller.profile(), &limits);
                let schedule = controller.observe(pressure);
                if write(&directory, schedule.jobs).is_err() {
                    break;
                }
            }
        });
        Self {
            state_dir,
            stop,
            handle: Some(handle),
        }
    }

    /// Returns the state directory whose budget is maintained.
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Watch")
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        // Best effort: a stale budget is harmless because the next build
        // overwrites it before launching anything.
        let _ = std::fs::remove_file(path(&self.state_dir));
    }
}

/// Waits one watch interval, returning `false` when shutdown was requested.
fn tick(stop: &AtomicBool) -> bool {
    let mut waited = Duration::ZERO;
    while waited < WATCH_INTERVAL {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(STOP_SLICE);
        waited += STOP_SLICE;
    }
    !stop.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_round_trips_through_the_state_directory() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let state = directory.path().join("pilot");
        assert_eq!(read(&state), None);
        write(&state, 6).expect("write budget");
        assert_eq!(read(&state), Some(6));
        write(&state, 0).expect("write floor");
        assert_eq!(read(&state), Some(1));
    }

    #[test]
    fn torn_or_absent_values_are_ignored() {
        assert_eq!(parse("4\n"), Some(4));
        assert_eq!(parse(" 12 "), Some(12));
        assert_eq!(parse("0"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("12\n34"), None);
        assert_eq!(parse("garbage"), None);
    }

    #[test]
    fn stopping_the_watch_removes_the_budget() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let controller = TokenController::resume(wolfrs_config::ResourceProfile::Balanced, 4, 4);
        let watch = Watch::start(directory.path(), controller);
        assert_eq!(read(watch.state_dir()), Some(4));
        drop(watch);
        assert_eq!(read(directory.path()), None);
    }
}
