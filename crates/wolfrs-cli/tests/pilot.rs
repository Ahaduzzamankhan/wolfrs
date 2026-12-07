//! `WolfPilot` integration tests: scheduling profiles, pressure-based
//! token withholding, local crate-profile telemetry, and trusted linker
//! selection.

#![allow(clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::Output;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use assert_cmd::Command as AssertCommand;
use tempfile::TempDir;
use wolfrs_build::pilot::CrateProfiles;

const MANIFEST: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// Memory override that reports 100 MiB free of 1 GiB: critical for every
/// profile, without needing a genuinely constrained machine.
const CRITICAL_MEMORY: &str = "104857600:1073741824";

fn wolfrs() -> AssertCommand {
    AssertCommand::new(assert_cmd::cargo::cargo_bin("wolfrs"))
}

struct Project {
    _directory: TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Project {
    fn new() -> Self {
        let directory = TempDir::new().expect("project");
        let root = directory.path().join("app");
        let home = directory.path().join("home");
        fs::create_dir_all(root.join("src")).expect("create src");
        fs::create_dir_all(&home).expect("create home");
        fs::write(root.join("Cargo.toml"), MANIFEST).expect("write manifest");
        fs::write(
            root.join("src").join("main.rs"),
            "fn main() { println!(\"wolfpilot\"); }\n",
        )
        .expect("write main");
        Self {
            _directory: directory,
            root,
            home,
        }
    }

    fn wolfrs_home(&self) -> PathBuf {
        self.home.join("wolfrs-home")
    }

    fn profile_database(&self) -> PathBuf {
        self.wolfrs_home()
            .join("telemetry")
            .join("crate_profiles.sqlite")
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_with_env(arguments, &[])
    }

    fn run_with_env(&self, arguments: &[&str], environment: &[(&str, &str)]) -> Output {
        let mut command = wolfrs();
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("WOLFRS_HOME", self.wolfrs_home())
            .env("CARGO_HOME", self.home.join("cargo-home"))
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_MANIFEST_DIR")
            .env_remove("CI")
            .env_remove("WOLFRS_PILOT_MEMORY_OVERRIDE")
            .env_remove("WOLFRS_PILOT_DISABLE");
        for (key, value) in environment {
            command.env(key, value);
        }
        command.output().expect("run wolfrs")
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "wolfrs failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        stderr(output)
    );
}

#[cfg(windows)]
#[test]
fn windows_low_priority_is_published_to_the_compiler_wrapper() {
    let project = Project::new();
    let configured = project.run(&["config", "set", "build.process-priority", "low"]);
    assert_success(&configured);
    let output = project.run(&["build"]);
    assert_success(&output);
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("priority low"),
        "Windows priority was not applied: {diagnostics}"
    );
}

#[test]
fn low_resource_profile_completes_under_simulated_memory_pressure() {
    let project = Project::new();
    let output = project.run_with_env(
        &["build", "--profile-resource", "low-resource"],
        &[("WOLFRS_PILOT_MEMORY_OVERRIDE", CRITICAL_MEMORY)],
    );
    assert_success(&output);
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("wolfpilot: profile low-resource"),
        "missing plan note: {diagnostics}"
    );
    assert!(
        diagnostics.contains("pressure critical"),
        "pressure was not classified from the override: {diagnostics}"
    );
}

#[test]
fn balanced_build_records_per_crate_profiles_locally() {
    let project = Project::new();
    let output = project.run(&["build"]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("telemetry on"),
        "telemetry should be on outside CI: {}",
        stderr(&output)
    );
    let database = project.profile_database();
    assert!(
        database.is_file(),
        "profile database was not created at {}",
        database.display()
    );
    let profiles = CrateProfiles::open(&database).expect("open profile database");
    let entries = profiles.entries().expect("read profiles");
    assert!(
        entries.iter().any(|entry| entry.crate_name == "app"),
        "the compiled crate was not recorded: {entries:?}"
    );
}

#[test]
fn telemetry_opt_out_writes_no_database() {
    let project = Project::new();
    let output = project.run(&[
        "build",
        "--config",
        "telemetry.local=false",
        "--config",
        "registry.allow-insecure-local=true",
    ]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("telemetry off"),
        "telemetry opt-out was not honored: {}",
        stderr(&output)
    );
    assert!(
        !project.profile_database().exists(),
        "telemetry wrote a database despite the opt-out"
    );
}

#[test]
fn ci_disables_telemetry_by_default() {
    let project = Project::new();
    let output = project.run_with_env(&["build"], &[("CI", "true")]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("telemetry off"),
        "CI should disable telemetry by default: {}",
        stderr(&output)
    );
    assert!(!project.profile_database().exists());
}

#[test]
fn no_wolfpilot_flag_skips_the_scheduler() {
    let project = Project::new();
    let output = project.run(&["build", "--no-wolfpilot"]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("wrapper off"),
        "the scheduler was not disabled: {}",
        stderr(&output)
    );
    assert!(!project.profile_database().exists());
}

#[test]
fn a_linker_binary_in_the_working_directory_is_never_selected() {
    let project = Project::new();
    // A hostile repository may commit `./mold`; it must never be executed.
    let fake = project
        .root
        .join(format!("mold{}", std::env::consts::EXE_SUFFIX));
    fs::write(&fake, b"not a real linker").expect("write fake linker");
    let output = project.run(&[
        "build",
        "--config",
        "build.linker=mold",
        "--config",
        "registry.allow-insecure-local=true",
    ]);
    assert_success(&output);
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("linker system"),
        "an untrusted linker was selected: {diagnostics}"
    );
}

#[test]
fn telemetry_recording_opens_no_network_connection() {
    let project = Project::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind audit listener");
    let address = listener.local_addr().expect("audit address");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let accepted = Arc::new(AtomicUsize::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let accept_counter = Arc::clone(&accepted);
    let stop_flag = Arc::clone(&stopped);
    let audit = std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok(_) => {
                    accept_counter.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    let proxy = format!("http://{address}");
    let output = project.run_with_env(
        &["build"],
        &[
            ("HTTP_PROXY", proxy.as_str()),
            ("HTTPS_PROXY", proxy.as_str()),
            ("ALL_PROXY", proxy.as_str()),
            ("http_proxy", proxy.as_str()),
            ("https_proxy", proxy.as_str()),
            ("all_proxy", proxy.as_str()),
        ],
    );
    // Allow any late connection attempt to reach the listener before auditing.
    std::thread::sleep(Duration::from_millis(300));
    stopped.store(true, Ordering::Relaxed);
    audit.join().expect("join audit listener");
    assert_success(&output);
    assert!(
        project.profile_database().is_file(),
        "telemetry did not run, so the audit proves nothing"
    );
    assert_eq!(
        accepted.load(Ordering::Relaxed),
        0,
        "a build with telemetry opened a network connection"
    );
}

#[test]
fn unknown_linker_configuration_is_rejected() {
    let project = Project::new();
    let output = project.run(&["build", "--config", "build.linker=gold"]);
    assert!(!output.status.success(), "an unknown linker was accepted");
    assert!(
        stderr(&output).contains("unknown linker"),
        "missing linker diagnostic: {}",
        stderr(&output)
    );
}
