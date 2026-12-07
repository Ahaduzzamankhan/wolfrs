//! Manifest/lockfile integration tests: a mock sparse registry, the add/update/
//! install flows against it, trust-policy preflight for build.rs and
//! proc-macro crates, and a `cargo check --locked` lockfile acceptance
//! check for the lockfile written by `wolfrs add`.

#![allow(clippy::expect_used)]

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Output};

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
    let (status_line, content_type, body): (String, &'static str, Vec<u8>) = if path
        == "/config.json"
    {
        let config = format!(r#"{{"dl":"{base}/dl/{{crate}}/{{version}}.crate","api":"{base}"}}"#);
        (
            "HTTP/1.1 200 OK".to_string(),
            "application/json",
            config.into_bytes(),
        )
    } else if let Some(rest) = path.strip_prefix("/dl/") {
        let rest = rest.trim_end_matches(".crate");
        let (name, version) = rest.split_once('/').unwrap_or(("", ""));
        let body = crates
            .get(&(name.to_owned(), version.to_owned()))
            .cloned()
            .unwrap_or_default();
        (
            "HTTP/1.1 200 OK".to_string(),
            "application/octet-stream",
            body,
        )
    } else {
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        let body = match index.get(&name) {
            Some(text) => text.as_bytes().to_vec(),
            None => Vec::new(),
        };
        ("HTTP/1.1 200 OK".to_string(), "application/json", body)
    };
    let head = format!(
        "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

// ---------------------------------------------------------------------------
// Crate fixture helpers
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

fn index_line_with_deps(name: &str, version: &str, cksum: &str, deps: &[(&str, &str)]) -> String {
    let deps: Vec<String> = deps
        .iter()
        .map(|(dep, req)| {
            format!(
                "{{\"name\":\"{dep}\",\"req\":\"{req}\",\"features\":[],\"optional\":false,\"default_features\":true,\"target\":null,\"kind\":\"normal\"}}"
            )
        })
        .collect();
    format!(
        "{{\"name\":\"{name}\",\"vers\":\"{version}\",\"deps\":[{}],\"cksum\":\"{cksum}\",\"features\":{{}},\"features2\":{{}},\"yanked\":false}}",
        deps.join(",")
    )
}

fn index_line(name: &str, version: &str, cksum: &str) -> String {
    format!(
        "{{\"name\":\"{name}\",\"vers\":\"{version}\",\"deps\":[],\"cksum\":\"{cksum}\",\"features\":{{}},\"features2\":{{}},\"yanked\":false}}"
    )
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

fn spawn_registry_from_specs(specs: &[CrateSpec]) -> String {
    let mut index = HashMap::new();
    let mut crates = CrateMap::new();
    for spec in specs {
        let bytes = crate_archive(spec);
        let cksum = sha256_hex(&bytes);
        index.insert(
            spec.name.clone(),
            index_line(&spec.name, &spec.version, &cksum),
        );
        crates.insert((spec.name.clone(), spec.version.clone()), bytes);
    }
    spawn_mock_registry(index, crates)
}

fn demo_spec() -> CrateSpec {
    CrateSpec {
        name: "demo".to_owned(),
        version: "1.2.3".to_owned(),
        manifest: "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2021\"\n\n[lib]\nname = \"demo\"\npath = \"src/lib.rs\"\n".to_owned(),
        files: vec![("demo-1.2.3/src/lib.rs".to_owned(), "pub fn demo() {}\n".to_owned())],
    }
}

fn builder_spec() -> CrateSpec {
    CrateSpec {
        name: "builder".to_owned(),
        version: "1.2.3".to_owned(),
        manifest: "[package]\nname = \"builder\"\nversion = \"1.2.3\"\nedition = \"2021\"\nbuild = \"build.rs\"\n".to_owned(),
        files: vec![
            ("builder-1.2.3/src/lib.rs".to_owned(), "pub fn build() {}\n".to_owned()),
            ("builder-1.2.3/build.rs".to_owned(), "fn main() {}\n".to_owned()),
        ],
    }
}

fn proc_macro_spec() -> CrateSpec {
    CrateSpec {
        name: "proc_macro_helper".to_owned(),
        version: "0.1.0".to_owned(),
        manifest: "[lib]\ncrate-type = [\"proc-macro\"]\nname = \"proc_macro_helper\"\nversion = \"0.1.0\"\nedition = \"2021\"\n".to_owned(),
        files: vec![("proc_macro_helper-0.1.0/src/lib.rs".to_owned(), "pub fn f() {}\n".to_owned())],
    }
}

fn registry_with_build_script() -> String {
    spawn_registry_from_specs(&[demo_spec(), builder_spec()])
}

fn registry_with_proc_macro() -> String {
    spawn_registry_from_specs(&[demo_spec(), proc_macro_spec()])
}

// ---------------------------------------------------------------------------
// Project / command helpers
// ---------------------------------------------------------------------------

fn write_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).expect("create src dir");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write manifest");
    fs::write(dir.join("src").join("main.rs"), "fn main() {}\n").expect("write main.rs");
}

fn config_args(base: &str) -> Vec<String> {
    vec![
        "--config".to_owned(),
        format!("registry.index={base}"),
        "--config".to_owned(),
        "registry.allow-insecure-local=true".to_owned(),
    ]
}

fn run_wolfrs(args: &[String], cwd: &Path, home: &Path) -> Output {
    let mut command = wolfrs();
    command
        .args(args)
        .current_dir(cwd)
        .env("WOLFRS_HOME", home.join("wolfrs-home"))
        .env("CARGO_HOME", home.join("cargo-home"))
        .env("USERPROFILE", home)
        .env("HOME", home);
    command.output().expect("run wolfrs")
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "wolfrs failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn assert_failure(output: &Output) {
    assert!(!output.status.success(), "wolfrs unexpectedly succeeded");
}

fn args_of(parts: &[&str], extra: Vec<String>) -> Vec<String> {
    let mut args = Vec::new();
    args.extend(parts.iter().map(|part| part.to_string()));
    args.extend(extra);
    args
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn add_writes_manifest_and_lockfile_from_mock_registry() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(
        &args_of(&["add", "demo@1.2.3"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let manifest = fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        manifest.contains("demo"),
        "manifest missing demo: {manifest}"
    );
    assert!(
        manifest.contains("1.2.3"),
        "manifest missing version: {manifest}"
    );

    let lock = fs::read_to_string(project.join("Cargo.lock")).expect("read lock");
    assert!(lock.contains("demo"), "lock missing demo: {lock}");
    assert!(lock.contains("1.2.3"), "lock missing version: {lock}");
}

#[test]
fn update_reresolves_existing_dependency() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(
        &args_of(&["add", "demo@1.2.3"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let output = run_wolfrs(
        &args_of(&["update"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let lock = fs::read_to_string(project.join("Cargo.lock")).expect("read lock");
    assert!(lock.contains("\"demo\""), "lock missing demo: {lock}");
    assert!(
        lock.contains("\"1.2.3\""),
        "lock missing demo 1.2.3: {lock}"
    );
}

#[test]
fn add_warns_for_build_script_crate_under_default_policy() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(
        &args_of(&["add", "builder@1.2.3"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stderr.contains("warning: crate `builder 1.2.3` triggers compile-time code execution"),
        "stderr missing policy warning: {stderr}"
    );

    let manifest = fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        manifest.contains("builder"),
        "manifest missing builder: {manifest}"
    );
}

#[test]
fn add_blocks_build_script_crate_under_strict_policy() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let strict = vec!["--trust-policy".to_owned(), "strict".to_owned()];
    let output = run_wolfrs(
        &args_of(
            &["add", "builder@1.2.3"],
            strict.into_iter().chain(config_args(&base)).collect(),
        ),
        project,
        home.path(),
    );
    assert_failure(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stderr.contains("trust policy `strict` blocks unapproved"),
        "stderr should explain the strict block, got: {stderr}"
    );

    let manifest = fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        !manifest.contains("builder"),
        "manifest must be unchanged, found: {manifest}"
    );
    assert!(
        !project.join("Cargo.lock").exists(),
        "lockfile must not be written"
    );
}

#[test]
fn add_resolves_range_requirement_to_highest_version() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(
        &args_of(&["add", "demo@1.2"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let manifest = fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        manifest.contains("demo"),
        "manifest missing demo: {manifest}"
    );
    let lock = fs::read_to_string(project.join("Cargo.lock")).expect("read lock");
    assert!(
        lock.contains("\"1.2.3\""),
        "lock missing demo 1.2.3: {lock}"
    );
}

#[test]
fn add_warns_for_proc_macro_crate_under_default_policy() {
    let home = TempDir::new().expect("home");
    let base = registry_with_proc_macro();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(
        &args_of(&["add", "proc_macro_helper@0.1.0"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stderr.contains(
            "warning: crate `proc_macro_helper 0.1.0` triggers compile-time code execution"
        ),
        "stderr missing policy warning: {stderr}"
    );

    let manifest = fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        manifest.contains("proc_macro_helper"),
        "manifest missing proc_macro_helper: {manifest}"
    );
}

#[test]
fn install_hydrates_crates_into_store_and_target() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndemo = \"1.2.3\"\n",
    )
    .expect("write manifest");

    let output = run_wolfrs(
        &args_of(&["install"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let materialized = project
        .join("target")
        .join("wolfrs")
        .join("deps")
        .join("demo-1.2.3");
    assert!(
        materialized.is_dir(),
        "expected materialized dir {materialized:?}"
    );
    let store = home.path().join("wolfrs-home").join("store").join("v1");
    assert!(store.exists(), "expected store at {store:?}");
}

#[test]
fn install_blocks_build_script_crate_under_strict_policy() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbuilder = \"1.2.3\"\n",
    )
    .expect("write manifest");

    let strict = vec!["--trust-policy".to_owned(), "strict".to_owned()];
    let output = run_wolfrs(
        &args_of(
            &["install"],
            strict.into_iter().chain(config_args(&base)).collect(),
        ),
        project,
        home.path(),
    );
    assert_failure(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stderr.contains("trust policy `strict` blocks unapproved"),
        "stderr should explain the strict block, got: {stderr}"
    );

    let materialized = project
        .join("target")
        .join("wolfrs")
        .join("deps")
        .join("builder-1.2.3");
    assert!(
        !materialized.exists(),
        "build-script crate must not be materialized: {materialized:?}"
    );
}

#[test]
fn install_warns_for_build_script_crate_under_default_policy() {
    let home = TempDir::new().expect("home");
    let base = registry_with_build_script();
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbuilder = \"1.2.3\"\n",
    )
    .expect("write manifest");

    let output = run_wolfrs(
        &args_of(&["install"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stderr.contains("warning: crate `builder 1.2.3` triggers compile-time code execution"),
        "stderr missing policy warning: {stderr}"
    );
}

/// Version-and-dependency aware variant of [`CrateSpec`] for graphs that lock
/// two versions of one crate name.
struct GraphSpec {
    name: String,
    versions: Vec<(String, Vec<(String, String)>)>,
}

fn graph_spec(name: &str, versions: &[(&str, &[(&str, &str)])]) -> GraphSpec {
    GraphSpec {
        name: name.to_owned(),
        versions: versions
            .iter()
            .map(|(version, deps)| {
                (
                    (*version).to_owned(),
                    deps.iter()
                        .map(|(dep, req)| ((*dep).to_owned(), (*req).to_owned()))
                        .collect(),
                )
            })
            .collect(),
    }
}

fn spawn_graph_registry(specs: &[GraphSpec]) -> String {
    let mut index: HashMap<String, String> = HashMap::new();
    let mut crates = CrateMap::new();
    for spec in specs {
        let mut body = String::new();
        for (version, deps) in &spec.versions {
            let manifest = format!(
                "[package]\nname = \"{}\"\nversion = \"{version}\"\nedition = \"2021\"\n\n[lib]\nname = \"{}\"\npath = \"src/lib.rs\"\n",
                spec.name,
                spec.name.replace('-', "_")
            );
            let crate_spec = CrateSpec {
                name: spec.name.clone(),
                version: version.clone(),
                manifest,
                files: vec![(
                    format!("{}-{version}/src/lib.rs", spec.name),
                    "pub fn ok() {}\n".to_owned(),
                )],
            };
            let bytes = crate_archive(&crate_spec);
            let cksum = sha256_hex(&bytes);
            let deps: Vec<(&str, &str)> = deps
                .iter()
                .map(|(dep, req)| (dep.as_str(), req.as_str()))
                .collect();
            body.push_str(&index_line_with_deps(&spec.name, version, &cksum, &deps));
            body.push('\n');
            crates.insert((spec.name.clone(), version.clone()), bytes);
        }
        index.insert(spec.name.clone(), body);
    }
    spawn_mock_registry(index, crates)
}

fn sha2_blake3_registry() -> String {
    spawn_graph_registry(&[
        graph_spec(
            "sha2",
            &[(
                "0.10.9",
                &[("cpufeatures", "^0.2.0"), ("digest", "^0.10.7")],
            )],
        ),
        graph_spec("digest", &[("0.10.7", &[])]),
        graph_spec("blake3", &[("1.8.9", &[("cpufeatures", "^0.3.0")])]),
        graph_spec("cpufeatures", &[("0.2.17", &[]), ("0.3.1", &[])]),
        graph_spec("cfg-if", &[("1.0.0", &[])]),
    ])
}

#[test]
fn multi_version_graph_locks_two_cpufeatures_versions() {
    let home = TempDir::new().expect("home");
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    let base = sha2_blake3_registry();
    write_project(project);
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nsha2 = \"=0.10.9\"\nblake3 = \"=1.8.9\"\n",
    )
    .expect("write manifest");

    let output = run_wolfrs(
        &args_of(&["install"], config_args(&base)),
        project,
        home.path(),
    );
    assert_success(&output);

    let lock = fs::read_to_string(project.join("Cargo.lock")).expect("read lock");
    assert_eq!(
        lock.matches("name = \"cpufeatures\"").count(),
        2,
        "both cpufeatures versions must be locked: {lock}"
    );
    assert!(lock.contains("version = \"0.2.17\""), "{lock}");
    assert!(lock.contains("version = \"0.3.1\""), "{lock}");
    assert!(
        lock.contains("\"cpufeatures 0.2.17\""),
        "sha2's dependency must be version-qualified: {lock}"
    );
    assert!(
        lock.contains("\"cpufeatures 0.3.1\""),
        "blake3's dependency must be version-qualified: {lock}"
    );
}

#[test]
fn cargo_locked_acceptance_for_wolfrs_lockfile() {
    let home = TempDir::new().expect("home");
    let dir = TempDir::new().expect("project");
    let project = dir.path();
    write_project(project);

    let output = run_wolfrs(&args_of(&["install"], vec![]), project, home.path());
    assert_success(&output);

    let lock_path = project.join("Cargo.lock");
    let lock_before = fs::read_to_string(&lock_path).expect("read lock");
    assert!(
        lock_before.contains("app"),
        "lock should contain the workspace package: {lock_before}"
    );

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["check", "--locked"])
        .current_dir(project)
        .env("CARGO_HOME", home.path().join("cargo-home"))
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("WOLFRS_HOME")
        .status()
        .expect("run cargo");
    assert!(status.success(), "cargo check --locked failed");

    let lock_after = fs::read_to_string(&lock_path).expect("read lock after");
    assert_eq!(
        lock_before, lock_after,
        "cargo check --locked must not modify Cargo.lock"
    );
}
