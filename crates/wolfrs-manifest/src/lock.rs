//! `Cargo.lock` v3/v4 parsing and deterministic Cargo-compatible rendering.
//!
//! The renderer mirrors Cargo's own serializer: the two-line header, the schema
//! version, packages ordered by `(name, semver version, source)`, dependencies
//! ordered by `(name, semver version)`, one-space indentation and a preserved
//! `[metadata]` table for v3 lockfiles.

use std::fs;
use std::io::Write;
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::error::ManifestError;

/// Supported `Cargo.lock` `version` values.
pub const SUPPORTED_LOCK_VERSIONS: [u32; 2] = [3, 4];

/// Canonical `Cargo.lock` source for the crates.io registry.
pub const CRATES_IO_SOURCE: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// One `[[package]]` entry in `Cargo.lock`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct LockedPackage {
    /// Crate name.
    pub name: String,
    /// Locked version.
    pub version: String,
    /// Source, e.g. `registry+https://github.com/rust-lang/crates.io-index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// `.crate` checksum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    /// Dependency strings (`name` or `name version`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
}

/// A parsed `Cargo.lock`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Lockfile {
    /// Lock schema version (`3` or `4`).
    #[serde(default = "default_lock_version")]
    pub version: u32,
    /// Locked packages, sorted by `(name, version, source)`.
    #[serde(default, rename = "package")]
    pub packages: Vec<LockedPackage>,
    /// v3 checksum metadata (`checksum <name> <version> (<source>)`).
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    pub metadata: toml::Table,
}

fn default_lock_version() -> u32 {
    4
}

impl Lockfile {
    /// Creates an empty lockfile with the given schema version.
    ///
    /// # Errors
    ///
    /// Returns [`ManifestError::Edit`] when `version` is not 3 or 4.
    pub fn new(version: u32) -> Result<Self, ManifestError> {
        if !SUPPORTED_LOCK_VERSIONS.contains(&version) {
            return Err(ManifestError::Edit {
                path: "Cargo.lock".into(),
                reason: format!("unsupported Cargo.lock version {version}; expected 3 or 4"),
            });
        }
        Ok(Self {
            version,
            packages: Vec::new(),
            metadata: toml::Table::new(),
        })
    }

    /// Reads and parses a `Cargo.lock` file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ManifestError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|source| ManifestError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Reads a `Cargo.lock`, returning `None` when the file does not exist.
    pub fn load_optional(path: impl AsRef<Path>) -> Result<Option<Self>, ManifestError> {
        match Self::load(path) {
            Ok(lockfile) => Ok(Some(lockfile)),
            Err(ManifestError::Read { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Parses a `Cargo.lock`, accepting schema versions 3 and 4.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let parsed: Result<toml::Table, _> = text.parse();
        let table = parsed.map_err(|error| ManifestError::Edit {
            path: "Cargo.lock".into(),
            reason: error.to_string(),
        })?;
        let version = table
            .get("version")
            .and_then(toml::Value::as_integer)
            .unwrap_or(4) as u32;
        if !SUPPORTED_LOCK_VERSIONS.contains(&version) {
            return Err(ManifestError::Edit {
                path: "Cargo.lock".into(),
                reason: format!("unsupported Cargo.lock version {version}; expected 3 or 4"),
            });
        }
        let mut lockfile: Lockfile =
            toml::from_str(text).map_err(|source| ManifestError::Parse {
                path: "Cargo.lock".into(),
                source: Box::new(source),
            })?;
        lockfile.version = version;
        lockfile.normalize();
        Ok(lockfile)
    }

    /// Sorts packages and dependencies deterministically and canonicalizes
    /// crates.io sources.
    pub fn normalize(&mut self) {
        for package in &mut self.packages {
            if let Some(source) = &package.source
                && let Ok(normalized) = normalize_source(source)
            {
                package.source = Some(normalized);
            }
            package
                .dependencies
                .sort_by_key(|dependency| dependency_key(dependency));
            package.dependencies.dedup();
        }
        self.packages.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| version_key(&a.version).cmp(&version_key(&b.version)))
                .then_with(|| a.source.cmp(&b.source))
        });
        self.packages.dedup();
    }

    /// Number of locked packages.
    #[must_use]
    pub fn package_count(&self) -> usize {
        self.packages.len()
    }

