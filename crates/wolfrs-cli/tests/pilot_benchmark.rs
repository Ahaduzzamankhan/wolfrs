//! Reproducible `WolfPilot` benchmark baseline.
//!
//! The harness builds a generated workspace of independent libraries three
//! ways — plain `cargo build -j <cores>`, `wolfrs build --profile-resource
//! low-resource`, and `wolfrs build --profile-resource fast` — and reports wall
//! time plus the peak resident set size of the whole build process tree.
//!
//! It is `#[ignore]`d because it compiles a synthetic workspace; run it with:
//!
//! ```text
//! cargo test -p wolfrs-cli --test pilot_benchmark -- --ignored --nocapture
//! ```

#![allow(clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tempfile::TempDir;

const LIBRARIES: usize = 8;
const FUNCTIONS: usize = 250;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(20);

/// One measured build.
struct Measurement {
    label: &'static str,
    wall: Duration,
    peak_rss: u64,
}

/// Samples the summed RSS of a process tree until stopped.
struct TreeSampler {
    peak: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl TreeSampler {
    fn start(root: u32) -> Self {
        let peak = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let peak_for_thread = Arc::clone(&peak);
        let stop_for_thread = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let root = sysinfo::Pid::from_u32(root);
            let mut system = sysinfo::System::new();
            while !stop_for_thread.load(Ordering::Relaxed) {
                system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
                let current = tree_memory(&system, root);
                peak_for_thread.fetch_max(current, Ordering::Relaxed);
                std::thread::sleep(SAMPLE_INTERVAL);
            }
        });
        Self {
            peak,
            stop,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> u64 {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.peak.load(Ordering::Relaxed)
    }
}

/// Sums the RSS of `root` and every descendant process.
fn tree_memory(system: &sysinfo::System, root: sysinfo::Pid) -> u64 {
    let mut total = 0u64;
    for (pid, process) in system.processes() {
        let mut current = *pid;
        for _ in 0..32 {
            if current == root {
                total = total.saturating_add(process.memory());
                break;
            }
            match system.process(current).and_then(|process| process.parent()) {
                Some(parent) => current = parent,
                None => break,
            }
        }
    }
    total
}

/// A generated workspace with `LIBRARIES` independent path dependencies.
struct Workspace {
    _directory: TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let directory = TempDir::new().expect("workspace");
        let root = directory.path().join("bench");
        let home = directory.path().join("home");
        fs::create_dir_all(root.join("src")).expect("create src");
        fs::create_dir_all(&home).expect("create home");
        fs::write(root.join("src").join("main.rs"), "fn main() {}\n").expect("write main");
        let mut manifest = String::from(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\nmembers = [\n",
        );
        for index in 0..LIBRARIES {
            manifest.push_str(&format!("    \"libs/bench_lib_{index}\",\n"));
        }
        manifest.push_str("]\n\n[dependencies]\n");
        for index in 0..LIBRARIES {
            manifest.push_str(&format!(
                "bench_lib_{index} = {{ path = \"libs/bench_lib_{index}\" }}\n"
            ));
            let library = root.join("libs").join(format!("bench_lib_{index}"));
            fs::create_dir_all(library.join("src")).expect("create library");
            fs::write(
                library.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"bench_lib_{index}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"src/lib.rs\"\n"
                ),
            )
            .expect("write library manifest");
            fs::write(library.join("src").join("lib.rs"), library_source(index))
                .expect("write library source");
        }
        fs::write(root.join("Cargo.toml"), manifest).expect("write manifest");
        Self {
            _directory: directory,
            root,
            home,
        }
    }

    fn clean(&self) {
        let target = self.root.join("target");
        if target.exists() {
            fs::remove_dir_all(&target).expect("clean target");
        }
    }

    fn ensure_cargo_build(&self, jobs: usize, release: bool, label: &'static str) -> Measurement {
        self.clean();
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(cargo);
        command.args(["build", "--quiet", "--jobs", &jobs.to_string()]);
        if release {
            command.arg("--release");
        }
        command
            .current_dir(&self.root)
            .env("CARGO_TARGET_DIR", self.root.join("target"))
            .env("CARGO_NET_OFFLINE", "true");
        measure(label, command)
    }

