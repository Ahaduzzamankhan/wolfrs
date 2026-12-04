//! End-to-end binary tests for the CLI contract.
//!
//! Phase 1 covers parsing and unimplemented-command behavior. Phase 2 adds
//! project scaffolding and configuration inspection/editing.

// Integration test helpers are not annotated with `#[test]`, so Clippy's
// `expect_used` restriction applies to them even though failure is intended.
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;

use assert_cmd::Command;

fn wolfrs() -> Command {
    Command::new(assert_cmd::cargo::cargo_bin("wolfrs"))
}

#[test]
fn help_prints_usage_and_exits_zero() {
    let output = wolfrs().arg("--help").output().expect("help should run");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stdout.contains("Usage: wolfrs [OPTIONS] <COMMAND>"));
    assert!(stderr.is_empty());
}

#[test]
fn help_subcommand_prints_command_help() {
    let output = wolfrs()
        .args(["help", "build"])
        .output()
        .expect("help should run");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    assert!(stdout.contains("Usage: wolfrs build"));
}

#[test]
fn version_prints_semver_and_build_metadata() {
    let output = wolfrs()
        .arg("--version")
        .output()
        .expect("version should run");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    assert!(stdout.starts_with("wolfrs "));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn unimplemented_commands_fail_explicitly() {
    let output = wolfrs().arg("build").output().expect("build should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stderr.contains("error[WOLF-CLI-001]"));
    assert!(stderr.contains("`wolfrs build` is not implemented yet"));
}

#[test]
fn json_mode_emits_ndjson_on_stdout() {
    let output = wolfrs()
        .args(["--message-format", "json", "build"])
        .output()
        .expect("build should run");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());

    let stdout = String::from_utf8(output.stdout).expect("stdout is utf-8");
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 1);

    let event: serde_json::Value =
        serde_json::from_str(lines[0]).expect("stdout must be a JSON event");
    assert_eq!(event["schema_version"], 1);
    assert_eq!(event["type"], "error");
    assert_eq!(event["level"], "error");
    assert_eq!(event["code"], "WOLF-CLI-001");
    assert_eq!(event["exit_code"], 2);
}

#[test]
fn unknown_subcommands_are_cli_errors() {
    let output = wolfrs()
        .arg("definitely-not-a-command")
        .output()
        .expect("command should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stderr.contains("unrecognized subcommand"));
}

#[test]
fn conflicting_global_flags_are_rejected() {
    let output = wolfrs()
        .args(["--quiet", "--verbose", "build"])
        .output()
        .expect("command should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stderr.contains("cannot be used with"));
}

#[test]
fn pass_through_arguments_are_accepted_after_double_dash() {
    let output = wolfrs()
        .args(["run", "--", "--nocapture", "-q"])
        .output()
        .expect("command should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stderr.contains("`wolfrs run` is not implemented yet"));
}

#[test]
fn new_scaffolds_a_package_that_cargo_accepts() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path().join("hello-bin");
    let output = wolfrs()
        .args([
            "new",
            root.to_str().expect("utf-8 path"),
            "--bin",
            "--name",
            "hello-bin",
            "--edition",
            "2021",
            "--vcs",
            "none",
        ])
        .output()
        .expect("new should run");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(root.join("Cargo.toml").is_file());
    assert!(root.join("src/main.rs").is_file());
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("manifest");
    assert!(manifest.contains("name = \"hello-bin\""));
    assert!(manifest.contains("edition = \"2021\""));

    assert_cargo_check(&root);
}

#[test]
fn init_creates_a_library_and_refuses_to_overwrite() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path().join("existing");
    fs::create_dir_all(&root).expect("create directory");

    let output = wolfrs()
        .args([
            "init",
            root.to_str().expect("utf-8 path"),
            "--lib",
            "--name",
            "existing",
            "--vcs",
            "none",
        ])
        .output()
        .expect("init should run");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(root.join("src/lib.rs").is_file());
    assert_cargo_check(&root);

    let output = wolfrs()
        .args(["init", root.to_str().expect("utf-8 path"), "--vcs", "none"])
        .output()
        .expect("second init should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr is utf-8");
    assert!(stderr.contains("WOLF-MAN-005"), "stderr: {stderr}");
}

#[test]
fn config_set_get_list_and_unset_round_trip() {
    let project = Project::new();
    project.write_manifest();

    project
        .command()
        .args(["config", "set", "build.target", "x86_64-pc-windows-msvc"])
        .assert()
        .success();
    let config_text =
        fs::read_to_string(project.root.join(".wolfrs/config.toml")).expect("project config");
    assert!(config_text.contains("target = \"x86_64-pc-windows-msvc\""));

    let output = project
        .command()
        .args(["config", "get", "build.target"])
        .output()
        .expect("get should run");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout"),
        "build.target = \"x86_64-pc-windows-msvc\"\n"
    );

    let output = project
        .command()
        .args(["config", "get", "build.target", "--show-origin"])
        .output()
        .expect("get should run");
    let stdout = String::from_utf8(output.stdout).expect("stdout");
    assert!(stdout.contains(".wolfrs"), "stdout: {stdout}");

    let output = project
        .command()
        .args(["config", "list", "--format", "json"])
        .output()
        .expect("list should run");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout");
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("json object");
    assert_eq!(parsed["build.target"], "x86_64-pc-windows-msvc");

    project
        .command()
        .args(["config", "unset", "build.target"])
        .assert()
        .success();

    let output = project
        .command()
        .args(["config", "get", "build.target"])
        .output()
        .expect("get should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr");
    assert!(stderr.contains("WOLF-CFG-004"), "stderr: {stderr}");
}

