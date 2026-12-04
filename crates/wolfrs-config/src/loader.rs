//! Configuration discovery and precedence merging.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::ConfigError;
use crate::model::{
    Config, ConfigEntry, ConfigOrigin, IgnoredOverride, ResourceProfile, TrustPolicy, validate_key,
};

/// One explicit command-line configuration override.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigOverride {
    /// Dotted configuration key.
    pub key: String,
    /// Parsed TOML value.
    pub value: toml::Value,
}

/// Builder that discovers configuration layers and produces a [`Config`].
#[derive(Clone, Debug)]
pub struct ConfigLoader {
    cwd: PathBuf,
    workspace_root: Option<PathBuf>,
    environment: BTreeMap<String, String>,
    overrides: Vec<ConfigOverride>,
    wolfrs_home: Option<PathBuf>,
    cargo_home: Option<PathBuf>,
}

impl ConfigLoader {
    /// Creates a deterministic loader with no environment variables or user
    /// configuration directories. Tests and embedded callers use this form.
    #[must_use]
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            workspace_root: None,
            environment: BTreeMap::new(),
            overrides: Vec::new(),
            wolfrs_home: None,
            cargo_home: None,
        }
    }

    /// Creates a loader populated from the current process environment.
    #[must_use]
    pub fn from_process(cwd: impl Into<PathBuf>) -> Self {
        let environment = process_environment();
        let wolfrs_home = std::env::var_os("WOLFRS_HOME")
            .map(PathBuf::from)
            .or_else(|| home_directory().map(|home| home.join(".wolfrs")));
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| home_directory().map(|home| home.join(".cargo")));
        Self {
            cwd: cwd.into(),
            workspace_root: None,
            environment,
            overrides: Vec::new(),
            wolfrs_home,
            cargo_home,
        }
    }

    /// Stops upward project discovery at the workspace root, inclusive.
    #[must_use]
    pub fn with_workspace_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.workspace_root = Some(root.into());
        self
    }

    /// Replaces the environment map used for `WOLFRS_*` and `CARGO_*` layers.
    #[must_use]
    pub fn with_environment(mut self, environment: BTreeMap<String, String>) -> Self {
        self.environment = environment;
        self
    }

    /// Adds one environment variable to the layer.
    #[must_use]
    pub fn with_env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.environment.insert(name.into(), value.into());
        self
    }

    /// Sets the user-global WOLFRS configuration directory.
    #[must_use]
    pub fn with_wolfrs_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.wolfrs_home = Some(home.into());
        self
    }

    /// Sets the user-global Cargo configuration directory.
    #[must_use]
    pub fn with_cargo_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.cargo_home = Some(home.into());
        self
    }

    /// Adds a `--config KEY=VALUE` style override.
    pub fn with_override(
        mut self,
        key: impl Into<String>,
        raw_value: &str,
    ) -> Result<Self, ConfigError> {
        let key = key.into();
        validate_key(&key)?;
        self.overrides.push(ConfigOverride {
            key,
            value: parse_value(raw_value),
        });
        Ok(self)
    }

    /// Adds an already-parsed command-line override.
    pub fn with_value(
        mut self,
        key: impl Into<String>,
        value: toml::Value,
    ) -> Result<Self, ConfigError> {
        let key = key.into();
        validate_key(&key)?;
        self.overrides.push(ConfigOverride { key, value });
        Ok(self)
    }

    /// Adds the command-line trust-policy override.
    pub fn with_trust_policy(mut self, policy: TrustPolicy) -> Result<Self, ConfigError> {
        self = self.with_value(
            "security.trust-policy",
            toml::Value::String(policy.as_str().to_owned()),
        )?;
        Ok(self)
    }

    /// Adds the command-line resource-profile override.
    pub fn with_resource_profile(mut self, profile: ResourceProfile) -> Result<Self, ConfigError> {
        self = self.with_value(
            "build.resource-profile",
            toml::Value::String(profile.as_str().to_owned()),
        )?;
        Ok(self)
    }

    /// Adds a boolean command-line override such as `net.offline`.
    pub fn with_flag(mut self, key: impl Into<String>, enabled: bool) -> Result<Self, ConfigError> {
        self = self.with_value(key, toml::Value::Boolean(enabled))?;
        Ok(self)
    }

    /// Loads and merges every configuration layer.
    pub fn load(self) -> Result<Config, ConfigError> {
        let cwd = absolute(&self.cwd);
        let workspace_root = self.workspace_root.as_deref().map(absolute);
        let mut config = Config::default();
        let mut applied_files = BTreeSet::new();

        apply_table(
            &mut config,
            &defaults_table(),
            &ConfigOrigin::Default,
            false,
        );

        if let Some(cargo_home) = &self.cargo_home {
            let path = cargo_home.join("config.toml");
            apply_file(
                &mut config,
                &path,
                ConfigOrigin::UserConfig { path: path.clone() },
                None,
                &mut applied_files,
            )?;
        }
        if let Some(wolfrs_home) = &self.wolfrs_home {
            let path = wolfrs_home.join("config.toml");
            apply_file(
                &mut config,
                &path,
                ConfigOrigin::UserConfig { path: path.clone() },
                None,
                &mut applied_files,
            )?;
        }

        let protected_trust = config
            .get("security.trust-policy")
            .filter(|entry| entry.origin.is_user_config())
            .cloned();

        for directory in project_directories(&cwd, workspace_root.as_deref()) {
            for relative in [".cargo/config.toml", ".wolfrs/config.toml"] {
                let path = directory.join(relative);
                let origin = ConfigOrigin::ProjectConfig { path: path.clone() };
                apply_file(
                    &mut config,
                    &path,
                    origin,
                    protected_trust.as_ref(),
                    &mut applied_files,
                )?;
            }
        }

        for (variable, raw_value) in &self.environment {
            let Some(key) = environment_key(variable) else {
                continue;
            };
            apply_entry(
                &mut config,
                key,
                parse_value(raw_value),
                &ConfigOrigin::Environment {
                    variable: variable.clone(),
                },
                false,
            );
        }

        for overridden in self.overrides {
            apply_entry(
                &mut config,
                overridden.key,
                overridden.value,
                &ConfigOrigin::CommandLine,
                false,
            );
        }

        Ok(config)
    }
}