    fn ensure_wolfrs_build(
        &self,
        profile: &str,
        label: &'static str,
        release: bool,
        environment: &[(&str, &str)],
    ) -> Measurement {
        self.clean();
        let mut command = Command::new(assert_cmd::cargo::cargo_bin("wolfrs"));
        command.args(["build", "--quiet", "--profile-resource", profile]);
        if release {
            command.arg("--release");
        }
        command
            .current_dir(&self.root)
            .env("WOLFRS_HOME", self.home.join(format!("wolfrs-{profile}")))
            .env("CARGO_HOME", self.home.join("cargo-home"))
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CI")
            .env_remove("WOLFRS_PILOT_MEMORY_OVERRIDE");
        for (key, value) in environment {
            command.env(key, value);
        }
        measure(label, command)
    }
}

/// Runs `command`, returning its wall time and peak process-tree RSS.
fn measure(label: &'static str, mut command: Command) -> Measurement {
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let started = Instant::now();
    let mut child = command.spawn().expect("spawn build");
    let sampler = TreeSampler::start(child.id());
    let status = child.wait().expect("wait for build");
    let wall = started.elapsed();
    let peak_rss = sampler.finish();
    assert!(status.success(), "{label} build failed");
    Measurement {
        label,
        wall,
        peak_rss,
    }
}

/// Generates a library with `FUNCTIONS` codegen'd units.
fn library_source(index: usize) -> String {
    let mut source = String::new();
    for function in 0..FUNCTIONS {
        source.push_str(&format!(
            "pub fn unit_{function}(value: u64) -> u64 {{ value.wrapping_mul({}).rotate_left(7) ^ {} }}\n",
            function as u64 + 3,
            index as u64 * 31 + function as u64
        ));
    }
    source.push_str("pub fn total() -> u64 {\n    let mut sum = 0u64;\n");
    for function in 0..FUNCTIONS {
        source.push_str(&format!(
            "    sum = sum.wrapping_add(unit_{function}(1));\n"
        ));
    }
    source.push_str("    sum\n}\n");
    source
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[test]
#[ignore = "compiles a generated workspace; run explicitly for a baseline"]
fn wolfpilot_versus_static_jobs_baseline() {
    let workspace = Workspace::new();
    let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
    // 100 MiB free of 4 GiB: critical for every profile. This exercises the
    // same path a real memory-capped cgroup would trigger, without needing an
    // OOM-prone build.
    let constrained = [("WOLFRS_PILOT_MEMORY_OVERRIDE", "104857600:4294967296")];
    let measurements = [
        workspace.ensure_cargo_build(cores, false, "cargo -j (debug)"),
        workspace.ensure_wolfrs_build("low-resource", "low-resource (debug)", false, &[]),
        workspace.ensure_wolfrs_build("fast", "fast (debug)", false, &[]),
        workspace.ensure_cargo_build(cores, true, "cargo -j (release)"),
        workspace.ensure_wolfrs_build("low-resource", "low-resource (release)", true, &[]),
        workspace.ensure_wolfrs_build("fast", "fast (release)", true, &[]),
        workspace.ensure_wolfrs_build(
            "low-resource",
            "low-resource (critical)",
            false,
            &constrained,
        ),
    ];
    println!(
        "\nWolfPilot baseline: {LIBRARIES} libraries x {FUNCTIONS} functions, {cores} logical cores, {}",
        std::env::consts::OS
    );
    for measurement in &measurements {
        println!(
            "{:<24}{:>12.2}{:>16.1}",
            measurement.label,
            measurement.wall.as_secs_f64(),
            mib(measurement.peak_rss)
        );
    }
    let low = &measurements[1];
    let fast = &measurements[2];
    assert!(
        low.peak_rss > 0 && fast.peak_rss > 0,
        "RSS sampling produced no data"
    );
    assert!(
        low.wall >= Duration::from_millis(100),
        "the low-resource build finished implausibly quickly"
    );
}
