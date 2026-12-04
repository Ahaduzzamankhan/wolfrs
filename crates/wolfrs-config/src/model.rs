//! Resolved configuration model and value formatting.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::ConfigError;

/// Maximum accepted dotted configuration key length.
pub const MAX_KEY_BYTES: usize = 256;
/// Maximum accepted number of dotted key segments.
pub const MAX_KEY_SEGMENTS: usize = 8;

/// Layer that supplied an effective configuration value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigOrigin {
    /// A WOLFRS built-in default.
    Default,
    /// A user-global configuration file.
    UserConfig {
        /// File that supplied the value.
        path: PathBuf,
    },
    /// A project-local configuration file.
    ProjectConfig {
        /// File that supplied the value.
        path: PathBuf,
    },
    /// A `WOLFRS_*` or `CARGO_*` environment variable.
    Environment {
        /// Environment variable name.
        variable: String,
    },
    /// An explicit command-line override.
    CommandLine,
}

impl ConfigOrigin {
    /// Returns the configuration file path when this origin is a file.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::UserConfig { path } | Self::ProjectConfig { path } => Some(path),
            Self::Default | Self::Environment { .. } | Self::CommandLine => None,
        }
    }

    /// Returns whether this origin is a user-global or project file.
    #[must_use]
    pub const fn is_file(&self) -> bool {
        matches!(self, Self::UserConfig { .. } | Self::ProjectConfig { .. })
    }

    /// Returns whether this origin is a user-global file.
    #[must_use]
    pub const fn is_user_config(&self) -> bool {
        matches!(self, Self::UserConfig { .. })
    }
}

impl fmt::Display for ConfigOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => formatter.write_str("built-in default"),
            Self::UserConfig { path } => write!(formatter, "user config `{}`", path.display()),
            Self::ProjectConfig { path } => {
                write!(formatter, "project config `{}`", path.display())
            }
            Self::Environment { variable } => {
                write!(formatter, "environment variable `{variable}`")
            }
            Self::CommandLine => formatter.write_str("command line"),
        }
    }
}

/// Effective security trust policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrustPolicy {
    /// Warn about compile-time code execution.
    #[default]
    Default,
    /// Permit vetted compile-time code execution.
    Trusted,
    /// Block unapproved compile-time code execution.
    Strict,
    /// Evaluate a project-provided capability policy.
    Custom,
}

impl TrustPolicy {
    /// Returns the lowercase spelling accepted in configuration files.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Trusted => "trusted",
            Self::Strict => "strict",
            Self::Custom => "custom",
        }
    }

    /// Parses a configuration spelling of a trust policy.
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "default" => Ok(Self::Default),
            "trusted" => Ok(Self::Trusted),
            "strict" => Ok(Self::Strict),
            "custom" => Ok(Self::Custom),
            _ => Err(ConfigError::InvalidValue {
                key: "security.trust-policy".to_owned(),
                reason: format!(
                    "expected `default`, `trusted`, `strict`, or `custom`, got `{value}`"
                ),
            }),
        }
    }

    /// Returns the relative strength used by the project-config guard.
    ///
    /// A lower rank must never replace a higher rank established by user or CI
    /// configuration.
    #[must_use]
    pub const fn strength(self) -> u8 {
        match self {
            Self::Default | Self::Custom => 0,
            Self::Trusted => 1,
            Self::Strict => 2,
        }
    }
}

impl fmt::Display for TrustPolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Effective `WolfPilot` resource profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ResourceProfile {
    /// Maximize throughput when memory headroom is available.
    Fast,
    /// Balance throughput against memory pressure.
    #[default]
    Balanced,
    /// Minimize peak memory and compiler concurrency.
    LowResource,
}

impl ResourceProfile {
    /// Returns the lowercase spelling accepted in configuration files.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::LowResource => "low-resource",
        }
    }

    /// Parses a configuration spelling of a resource profile.
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "fast" => Ok(Self::Fast),
            "balanced" => Ok(Self::Balanced),
            "low-resource" => Ok(Self::LowResource),
            _ => Err(ConfigError::InvalidValue {
                key: "build.resource-profile".to_owned(),
                reason: format!("expected `fast`, `balanced`, or `low-resource`, got `{value}`"),
            }),
        }
    }
}

