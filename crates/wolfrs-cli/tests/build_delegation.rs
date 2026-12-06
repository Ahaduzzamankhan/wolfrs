//! Build-delegation integration tests: Stage 1 Cargo delegation with offline
//! source-replacement hydration, trust-policy preflight before Cargo runs, and
//! deterministic exit-code mapping.

#![allow(clippy::expect_used)]

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Output;

use assert_cmd::Command as AssertCommand;
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

fn wolfrs() -> AssertCommand {
    AssertCommand::new(assert_cmd::cargo::cargo_bin("wolfrs"))
}

// ---------------------------------------------------------------------------
// Mock sparse registry
// ---------------------------------------------------------------------------

type CrateMap = HashMap<(String, String), Vec<u8>>;

fn spawn_mock_registry(index: HashMap<String, String>, crates: CrateMap) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind localhost");
    let address = listener.local_addr().expect("local address");
    let base = format!("http://{address}");
    let base_for_thread = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => handle_connection(stream, &index, &crates, &base_for_thread),
                Err(_) => break,
            }
        }
    });
    base
}

fn handle_connection(
    mut stream: TcpStream,
    index: &HashMap<String, String>,
    crates: &CrateMap,
    base: &str,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => return,
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let (status_line, body): (&str, Vec<u8>) = if path == "/config.json" {
        (
            "HTTP/1.1 200 OK",
            format!(r#"{{"dl":"{base}/dl/{{crate}}/{{version}}.crate","api":"{base}"}}"#)
                .into_bytes(),
        )
    } else if let Some(rest) = path.strip_prefix("/dl/") {
        let rest = rest.trim_end_matches(".crate");
        let (name, version) = rest.split_once('/').unwrap_or(("", ""));
        let body = crates
            .get(&(name.to_owned(), version.to_owned()))
            .cloned()
            .unwrap_or_default();
        ("HTTP/1.1 200 OK", body)
    } else {
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        let body = index
            .get(&name)
            .map_or_else(Vec::new, |text| text.as_bytes().to_vec());
        ("HTTP/1.1 200 OK", body)
    };
    let head = format!(
        "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

// ---------------------------------------------------------------------------
// Crate fixtures
// ---------------------------------------------------------------------------

struct CrateSpec {
    name: String,
    version: String,
    manifest: String,
    files: Vec<(String, String)>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn crate_archive(spec: &CrateSpec) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(spec.manifest.len() as u64);
    header.set_mode(0o644);
    builder
        .append_data(
            &mut header,
            format!("{}/Cargo.toml", spec.name),
            spec.manifest.as_bytes(),
        )
        .expect("append manifest");
    for (path, data) in &spec.files {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        builder
            .append_data(&mut header, path, data.as_bytes())
            .expect("append file");
    }
    let tar_bytes = builder.into_inner().expect("tar bytes");
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&tar_bytes).expect("gzip");
    encoder.finish().expect("finish gzip")
}

fn spawn_registry(specs: &[CrateSpec]) -> String {
    let mut index = HashMap::new();
    let mut crates = CrateMap::new();
    for spec in specs {
        let bytes = crate_archive(spec);
        let cksum = sha256_hex(&bytes);
        index.insert(
            spec.name.clone(),
            format!(
                "{{\"name\":\"{}\",\"vers\":\"{}\",\"deps\":[],\"cksum\":\"{cksum}\",\"features\":{{}},\"features2\":{{}},\"yanked\":false}}",
                spec.name, spec.version
            ),
        );
        crates.insert((spec.name.clone(), spec.version.clone()), bytes);
    }
    spawn_mock_registry(index, crates)
}

fn demo_spec() -> CrateSpec {
    CrateSpec {
        name: "demo".to_owned(),
        version: "1.2.3".to_owned(),
        manifest: "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2021\"\n\n[lib]\npath = \"src/lib.rs\"\n".to_owned(),
        files: vec![(
            "demo-1.2.3/src/lib.rs".to_owned(),
            "pub fn demo() -> u32 { 7 }\n".to_owned(),
        )],
    }
}

fn builder_spec() -> CrateSpec {
    CrateSpec {
        name: "builder".to_owned(),
        version: "1.2.3".to_owned(),
        manifest: "[package]\nname = \"builder\"\nversion = \"1.2.3\"\nedition = \"2021\"\nbuild = \"build.rs\"\n\n[lib]\npath = \"src/lib.rs\"\n".to_owned(),
        files: vec![
            (
                "builder-1.2.3/src/lib.rs".to_owned(),
                "pub fn builder() -> u32 { 3 }\n".to_owned(),
            ),
            ("builder-1.2.3/build.rs".to_owned(), "fn main() {}\n".to_owned()),
        ],
    }
}

// ---------------------------------------------------------------------------
// Project / command helpers
// ---------------------------------------------------------------------------

struct Project {
    _directory: TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Project {
    fn new(manifest: &str, main: &str) -> Self {
        let directory = TempDir::new().expect("project");
        let root = directory.path().join("app");
        let home = directory.path().join("home");
        fs::create_dir_all(root.join("src")).expect("create src");
        fs::create_dir_all(&home).expect("create home");
        fs::write(root.join("Cargo.toml"), manifest).expect("write manifest");
        fs::write(root.join("src").join("main.rs"), main).expect("write main");
        Self {
            _directory: directory,
            root,
            home,
        }
    }

    fn binary(&self) -> PathBuf {
        self.root
            .join("target")
            .join("debug")
            .join(format!("app{}", std::env::consts::EXE_SUFFIX))
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = wolfrs();
        command
            .args(args)
            .current_dir(&self.root)
            .env("WOLFRS_HOME", self.home.join("wolfrs-home"))
            .env("CARGO_HOME", self.home.join("cargo-home"))
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_MANIFEST_DIR");
        command.output().expect("run wolfrs")
    }

    fn run_with_registry(&self, args: &[&str], base: &str) -> Output {
        let mut all: Vec<&str> = args.to_vec();
        all.extend(["--config", "registry.allow-insecure-local=true", "--config"]);
        let mut command = wolfrs();
        command
            .args(&all)
            .arg(format!("registry.index={base}"))
            .current_dir(&self.root)
            .env("WOLFRS_HOME", self.home.join("wolfrs-home"))
            .env("CARGO_HOME", self.home.join("cargo-home"))
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_MANIFEST_DIR");
        command.output().expect("run wolfrs")
    }
}

const BIN_MANIFEST: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "wolfrs failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn build_compiles_a_dependency_free_project_offline() {
    let project = Project::new(BIN_MANIFEST, "fn main() { println!(\"built\"); }\n");
    let output = project.run(&["build"]);
    assert_success(&output);
    assert!(
        project.binary().is_file(),
        "expected {:?}",
        project.binary()
    );
}

#[test]
fn check_succeeds_without_producing_a_binary() {
    let project = Project::new(BIN_MANIFEST, "fn main() {}\n");
    let output = project.run(&["check"]);
    assert_success(&output);
    assert!(!project.binary().is_file());
}

#[test]
fn run_executes_the_binary_and_reports_success() {
    let project = Project::new(BIN_MANIFEST, "fn main() { println!(\"build-ran\"); }\n");
    let output = project.run(&["run"]);
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("build-ran"), "stdout: {stdout}");
}

#[test]
fn test_runs_the_harness() {
    let project = Project::new(
        BIN_MANIFEST,
        "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() { assert_eq!(2 + 2, 4); }\n}\n",
    );
    let output = project.run(&["test"]);
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("works"), "stdout: {stdout}");
}

