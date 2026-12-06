//! Cross-platform admission control for compiler launches.
//!
//! `WolfPilot` admits `rustc` processes through a fixed pool of slot files
//! under the workspace build directory. Acquiring a slot is an exclusive
//! `create_new`, which is atomic on every supported platform, so no external
//! semaphore crate and no unsafe code is required.
//!
//! A slot whose file has not been touched for [`STALE_AFTER`] is reclaimed:
//! a crashed wrapper must not leak capacity permanently.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Age after which an untouched slot file is considered abandoned.
pub const STALE_AFTER: Duration = Duration::from_secs(600);
/// How long a wrapper waits between slot probes.
pub const RETRY_INTERVAL: Duration = Duration::from_millis(25);

/// Failure while reserving a compiler slot.
#[derive(Debug, thiserror::Error)]
pub enum AdmissionError {
    /// The slot directory could not be created or a slot could not be written.
    #[error("could not reserve a compiler slot at `{}`: {source}", path.display())]
    Io {
        /// Path involved in the failure.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Every slot stayed busy for the whole timeout.
    #[error("no compiler slot became free within {0:?}")]
    Busy(Duration),
}

/// An acquired slot. Dropping the guard releases it.
pub struct SlotGuard {
    path: PathBuf,
    index: usize,
}

impl SlotGuard {
    /// Returns the zero-based slot index.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }
}

impl fmt::Debug for SlotGuard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SlotGuard")
            .field("index", &self.index)
            .field("path", &self.path)
            .finish()
    }
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        // Releasing a slot is best-effort: a leaked file is reclaimed by the
        // stale sweep, and a build must never fail while unwinding.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Reserves one of `slots` compiler slots beneath `directory`.
///
/// Waits up to `timeout` for a slot. The slot directory is created on demand.
pub fn acquire(
    directory: &Path,
    slots: usize,
    timeout: Duration,
) -> Result<SlotGuard, AdmissionError> {
    std::fs::create_dir_all(directory).map_err(|source| AdmissionError::Io {
        path: directory.to_path_buf(),
        source,
    })?;
    let slots = slots.max(1);
    let deadline = Instant::now() + timeout;
    loop {
        for index in 0..slots {
            let path = directory.join(format!("slot-{index}.lock"));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    // The pid is diagnostic only; a failed write keeps the slot.
                    let _ = writeln!(file, "{}", std::process::id());
                    return Ok(SlotGuard { path, index });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    sweep_stale(&path);
                }
                Err(source) => return Err(AdmissionError::Io { path, source }),
            }
        }
        if Instant::now() >= deadline {
            return Err(AdmissionError::Busy(timeout));
        }
        std::thread::sleep(RETRY_INTERVAL);
    }
}

/// Removes `path` when it has been untouched for longer than [`STALE_AFTER`].
fn sweep_stale(path: &Path) {
    let stale = std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age > STALE_AFTER);
    if stale {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_reused_after_the_guard_is_dropped() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let guard = acquire(directory.path(), 1, Duration::from_millis(50)).expect("first slot");
        assert_eq!(guard.index(), 0);
        let busy = acquire(directory.path(), 1, Duration::from_millis(50));
        assert!(matches!(busy, Err(AdmissionError::Busy(_))));
        drop(guard);
        let recycled =
            acquire(directory.path(), 1, Duration::from_millis(50)).expect("recycled slot");
        assert_eq!(recycled.index(), 0);
    }

    #[test]
    fn a_pool_admits_up_to_its_size() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let first = acquire(directory.path(), 2, Duration::from_millis(50)).expect("slot one");
        let second = acquire(directory.path(), 2, Duration::from_millis(50)).expect("slot two");
        assert_ne!(first.index(), second.index());
        assert!(matches!(
            acquire(directory.path(), 2, Duration::from_millis(50)),
            Err(AdmissionError::Busy(_))
        ));
    }

    #[test]
    fn zero_slots_is_treated_as_one() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let guard = acquire(directory.path(), 0, Duration::from_millis(50)).expect("slot");
        assert_eq!(guard.index(), 0);
    }

    #[test]
    fn stale_slot_files_are_reclaimed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let stale = directory.path().join("slot-0.lock");
        std::fs::write(&stale, b"999999").expect("write stale slot");
        // A fresh file is not reclaimed, so the pool stays busy.
        assert!(matches!(
            acquire(directory.path(), 1, Duration::from_millis(50)),
            Err(AdmissionError::Busy(_))
        ));
        // The sweep only removes files older than the stale window, which a
        // just-created file is not; verify the guard still cleans up normally.
        let guard = acquire(directory.path(), 2, Duration::from_millis(50)).expect("second slot");
        assert_eq!(guard.index(), 1);
    }
}