fn apply_file(
    config: &mut Config,
    path: &Path,
    origin: ConfigOrigin,
    protected_trust: Option<&ConfigEntry>,
    applied_files: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    let identity = absolute(path);
    if !applied_files.insert(identity) {
        return Ok(());
    }
    let Some(table) = read_table(path)? else {
        return Ok(());
    };
    apply_table(config, &table, &origin, true);
    if let Some(protected) = protected_trust {
        guard_project_trust(config, protected, &origin);
    }
    Ok(())
}

fn read_table(path: &Path) -> Result<Option<toml::Table>, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.trim().is_empty() {
        return Ok(Some(toml::Table::new()));
    }
    toml::from_str::<toml::Table>(text)
        .map(Some)
        .map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
}

fn apply_table(
    config: &mut Config,
    table: &toml::Table,
    origin: &ConfigOrigin,
    merge_arrays: bool,
) {
    let mut flattened = Vec::new();
    flatten_table("", table, &mut flattened);
    for (key, value) in flattened {
        apply_entry(config, key, value, origin, merge_arrays);
    }
}

fn apply_entry(
    config: &mut Config,
    key: String,
    value: toml::Value,
    origin: &ConfigOrigin,
    merge_arrays: bool,
) {
    let merged = if merge_arrays {
        config
            .get(&key)
            .and_then(|existing| match (&existing.value, &value) {
                (toml::Value::Array(existing), toml::Value::Array(incoming)) => {
                    let mut combined = existing.clone();
                    combined.extend(incoming.iter().cloned());
                    Some(toml::Value::Array(combined))
                }
                _ => None,
            })
    } else {
        None
    };

    config.insert(
        key,
        ConfigEntry {
            value: merged.unwrap_or(value),
            origin: origin.clone(),
        },
    );
}