#[test]
fn config_redacts_credentials_unless_explicitly_authorized() {
    let project = Project::new();
    project.write_manifest();

    let output = project
        .command()
        .args(["config", "set", "registry.token", "super-secret"])
        .output()
        .expect("set should run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("stderr");
    assert!(stderr.contains("WOLF-CFG-002"), "stderr: {stderr}");

    project
        .command()
        .args(["config", "set", "registry.token", "super-secret", "--force"])
        .assert()
        .success();

    let output = project
        .command()
        .args(["config", "get", "registry.token"])
        .output()
        .expect("get should run");
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout"),
        "registry.token = \"[REDACTED]\"\n"
    );

    let output = project
        .command()
        .args(["config", "get", "registry.token", "--show-secrets"])
        .output()
        .expect("get should run");
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout"),
        "registry.token = \"super-secret\"\n"
    );
}

#[test]
fn config_global_writes_to_the_user_config() {
    let project = Project::new();
    project.write_manifest();

    project
        .command()
        .args(["config", "set", "build.linker", "gold", "--global"])
        .assert()
        .success();

    let user_config = project.wolfrs_home.join("config.toml");
    let text = fs::read_to_string(&user_config).expect("user config");
    assert!(text.contains("linker = \"gold\""));
    assert!(!project.root.join(".wolfrs/config.toml").exists());
}

fn assert_cargo_check(root: &Path) {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = std::process::Command::new(cargo)
        .args(["check", "--offline", "--quiet"])
        .current_dir(root)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_MANIFEST_DIR")
        .status()
        .expect("cargo check should run");
    assert!(status.success(), "generated project failed `cargo check`");
}

/// Isolated project and user-home environment for config tests.
struct Project {
    _directory: tempfile::TempDir,
    root: std::path::PathBuf,
    wolfrs_home: std::path::PathBuf,
    home: std::path::PathBuf,
}

impl Project {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path().join("project");
        let wolfrs_home = directory.path().join("wolfrs-home");
        let home = directory.path().join("home");
        fs::create_dir_all(&root).expect("create project");
        fs::create_dir_all(&wolfrs_home).expect("create wolfrs home");
        fs::create_dir_all(&home).expect("create home");
        Self {
            _directory: directory,
            root,
            wolfrs_home,
            home,
        }
    }

    fn write_manifest(&self) {
        fs::write(
            self.root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("write manifest");
    }

    fn command(&self) -> Command {
        let mut command = wolfrs();
        command
            .current_dir(&self.root)
            .env_clear()
            .env("WOLFRS_HOME", &self.wolfrs_home)
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home);
        command
    }
}