#[test]
fn clean_removes_the_target_directory() {
    let project = Project::new(BIN_MANIFEST, "fn main() {}\n");
    assert_success(&project.run(&["build"]));
    assert!(project.root.join("target").is_dir());
    assert_success(&project.run(&["clean"]));
    assert!(!project.root.join("target").exists());
}

#[test]
fn package_creates_an_archive() {
    let project = Project::new(BIN_MANIFEST, "fn main() {}\n");
    let output = project.run(&["package", "--allow-dirty"]);
    assert_success(&output);
    let packages = fs::read_dir(project.root.join("target/package")).expect("package output");
    assert!(
        packages.flatten().any(|entry| entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "crate")),
        "no .crate archive produced"
    );
}

#[test]
fn registry_dependency_is_vendored_from_the_store_and_built_offline() {
    let base = spawn_registry(&[demo_spec()]);
    let manifest = format!("{BIN_MANIFEST}\n[dependencies]\ndemo = \"1.2.3\"\n");
    let project = Project::new(&manifest, "fn main() { assert_eq!(demo::demo(), 7); }\n");
    let output = project.run_with_registry(&["build"], &base);
    assert_success(&output);

    let vendor = project.root.join("target/wolfrs/build/vendor/demo-1.2.3");
    assert!(
        vendor.join("Cargo.toml").is_file(),
        "vendor missing manifest"
    );
    let checksum =
        fs::read_to_string(vendor.join(".cargo-checksum.json")).expect("vendor checksum manifest");
    let parsed: serde_json::Value = serde_json::from_str(&checksum).expect("valid json");
    assert_eq!(
        parsed["files"]["Cargo.toml"].as_str().map(str::len),
        Some(64)
    );
    assert_eq!(parsed["package"].as_str().map(str::len), Some(64));

    let config = fs::read_to_string(
        project
            .root
            .join("target/wolfrs/build/source-replacement.toml"),
    )
    .expect("source replacement config");
    assert!(config.contains("[source.crates-io]"), "config: {config}");
    assert!(config.contains("replace-with = \"wolfrs-store\""));
    assert!(config.contains("offline = true"));
}