fn guard_project_trust(config: &mut Config, protected: &ConfigEntry, origin: &ConfigOrigin) {
    let Some(entry) = config.get("security.trust-policy").cloned() else {
        return;
    };
    let (Some(protected_value), Some(project_value)) =
        (protected.value.as_str(), entry.value.as_str())
    else {
        return;
    };
    let (Ok(protected_policy), Ok(project_policy)) = (
        TrustPolicy::parse(protected_value),
        TrustPolicy::parse(project_value),
    ) else {
        return;
    };
    if project_policy.strength() < protected_policy.strength() {
        config.insert("security.trust-policy".to_owned(), protected.clone());
        config.push_ignored(IgnoredOverride {
            key: "security.trust-policy".to_owned(),
            value: entry.value,
            origin: origin.clone(),
            reason: "project configuration cannot weaken a user-configured trust policy",
        });
    }
}

fn flatten_table(prefix: &str, table: &toml::Table, output: &mut Vec<(String, toml::Value)>) {
    for (key, value) in table {
        let full_key = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(nested) if !nested.is_empty() => {
                flatten_table(&full_key, nested, output);
            }
            toml::Value::Table(_) => {}
            value => output.push((full_key, value.clone())),
        }
    }
}

fn defaults_table() -> toml::Table {
    let mut build = toml::Table::new();
    build.insert("linker".to_owned(), toml::Value::String("auto".to_owned()));
    build.insert(
        "resource-profile".to_owned(),
        toml::Value::String(ResourceProfile::default().as_str().to_owned()),
    );

    let mut security = toml::Table::new();
    security.insert(
        "trust-policy".to_owned(),
        toml::Value::String(TrustPolicy::default().as_str().to_owned()),
    );

    let mut registry = toml::Table::new();
    registry.insert(
        "default".to_owned(),
        toml::Value::String("crates-io".to_owned()),
    );

    let mut net = toml::Table::new();
    net.insert("offline".to_owned(), toml::Value::Boolean(false));
    net.insert("locked".to_owned(), toml::Value::Boolean(false));

    let mut table = toml::Table::new();
    table.insert("build".to_owned(), toml::Value::Table(build));
    table.insert("security".to_owned(), toml::Value::Table(security));
    table.insert("registry".to_owned(), toml::Value::Table(registry));
    table.insert("net".to_owned(), toml::Value::Table(net));
    table
}

fn project_directories(cwd: &Path, workspace_root: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let mut current = Some(cwd.to_path_buf());
    while let Some(directory) = current {
        directories.push(directory.clone());
        if workspace_root == Some(directory.as_path()) {
            break;
        }
        current = directory.parent().map(Path::to_path_buf);
    }
    directories.reverse();
    directories
}

fn environment_key(variable: &str) -> Option<String> {
    let uppercase = variable.to_ascii_uppercase();
    let remainder = uppercase
        .strip_prefix("WOLFRS_")
        .or_else(|| uppercase.strip_prefix("CARGO_"))?;
    let mut parts = remainder.split('_').filter(|part| !part.is_empty());
    let section = parts.next()?.to_ascii_lowercase();
    let key_parts: Vec<&str> = parts.collect();
    if key_parts.is_empty() {
        return None;
    }
    Some(format!(
        "{section}.{}",
        key_parts.join("-").to_ascii_lowercase()
    ))
}

/// Parses a command-line value as TOML, falling back to a plain string.
///
/// The fallback keeps `wolfrs config set build.linker lld` convenient while
/// still allowing booleans, integers, arrays, and quoted strings.
#[must_use]
pub fn parse_value(raw_value: &str) -> toml::Value {
    let document = format!("value = {raw_value}");
    match toml::from_str::<toml::Table>(&document) {
        Ok(mut table) => table
            .remove("value")
            .unwrap_or_else(|| toml::Value::String(raw_value.to_owned())),
        Err(_) => toml::Value::String(raw_value.to_owned()),
    }
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    }
}

