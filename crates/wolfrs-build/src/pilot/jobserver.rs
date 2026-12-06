//! Hosted GNU `make` jobserver.
//!
//! GNU `make` limits parallelism with a cross-process jobserver: a token pool
//! whose location is published to children through `CARGO_MAKEFLAGS` /
//! `MAKEFLAGS`. Cargo joins whatever jobserver it inherits and creates one of
//! its own only when the environment names none, so hosting the pool is what
//! gives `WolfPilot` protocol-level control over how many compilation units
//! Cargo starts.
//!
//! [`jobserver::Client::configure`] publishes the pool to a spawned child,
//! including the inheritable handles on Unix, so hosting needs no `unsafe`
//! code and no manual file-descriptor arithmetic here: the crate owns the
//! platform transport (a pipe on Unix, a named semaphore on Windows).
//!
//! [`TokenGovernor`] hosts a pool sized to the planned job count and runs one
//! control thread that moves *returned* tokens into a withheld set while host
//! pressure stays elevated. A withheld token is a compilation Cargo never
//! starts, so concurrency drains without aborting a compiler that is already
//! running. At least one token always stays available, so nothing can starve
//! permanently.

use std::io;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use jobserver::Client;
use wolfrs_config::ResourceProfile;

use crate::pilot::controller::{self, Pressure};
use crate::pilot::wrapper::effective_slots;
use crate::pilot::{cgroup, monitor};

/// How often the control thread re-reads host pressure.
const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// How long teardown waits for the control thread before detaching it.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(250);

/// A hosted jobserver token pool that a child process can join as a client.
#[derive(Clone, Debug)]
pub struct Jobserver {
    client: Client,
}

impl Jobserver {
    /// Creates a pool that admits at most `limit` concurrent jobs.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O error when the platform token pool cannot be
    /// created.
    pub fn new(limit: usize) -> io::Result<Self> {
        Ok(Self {
            client: Client::new(limit.max(1))?,
        })
    }

    /// Publishes this pool to `command`'s environment and inheritable handles.
    ///
    /// Cargo reads the variable this sets and joins the pool instead of
    /// creating its own, so the tokens it hands out come from here.
    pub fn configure(&self, command: &mut Command) {
        self.client.configure(command);
    }

    /// Blocks the calling thread until a token is available.
    fn acquire_raw(&self) -> io::Result<()> {
        self.client.acquire_raw()
    }

    /// Returns one token to the pool.
    fn release_raw(&self) -> io::Result<()> {
        self.client.release_raw()
    }
}

/// Returns how many returned tokens to hold back for a pressure band.
///
/// This mirrors the admission budget in [`effective_slots`], so the jobserver
/// and the `RUSTC_WRAPPER` gate agree on how much concurrency a band allows.
/// The result is always below `limit`, leaving at least one token available.
#[must_use]
pub fn withheld_tokens(limit: usize, pressure: Pressure) -> usize {
    let limit = limit.max(1);
    limit.saturating_sub(effective_slots(limit, pressure))
}

/// Hosts a jobserver and withholds returned tokens under memory pressure.
///
/// Dropping the governor stops the control thread and releases the pool.
#[derive(Debug)]
pub struct TokenGovernor {
    jobserver: Jobserver,
    limit: usize,
    withheld: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    exited: Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl TokenGovernor {
    /// Hosts a pool of `limit` tokens and starts withholding them under
    /// pressure for `profile`.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O error when the token pool or its control
    /// thread cannot be created.
    pub fn start(limit: usize, profile: ResourceProfile) -> io::Result<Self> {
        let limit = limit.max(1);
        let jobserver = Jobserver::new(limit)?;
        let withheld = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (exited, receiver) = mpsc::channel();
        let thread = {
            let jobserver = jobserver.clone();
            let withheld = Arc::clone(&withheld);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("wolfrs-jobserver".to_owned())
                .spawn(move || {
                    govern(&jobserver, limit, profile, &stop, &withheld);
                    // A closed receiver just means the governor is gone.
                    let _ = exited.send(());
                })?
        };
        Ok(Self {
            jobserver,
            limit,
            withheld,
            stop,
            exited: receiver,
            thread: Some(thread),
        })
    }

    /// The pool a child process should join.
    #[must_use]
    pub fn jobserver(&self) -> &Jobserver {
        &self.jobserver
    }

    /// Tokens the pool was created with.
    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// Tokens currently held back from the pool.
    #[must_use]
    pub fn withheld(&self) -> usize {
        self.withheld.load(Ordering::Relaxed)
    }
}

impl Drop for TokenGovernor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // A blocked acquisition only returns when a token arrives. Return one
        // so the control thread can observe the stop flag and exit.
        let _ = self.jobserver.release_raw();
        // A control thread that still cannot make progress is detached rather
        // than allowed to delay a finished build.
        if self.exited.recv_timeout(SHUTDOWN_GRACE) == Err(RecvTimeoutError::Timeout) {
            // Dropping the handle below detaches the thread.
        }
        self.thread.take();
    }
}