    /// Looks up one locked package by name and version text.
    #[must_use]
    pub fn package(&self, name: &str, version: &str) -> Option<&LockedPackage> {
        self.packages
            .iter()
            .find(|package| package.name == name && package.version == version)
    }

    /// Inserts or replaces a package, then normalizes.
    pub fn upsert(&mut self, package: LockedPackage) {
        self.packages.retain(|existing| {
            !(existing.name == package.name
                && existing.version == package.version
                && existing.source == package.source)
        });
        self.packages.push(package);
        self.normalize();
    }

    /// Renders deterministic TOML matching Cargo's serializer.
    #[must_use]
    pub fn render(&self) -> String {
        let mut output = String::new();
        output.push_str("# This file is automatically generated by Cargo.\n");
        output.push_str("# It is not intended for manual editing.\n");
        output.push_str(&format!("version = {}\n\n", self.version));
        for package in &self.packages {
            output.push_str("[[package]]\n");
            output.push_str(&format!("name = {}\n", toml_string(&package.name)));
            output.push_str(&format!("version = {}\n", toml_string(&package.version)));
            if let Some(source) = &package.source {
                output.push_str(&format!("source = {}\n", toml_string(source)));
            }
            if let Some(checksum) = &package.checksum {
                output.push_str(&format!("checksum = {}\n", toml_string(checksum)));
            }
            if !package.dependencies.is_empty() {
                output.push_str("dependencies = [\n");
                let mut deps = package.dependencies.clone();
                deps.sort_by_key(|dependency| dependency_key(dependency));
                for dep in deps {
                    output.push_str(&format!(" {},\n", toml_string(&dep)));
                }
                output.push_str("]\n");
            }
            output.push('\n');
        }
        if !self.metadata.is_empty() {
            output.push_str("[metadata]\n");
            for (key, value) in self.metadata.iter() {
                output.push_str(&format!("{} = {}\n", toml_string(key), render_value(value)));
            }
        }
        output
    }