fn process_environment() -> BTreeMap<String, String> {
    let mut environment = BTreeMap::new();
    for (name, value) in std::env::vars_os() {
        let Ok(name) = name.into_string() else {
            continue;
        };
        let uppercase = name.to_ascii_uppercase();
        if !uppercase.starts_with("WOLFRS_") && !uppercase.starts_with("CARGO_") {
            continue;
        }
        let Ok(value) = value.into_string() else {
            continue;
        };
        environment.insert(name, value);
    }
    environment
}

fn home_directory() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Renders a value as it appears in a configuration file.
///
/// This re-export keeps rendering close to the configuration model while the
/// CLI remains responsible for deciding which stream receives the text.
pub use crate::model::render_toml_value as render_value;

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create config directory");
        }
        fs::write(path, contents).expect("write config file");
    }

    fn temp_root() -> tempfile::TempDir {
        tempfile::tempdir().expect("temporary directory")
    }

    fn loader(root: &Path, cwd: &Path) -> ConfigLoader {
        ConfigLoader::new(cwd).with_workspace_root(root)
    }

    #[test]
    fn precedence_matrix_covers_all_layers() {
        let temp = temp_root();
        let root = temp.path().join("workspace");
        let child = root.join("crates/member");
        fs::create_dir_all(&child).expect("create child");

        let cargo_home = temp.path().join("cargo-home");
        let wolfrs_home = temp.path().join("wolfrs-home");

        write_file(
            &cargo_home.join("config.toml"),
            "[build]\nlinker = \"cargo-home\"\nresource-profile = \"low-resource\"\n",
        );
        write_file(
            &wolfrs_home.join("config.toml"),
            "[build]\nlinker = \"wolfrs-home\"\n",
        );
        write_file(
            &root.join(".cargo/config.toml"),
            "[build]\nlinker = \"root-cargo\"\n",
        );
        write_file(
            &root.join(".wolfrs/config.toml"),
            "[build]\nlinker = \"root-wolfrs\"\n",
        );
        write_file(
            &child.join(".cargo/config.toml"),
            "[build]\nlinker = \"child-cargo\"\n",
        );
        write_file(
            &child.join(".wolfrs/config.toml"),
            "[build]\nlinker = \"child-wolfrs\"\n",
        );

        let config = loader(&root, &child)
            .with_cargo_home(&cargo_home)
            .with_wolfrs_home(&wolfrs_home)
            .with_env("WOLFRS_BUILD_LINKER", "environment")
            .load()
            .expect("load config");
        assert_eq!(
            config.get("build.linker").expect("linker").value.as_str(),
            Some("environment")
        );

        let config = loader(&root, &child)
            .with_cargo_home(&cargo_home)
            .with_wolfrs_home(&wolfrs_home)
            .with_override("build.linker", "command-line")
            .expect("valid override")
            .load()
            .expect("load config");
        assert_eq!(
            config.get("build.linker").expect("linker").value.as_str(),
            Some("command-line")
        );
        assert_eq!(
            config.resource_profile().expect("profile"),
            ResourceProfile::LowResource
        );
    }

    #[test]
    fn project_files_override_user_files_but_arrays_append() {
        let temp = temp_root();
        let root = temp.path().join("workspace");
        let cargo_home = temp.path().join("cargo-home");
        fs::create_dir_all(&root).expect("create root");

        write_file(
            &cargo_home.join("config.toml"),
            "[build]\nrustflags = [\"--deny\", \"warnings\"]\n",
        );
        write_file(
            &root.join(".wolfrs/config.toml"),
            "[build]\nrustflags = [\"--cfg\", \"test\"]\n",
        );

        let config = loader(&root, &root)
            .with_cargo_home(&cargo_home)
            .load()
            .expect("load config");
        let flags = config
            .get("build.rustflags")
            .expect("rustflags")
            .value
            .as_array()
            .expect("array");
        assert_eq!(flags.len(), 4);
        assert_eq!(flags[0].as_str(), Some("--deny"));
        assert_eq!(flags[3].as_str(), Some("test"));
    }

    #[test]
    fn project_config_cannot_weaken_user_trust_policy() {
        let temp = temp_root();
        let root = temp.path().join("workspace");
        let wolfrs_home = temp.path().join("wolfrs-home");
        fs::create_dir_all(&root).expect("create root");

        write_file(
            &wolfrs_home.join("config.toml"),
            "[security]\ntrust-policy = \"strict\"\n",
        );
        write_file(
            &root.join(".wolfrs/config.toml"),
            "[security]\ntrust-policy = \"default\"\n",
        );

        let config = loader(&root, &root)
            .with_wolfrs_home(&wolfrs_home)
            .load()
            .expect("load config");
        assert_eq!(config.trust_policy().expect("policy"), TrustPolicy::Strict);
        assert_eq!(config.ignored_overrides().len(), 1);
    }

    #[test]
    fn command_line_can_intentionally_downgrade_a_trust_policy() {
        let temp = temp_root();
        let root = temp.path().join("workspace");
        let wolfrs_home = temp.path().join("wolfrs-home");
        fs::create_dir_all(&root).expect("create root");
        write_file(
            &wolfrs_home.join("config.toml"),
            "[security]\ntrust-policy = \"strict\"\n",
        );

        let config = loader(&root, &root)
            .with_wolfrs_home(&wolfrs_home)
            .with_trust_policy(TrustPolicy::Default)
            .expect("override")
            .load()
            .expect("load config");
        assert_eq!(config.trust_policy().expect("policy"), TrustPolicy::Default);
        assert_eq!(
            config.get("security.trust-policy").expect("entry").origin,
            ConfigOrigin::CommandLine
        );
    }

    #[test]
    fn environment_names_map_to_dotted_keys() {
        assert_eq!(
            environment_key("WOLFRS_BUILD_RESOURCE_PROFILE").as_deref(),
            Some("build.resource-profile")
        );
        assert_eq!(
            environment_key("CARGO_NET_OFFLINE").as_deref(),
            Some("net.offline")
        );
        assert_eq!(environment_key("WOLFRS_HOME"), None);
        assert_eq!(environment_key("PATH"), None);
    }

    #[test]
    fn values_parse_as_toml_with_string_fallback() {
        assert_eq!(parse_value("true"), toml::Value::Boolean(true));
        assert_eq!(parse_value("42"), toml::Value::Integer(42));
        assert_eq!(
            parse_value("\"hello\""),
            toml::Value::String("hello".to_owned())
        );
        assert_eq!(
            parse_value("hello world"),
            toml::Value::String("hello world".to_owned())
        );
        assert_eq!(
            parse_value("[1, 2]"),
            toml::Value::Array(vec![toml::Value::Integer(1), toml::Value::Integer(2)])
        );
    }

    #[test]
    fn invalid_config_files_report_their_path() {
        let temp = temp_root();
        let root = temp.path().join("workspace");
        fs::create_dir_all(&root).expect("create root");
        write_file(&root.join(".wolfrs/config.toml"), "[build\nlinker = true\n");

        let error = loader(&root, &root).load().expect_err("invalid toml");
        assert!(matches!(error, ConfigError::Parse { .. }));
    }

    #[test]
    fn missing_keys_are_reported() {
        let temp = temp_root();
        let config = loader(temp.path(), temp.path()).load().expect("load");
        let error = config.require("build.missing").expect_err("missing");
        assert!(matches!(error, ConfigError::MissingKey { .. }));
        assert_eq!(error.code(), crate::error::MISSING_KEY);
    }

    #[test]
    fn render_value_is_available_from_loader() {
        assert_eq!(render_value(&toml::Value::String("x".to_owned())), "\"x\"");
    }

    #[test]
    fn keys_and_flags_are_validated() {
        let temp = temp_root();
        let loader = ConfigLoader::new(temp.path());
        assert!(loader.clone().with_override("", "x").is_err());
        assert!(
            loader
                .clone()
                .with_flag("net.offline", true)
                .expect("flag")
                .load()
                .expect("load")
                .is_offline()
        );
    }
}