impl fmt::Display for ResourceProfile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One effective configuration value and the layer that supplied it.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigEntry {
    /// Effective TOML value.
    pub value: toml::Value,
    /// Highest-precedence layer that contributed the value.
    pub origin: ConfigOrigin,
}

/// A lower-precedence override rejected by a security guard.
#[derive(Clone, Debug, PartialEq)]
pub struct IgnoredOverride {
    /// Rejected key.
    pub key: String,
    /// Rejected value.
    pub value: toml::Value,
    /// Layer that attempted the override.
    pub origin: ConfigOrigin,
    /// Why the override was rejected.
    pub reason: &'static str,
}

/// Effective merged configuration.
#[derive(Clone, Debug, Default)]
pub struct Config {
    entries: BTreeMap<String, ConfigEntry>,
    ignored: Vec<IgnoredOverride>,
}

impl Config {
    pub(crate) fn insert(&mut self, key: String, entry: ConfigEntry) {
        self.entries.insert(key, entry);
    }

    pub(crate) fn push_ignored(&mut self, ignored: IgnoredOverride) {
        self.ignored.push(ignored);
    }

    /// Returns the effective entry for a dotted key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ConfigEntry> {
        self.entries.get(key)
    }

    /// Returns the effective entry for a key or a missing-key error.
    pub fn require(&self, key: &str) -> Result<&ConfigEntry, ConfigError> {
        self.entries
            .get(key)
            .ok_or_else(|| ConfigError::MissingKey {
                key: key.to_owned(),
            })
    }

    /// Iterates over effective entries in deterministic key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ConfigEntry)> {
        self.entries
            .iter()
            .map(|(key, entry)| (key.as_str(), entry))
    }

    /// Returns the number of effective keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether no effective keys are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns overrides rejected by security guards.
    #[must_use]
    pub fn ignored_overrides(&self) -> &[IgnoredOverride] {
        &self.ignored
    }

    /// Resolves the effective trust policy, defaulting when it is unset.
    pub fn trust_policy(&self) -> Result<TrustPolicy, ConfigError> {
        match self.get("security.trust-policy") {
            Some(entry) => {
                let value = entry
                    .value
                    .as_str()
                    .ok_or_else(|| ConfigError::InvalidValue {
                        key: "security.trust-policy".to_owned(),
                        reason: "expected a string".to_owned(),
                    })?;
                TrustPolicy::parse(value)
            }
            None => Ok(TrustPolicy::default()),
        }
    }

    /// Resolves the effective resource profile, defaulting when it is unset.
    pub fn resource_profile(&self) -> Result<ResourceProfile, ConfigError> {
        match self.get("build.resource-profile") {
            Some(entry) => {
                let value = entry
                    .value
                    .as_str()
                    .ok_or_else(|| ConfigError::InvalidValue {
                        key: "build.resource-profile".to_owned(),
                        reason: "expected a string".to_owned(),
                    })?;
                ResourceProfile::parse(value)
            }
            None => Ok(ResourceProfile::default()),
        }
    }

    /// Returns whether network access is disabled.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        self.get("net.offline")
            .and_then(|entry| entry.value.as_bool())
            .unwrap_or(false)
    }

    /// Returns whether lockfile mutation is forbidden.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.get("net.locked")
            .and_then(|entry| entry.value.as_bool())
            .unwrap_or(false)
    }
}

