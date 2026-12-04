//! End-to-end binary tests for the Phase 1 CLI contract.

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
