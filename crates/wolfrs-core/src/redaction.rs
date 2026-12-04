//! Credential-redaction helpers for logs, diagnostics, and telemetry.
//!
//! Redaction is keyed on the variable/argument name, never on the value. This
//! keeps token formats from dictating the security policy and prevents a token
//! from surviving because it happens to look ordinary.

/// Replacement text emitted in place of a secret value.
pub const REDACTED: &str = "[REDACTED]";

const SENSITIVE_MARKERS: &[&str] = &[
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "CREDENTIAL",
    "AUTHORIZATION",
    "PRIVATE_KEY",
    "API_KEY",
    "ACCESS_KEY",
];

/// Returns `true` when a variable or argument name denotes a credential.
///
/// Matching is case-insensitive, treats `-` and `_` as equivalent, and ignores
/// leading dashes so CLI flags such as `--registry-token` are recognized.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let normalized = key
        .trim()
        .trim_start_matches('-')
        .to_ascii_uppercase()
        .replace('-', "_");
    if normalized.is_empty() {
        return false;
    }
    SENSITIVE_MARKERS
        .iter()
        .any(|marker| normalized.contains(marker))
        || normalized.ends_with("_KEY")
}

/// Returns [`REDACTED`] when `key` denotes a credential, otherwise `value`.
#[must_use]
pub fn redact_value<'a>(key: &str, value: &'a str) -> &'a str {
    if is_sensitive_key(key) {
        REDACTED
    } else {
        value
    }
}

/// Redacts the value in a `KEY=VALUE` assignment.
#[must_use]
pub fn redact_key_value(assignment: &str) -> String {
    match assignment.split_once('=') {
        Some((key, _)) if is_sensitive_key(key) => format!("{key}={REDACTED}"),
        _ => assignment.to_owned(),
    }
}

/// Redacts credential-bearing environment variables.
#[must_use]
pub fn redact_env_vars<I, K, V>(vars: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<String>,
    V: Into<String>,
{
    vars.into_iter()
        .map(|(key, value)| {
            let key = key.into();
            let value = value.into();
            let value = if is_sensitive_key(&key) {
                REDACTED.to_owned()
            } else {
                value
            };
            (key, value)
        })
        .collect()
}

/// Redacts credential-bearing command-line arguments.
///
/// Supports both `--flag=value` and `--flag value` forms.
#[must_use]
pub fn redact_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut redacted = Vec::new();
    let mut redact_next = false;

    for argument in args {
        let argument = argument.as_ref();
        if redact_next {
            redacted.push(REDACTED.to_owned());
            redact_next = false;
            continue;
        }

        if let Some((key, _)) = argument.split_once('=')
            && is_sensitive_key(key)
        {
            redacted.push(format!("{key}={REDACTED}"));
            continue;
        }

        if argument.starts_with('-') && is_sensitive_key(argument) {
            redact_next = true;
        }
        redacted.push(argument.to_owned());
    }

    redacted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_credential_keys_are_detected() {
        assert!(is_sensitive_key("CARGO_REGISTRY_TOKEN"));
        assert!(is_sensitive_key("WOLFRS_TOKEN"));
        assert!(is_sensitive_key("AWS_SECRET_ACCESS_KEY"));
        assert!(is_sensitive_key("--api-key"));
        assert!(is_sensitive_key("--registry-token"));
        assert!(is_sensitive_key("GITHUB_TOKEN"));
    }

    #[test]
    fn ordinary_keys_are_not_redacted() {
        assert!(!is_sensitive_key("PATH"));
        assert!(!is_sensitive_key("CARGO_HOME"));
        assert!(!is_sensitive_key("MONKEY"));
        assert!(!is_sensitive_key(""));
        assert_eq!(redact_value("PATH", "/usr/bin"), "/usr/bin");
    }

    #[test]
    fn environment_variables_are_redacted_by_key() {
        let redacted = redact_env_vars([
            ("PATH", "/usr/bin"),
            ("CARGO_REGISTRY_TOKEN", "cargo-secret"),
            ("WOLFRS_TOKEN", "wolf-secret"),
        ]);
        assert_eq!(
            redacted,
            vec![
                ("PATH".to_owned(), "/usr/bin".to_owned()),
                ("CARGO_REGISTRY_TOKEN".to_owned(), REDACTED.to_owned()),
                ("WOLFRS_TOKEN".to_owned(), REDACTED.to_owned()),
            ]
        );
    }

    #[test]
    fn assignments_keep_the_key_but_hide_the_value() {
        assert_eq!(
            redact_key_value("WOLFRS_TOKEN=abc123"),
            "WOLFRS_TOKEN=[REDACTED]"
        );
        assert_eq!(redact_key_value("PATH=/usr/bin"), "PATH=/usr/bin");
    }

    #[test]
    fn cli_arguments_are_redacted_in_both_forms() {
        let redacted = redact_args([
            "wolfrs",
            "publish",
            "--token=inline-secret",
            "--registry-token",
            "separate-secret",
            "--verbose",
        ]);
        assert_eq!(
            redacted,
            vec![
                "wolfrs".to_owned(),
                "publish".to_owned(),
                "--token=[REDACTED]".to_owned(),
                "--registry-token".to_owned(),
                REDACTED.to_owned(),
                "--verbose".to_owned(),
            ]
        );
    }
}