/// Validates a dotted configuration key.
pub fn validate_key(key: &str) -> Result<(), ConfigError> {
    if key.is_empty() {
        return Err(invalid_key(key, "the key cannot be empty"));
    }
    if key.len() > MAX_KEY_BYTES {
        return Err(invalid_key(
            key,
            "the dotted key is longer than the safety limit",
        ));
    }
    let segments: Vec<&str> = key.split('.').collect();
    if segments.len() > MAX_KEY_SEGMENTS {
        return Err(invalid_key(key, "the key has too many dotted segments"));
    }
    for segment in segments {
        if segment.is_empty() {
            return Err(invalid_key(key, "dotted segments cannot be empty"));
        }
        if !segment
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        {
            return Err(invalid_key(
                key,
                "segments may contain only ASCII letters, digits, `-`, and `_`",
            ));
        }
    }
    Ok(())
}

fn invalid_key(key: &str, reason: &'static str) -> ConfigError {
    ConfigError::InvalidKey {
        key: key.to_owned(),
        reason,
    }
}

/// Renders a TOML value in inline form.
///
/// Configuration output uses inline values so a single key can be printed
/// without inventing a temporary table section.
#[must_use]
pub fn render_toml_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => render_string(text),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => render_float(*number),
        toml::Value::Boolean(boolean) => boolean.to_string(),
        toml::Value::Datetime(datetime) => datetime.to_string(),
        toml::Value::Array(values) => {
            let rendered: Vec<String> = values.iter().map(render_toml_value).collect();
            format!("[{}]", rendered.join(", "))
        }
        toml::Value::Table(table) => {
            let rendered: Vec<String> = table
                .iter()
                .map(|(key, value)| format!("{} = {}", render_key(key), render_toml_value(value)))
                .collect();
            format!("{{ {} }}", rendered.join(", "))
        }
    }
}

fn render_string(text: &str) -> String {
    let mut rendered = String::with_capacity(text.len() + 2);
    rendered.push('"');
    for character in text.chars() {
        match character {
            '"' => rendered.push_str("\\\""),
            '\\' => rendered.push_str("\\\\"),
            '\u{0008}' => rendered.push_str("\\b"),
            '\t' => rendered.push_str("\\t"),
            '\n' => rendered.push_str("\\n"),
            '\u{000C}' => rendered.push_str("\\f"),
            '\r' => rendered.push_str("\\r"),
            character if character.is_control() => {
                rendered.push_str(&format!("\\u{:04X}", u32::from(character)));
            }
            character => rendered.push(character),
        }
    }
    rendered.push('"');
    rendered
}

fn render_float(number: f64) -> String {
    if number.is_nan() {
        return "nan".to_owned();
    }
    if number.is_infinite() {
        return if number.is_sign_negative() {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        };
    }
    let rendered = number.to_string();
    if rendered.contains('.') || rendered.contains('e') || rendered.contains('E') {
        rendered
    } else {
        format!("{rendered}.0")
    }
}

fn render_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        key.to_owned()
    } else {
        render_string(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_validated() {
        assert!(validate_key("build.linker").is_ok());
        assert!(validate_key("security.trust-policy").is_ok());
        assert!(validate_key("").is_err());
        assert!(validate_key("build..linker").is_err());
        assert!(validate_key("build.li nker").is_err());
        assert!(validate_key("build.linker.extra.more.than.eight.segments.here.now").is_err());
    }

    #[test]
    fn values_render_as_inline_toml() {
        assert_eq!(
            render_toml_value(&toml::Value::String("hello\nworld".to_owned())),
            "\"hello\\nworld\""
        );
        assert_eq!(render_toml_value(&toml::Value::Integer(7)), "7");
        assert_eq!(render_toml_value(&toml::Value::Float(1.0)), "1.0");
        assert_eq!(render_toml_value(&toml::Value::Boolean(true)), "true");
        assert_eq!(
            render_toml_value(&toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::String("two".to_owned()),
            ])),
            "[1, \"two\"]"
        );
    }

    #[test]
    fn trust_policies_order_by_strength() {
        assert!(TrustPolicy::Default.strength() < TrustPolicy::Trusted.strength());
        assert!(TrustPolicy::Trusted.strength() < TrustPolicy::Strict.strength());
        assert_eq!(
            TrustPolicy::parse("STRICT").expect("valid"),
            TrustPolicy::Strict
        );
        assert!(TrustPolicy::parse("sometimes").is_err());
    }
}
