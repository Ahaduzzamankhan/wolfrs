//! Security regression coverage: credentials must never survive redaction.

use wolfrs_core::{REDACTED, redact_args, redact_env_vars, redact_key_value};

#[test]
fn registry_tokens_are_removed_from_environment_dumps() {
    let redacted = redact_env_vars([
        ("CARGO_REGISTRY_TOKEN", "cargo-token-value"),
        ("WOLFRS_TOKEN", "wolfrs-token-value"),
        ("CARGO_HOME", "/home/user/.cargo"),
    ]);

    let rendered = format!("{redacted:?}");
    assert!(!rendered.contains("cargo-token-value"));
    assert!(!rendered.contains("wolfrs-token-value"));
    assert!(rendered.contains("CARGO_HOME"));
    assert!(rendered.contains(REDACTED));
}

#[test]
fn command_lines_are_safe_to_log() {
    let redacted = redact_args([
        "wolfrs",
        "publish",
        "--token",
        "inline-token-value",
        "--api-key=api-key-value",
        "--verbose",
    ]);
    let rendered = redacted.join(" ");
    assert!(!rendered.contains("inline-token-value"));
    assert!(!rendered.contains("api-key-value"));
    assert!(rendered.contains("--token"));
    assert!(rendered.contains("--api-key=[REDACTED]"));
}

#[test]
fn assignment_redaction_preserves_the_key() {
    assert_eq!(
        redact_key_value("WOLFRS_TOKEN=super-secret"),
        "WOLFRS_TOKEN=[REDACTED]"
    );
}