#[test]
fn offline_build_hydrates_from_the_lockfile_and_store_without_the_registry() {
    let base = spawn_registry(&[demo_spec()]);
    let manifest = format!("{BIN_MANIFEST}\n[dependencies]\ndemo = \"1.2.3\"\n");
    let project = Project::new(&manifest, "fn main() { assert_eq!(demo::demo(), 7); }\n");
    assert_success(&project.run_with_registry(&["build"], &base));

    // Remove all build output, then build with an unreachable registry and
    // offline mode: only Cargo.lock and the store may be used.
    assert_success(&project.run(&["clean"]));
    let output = project.run(&[
        "--offline",
        "build",
        "--config",
        "registry.index=http://127.0.0.1:1/",
    ]);
    assert_success(&output);
    assert!(
        project.binary().is_file(),
        "offline build produced no binary"
    );
}

#[test]
fn strict_policy_blocks_a_build_script_dependency_before_cargo_runs() {
    let base = spawn_registry(&[builder_spec()]);
    let manifest = format!("{BIN_MANIFEST}\n[dependencies]\nbuilder = \"1.2.3\"\n");
    let project = Project::new(
        &manifest,
        "fn main() { assert_eq!(builder::builder(), 3); }\n",
    );
    let output = project.run_with_registry(&["--trust-policy", "strict", "build"], &base);
    assert_eq!(
        output.status.code(),
        Some(5),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("trust policy `strict` blocks unapproved"),
        "stderr: {stderr}"
    );
    assert!(!project.binary().is_file(), "cargo must not have compiled");
    assert!(
        !project.root.join("target/wolfrs/build/vendor").exists(),
        "vendoring must not start after a policy block"
    );
}

#[test]
fn strict_policy_allowlist_permits_a_vetted_build_script() {
    let base = spawn_registry(&[builder_spec()]);
    let manifest = format!("{BIN_MANIFEST}\n[dependencies]\nbuilder = \"1.2.3\"\n");
    let project = Project::new(
        &manifest,
        "fn main() { assert_eq!(builder::builder(), 3); }\n",
    );
    let output = project.run_with_registry(
        &[
            "--trust-policy",
            "strict",
            "build",
            "--config",
            "security.trusted-crates=builder",
        ],
        &base,
    );
    assert_success(&output);
    assert!(project.binary().is_file());
}

#[test]
fn compilation_failure_reports_the_build_exit_code() {
    let project = Project::new(BIN_MANIFEST, "fn main() { let _ = ; }\n");
    let output = project.run(&["build"]);
    assert_eq!(
        output.status.code(),
        Some(6),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error"),
        "cargo diagnostics must be preserved"
    );
}

#[test]
fn test_failure_reports_the_general_exit_code() {
    let project = Project::new(
        BIN_MANIFEST,
        "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn fails() { assert_eq!(1, 2); }\n}\n",
    );
    let output = project.run(&["test"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("test failed"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