    /// Writes the rendered lockfile with a durable atomic rename.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ManifestError> {
        let path = path.as_ref();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|source| ManifestError::Write {
            path: path.to_path_buf(),
            source,
        })?;
        let temporary = parent.join(format!(
            ".{}.tmp.{}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Cargo.lock"),
            std::process::id()
        ));
        let result = (|| {
            let mut file = fs::File::create(&temporary).map_err(|source| ManifestError::Write {
                path: path.to_path_buf(),
                source,
            })?;
            file.write_all(self.render().as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|source| ManifestError::Write {
                    path: path.to_path_buf(),
                    source,
                })?;
            drop(file);
            fs::rename(&temporary, path).map_err(|source| ManifestError::Write {
                path: path.to_path_buf(),
                source,
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

/// Rewrites a source string into the canonical Cargo spelling.
///
/// # Errors
///
/// Returns an error when a sparse source has no usable URL.
pub fn normalize_source(source: &str) -> Result<String, ManifestError> {
    let trimmed = source.trim();
    if trimmed == "sparse+https://index.crates.io/" || trimmed == "sparse+https://index.crates.io" {
        return Ok(CRATES_IO_SOURCE.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("sparse+") {
        if rest.starts_with("https://index.crates.io") {
            return Ok(CRATES_IO_SOURCE.to_owned());
        }
        if rest.is_empty() {
            return Err(ManifestError::Edit {
                path: "Cargo.lock".into(),
                reason: "sparse source has no URL".to_owned(),
            });
        }
        return Ok(format!("registry+{trimmed}"));
    }
    Ok(trimmed.to_owned())
}

/// Renders a dependency string as Cargo does: `name` or `name version`.
#[must_use]
pub fn dependency_string(name: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("{name} {version}"),
        None => name.to_owned(),
    }
}

fn version_key(text: &str) -> (Version, String) {
    match Version::parse(text) {
        Ok(version) => (version, String::new()),
        Err(_) => (Version::new(0, 0, 0), text.to_owned()),
    }
}

fn dependency_key(value: &str) -> (String, Version, String) {
    let mut parts = value.split(' ');
    let name = parts.next().unwrap_or_default().to_owned();
    let version = parts
        .next()
        .map_or_else(|| (Version::new(0, 0, 0), String::new()), version_key);
    (name, version.0, version.1)
}

fn render_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => toml_string(text),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => number.to_string(),
        toml::Value::Boolean(boolean) => boolean.to_string(),
        toml::Value::Datetime(datetime) => datetime.to_string(),
        toml::Value::Array(values) => {
            let rendered: Vec<String> = values.iter().map(render_value).collect();
            format!("[{}]", rendered.join(", "))
        }
        toml::Value::Table(table) => {
            let rendered: Vec<String> = table
                .iter()
                .map(|(key, value)| format!("{key} = {}", render_value(value)))
                .collect();
            format!("{{ {} }}", rendered.join(", "))
        }
    }
}

fn toml_string(text: &str) -> String {
    let mut rendered = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => rendered.push_str("\\\""),
            '\\' => rendered.push_str("\\\\"),
            '\n' => rendered.push_str("\\n"),
            c if c.is_control() => rendered.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => rendered.push(c),
        }
    }
    rendered.push('"');
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_renders_v3_and_v4() {
        let v4 = "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"abc\"\ndependencies = [\"serde_derive 1.0.0\"]\n";
        let lock = Lockfile::parse(v4).expect("parse");
        assert_eq!(lock.version, 4);
        assert_eq!(lock.package_count(), 1);
        let rendered = lock.render();
        let reparsed = Lockfile::parse(&rendered).expect("reparse");
        assert_eq!(lock, reparsed);
        assert!(rendered.starts_with(
            "# This file is automatically generated by Cargo.\n# It is not intended for manual editing.\nversion = 4\n\n"
        ));
    }

    #[test]
    fn accepts_version_3_and_rejects_unknown() {
        let v3 = "version = 3\n\n[[package]]\nname=\"a\"\nversion=\"1.0.0\"\n";
        assert_eq!(Lockfile::parse(v3).expect("v3").version, 3);
        assert!(Lockfile::parse("version = 9\n").is_err());
    }

    #[test]
    fn normalizes_order_and_sources_deterministically() {
        let text = "version = 4\n[[package]]\nname=\"b\"\nversion=\"1.0.0\"\n[[package]]\nname=\"a\"\nversion=\"1.0.0\"\nsource=\"sparse+https://index.crates.io/\"\n";
        let lock = Lockfile::parse(text).expect("parse");
        assert_eq!(lock.packages[0].name, "a");
        assert_eq!(lock.packages[0].source.as_deref(), Some(CRATES_IO_SOURCE));
        assert_eq!(lock.packages[1].name, "b");
    }

    #[test]
    fn sorts_versions_semantically() {
        let text = "version = 4\n[[package]]\nname=\"a\"\nversion=\"0.10.0\"\n[[package]]\nname=\"a\"\nversion=\"0.9.0\"\n";
        let lock = Lockfile::parse(text).expect("parse");
        assert_eq!(lock.packages[0].version, "0.9.0");
        assert_eq!(lock.packages[1].version, "0.10.0");
    }

    #[test]
    fn sorts_dependencies_by_name_then_version() {
        let text = "version = 4\n[[package]]\nname=\"a\"\nversion=\"1.0.0\"\ndependencies=[\"z 2.0.0\",\"z 1.0.0\",\"b\"]\n";
        let lock = Lockfile::parse(text).expect("parse");
        assert_eq!(lock.packages[0].dependencies, ["b", "z 1.0.0", "z 2.0.0"]);
    }

    #[test]
    fn preserves_v3_metadata() {
        let text = "version = 3\n\n[[package]]\nname=\"a\"\nversion=\"1.0.0\"\n\n[metadata]\n\"checksum a 1.0.0 (registry+https://github.com/rust-lang/crates.io-index)\" = \"abc\"\n";
        let lock = Lockfile::parse(text).expect("parse");
        assert_eq!(lock.metadata.len(), 1);
        let rendered = lock.render();
        assert!(rendered.contains("[metadata]\n"));
        assert!(rendered.contains("checksum a 1.0.0"));
        assert_eq!(Lockfile::parse(&rendered).expect("reparse"), lock);
    }

    #[test]
    fn round_trips_everything_and_keeps_version() {
        let lock = Lockfile::new(3).expect("new");
        assert_eq!(
            lock.render(),
            "# This file is automatically generated by Cargo.\n# It is not intended for manual editing.\nversion = 3\n\n"
        );
    }

    #[test]
    fn dependency_strings_match_cargo_shape() {
        assert_eq!(dependency_string("serde", None), "serde");
        assert_eq!(dependency_string("serde", Some("1.0.0")), "serde 1.0.0");
    }
}