/// Moves returned tokens in and out of the withheld set until `stop` is set.
fn govern(
    jobserver: &Jobserver,
    limit: usize,
    profile: ResourceProfile,
    stop: &AtomicBool,
    withheld: &AtomicUsize,
) {
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let target = withheld_tokens(limit, current_pressure(profile));
        let held = withheld.load(Ordering::Relaxed);
        if held < target {
            // Only a running compiler returns a token, so this waits for the
            // build to give one back; teardown releases one to unblock it.
            if jobserver.acquire_raw().is_err() {
                return;
            }
            withheld.fetch_add(1, Ordering::Relaxed);
        } else if held > target {
            // Pressure eased: hand the surplus slots back to Cargo.
            if jobserver.release_raw().is_err() {
                return;
            }
            withheld.fetch_sub(1, Ordering::Relaxed);
        } else {
            thread::sleep(POLL_INTERVAL);
        }
    }
}

/// Samples live pressure for `profile`.
fn current_pressure(profile: ResourceProfile) -> Pressure {
    let snapshot = monitor::sample();
    let limits = cgroup::CgroupLimits::read();
    controller::classify(&snapshot, profile, &limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn withholding_mirrors_the_admission_budget() {
        assert_eq!(withheld_tokens(8, Pressure::Calm), 0);
        assert_eq!(withheld_tokens(8, Pressure::Elevated), 1);
        assert_eq!(withheld_tokens(8, Pressure::Critical), 4);
        // A single slot can never be withheld, or nothing could run.
        assert_eq!(withheld_tokens(1, Pressure::Critical), 0);
        assert_eq!(withheld_tokens(0, Pressure::Critical), 0);
    }

    #[test]
    fn the_hosted_pool_publishes_its_location_to_children() {
        let governor = TokenGovernor::start(4, ResourceProfile::Balanced).expect("jobserver");
        assert_eq!(governor.limit(), 4);
        assert_eq!(governor.withheld(), 0);
        let mut command = Command::new("cargo");
        governor.jobserver().configure(&mut command);
        let flags = command
            .get_envs()
            .find(|(key, _)| *key == "CARGO_MAKEFLAGS")
            .and_then(|(_, value)| value)
            .map(|value| value.to_string_lossy().into_owned())
            .expect("the jobserver location must be published");
        assert!(
            flags.contains("--jobserver-auth="),
            "missing auth in `{flags}`"
        );
    }

    /// Cargo joins an inherited jobserver instead of creating its own, so a
    /// pool with no tokens in it must stall the build. This is what makes
    /// withholding a *scheduling* decision rather than a delay after launch.
    #[test]
    fn cargo_takes_its_tokens_from_the_hosted_pool() {
        let directory = tempfile::tempdir().expect("temporary directory");
        std::fs::create_dir_all(directory.path().join("a").join("src")).expect("create a");
        std::fs::create_dir_all(directory.path().join("b").join("src")).expect("create b");
        std::fs::write(
            directory.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\"]\nresolver = \"2\"\n",
        )
        .expect("write workspace");
        for name in ["a", "b"] {
            std::fs::write(
                directory.path().join(name).join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            )
            .expect("write member manifest");
            std::fs::write(
                directory.path().join(name).join("src").join("lib.rs"),
                format!(
                    "pub fn x() -> i32 {{ {n} }}\n",
                    n = if name == "a" { 1 } else { 2 }
                ),
            )
            .expect("write lib");
            std::fs::write(
                directory.path().join(name).join("build.rs"),
                "use std::thread; use std::time::Duration;\nfn main() { thread::sleep(Duration::from_secs(2)); }\n",
            )
            .expect("write build.rs");
        }
        let client = Client::new(0).expect("empty jobserver");
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(cargo);
        command
            .arg("check")
            .arg("--offline")
            .current_dir(directory.path());
        client.configure(&mut command);
        let mut child = command.spawn().expect("spawn cargo");
        let deadline = Instant::now() + Duration::from_secs(6);
        let started = Instant::now();
        let mut finished = None;
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().expect("poll cargo") {
                finished = Some((status, started.elapsed()));
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        // With zero tokens in the pool Cargo may still run one unit on its
        // implicit token, but every further unit blocks until that token is
        // returned. Two two-second build scripts therefore take at least four
        // seconds when Cargo honours the hosted pool.
        let elapsed = finished
            .as_ref()
            .map(|(_, duration)| *duration)
            .unwrap_or_else(|| started.elapsed());
        if finished.is_none() {
            let _ = child.kill();
        }
        assert!(
            elapsed >= Duration::from_secs(3),
            "cargo ignored the hosted jobserver (finished in {elapsed:?})"
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn a_hosted_pool_survives_teardown_while_a_client_waits() {
        let governor = TokenGovernor::start(2, ResourceProfile::Balanced).expect("jobserver");
        let client = governor.jobserver().clone();
        let waiting = thread::spawn(move || {
            // Two tokens exist; the second acquisition blocks until release.
            client.acquire_raw().map(|()| client.acquire_raw())
        });
        // Give the waiting thread time to take the pool's tokens.
        thread::sleep(Duration::from_millis(50));
        drop(governor);
        // Teardown must not hang, and the waiting client keeps working.
        assert!(waiting.join().is_ok(), "the waiting client panicked");
    }
}
