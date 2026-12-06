//! Offline source-replacement configuration generation.
//!
//! Cargo is pointed at the hydrated vendor tree through a generated config
//! file passed with `--config`. The file replaces crates.io and every registry
//! source present in the generated lockfile, so Cargo never consults a remote
//! index or downloads a `.crate` during a WOLFRS build.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::error::BuildError;

/// Name of the vendor directory source in the generated configuration.
pub const VENDOR_SOURCE_NAME: &str = "wolfrs-store";

/// Canonical crates.io source id used in `Cargo.lock`.
const CRATES_IO_SOURCE: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// A generated offline source-replacement configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReplacement {
    vendor_dir: PathBuf,
}

impl SourceReplacement {
    /// Creates a replacement configuration for `vendor_dir`.
    #[must_use]
    pub fn new(vendor_dir: impl Into<PathBuf>) -> Self {
        Self {
            vendor_dir: vendor_dir.into(),
        }
    }

    /// The vendor directory Cargo reads packages from.
    #[must_use]
    pub fn vendor_dir(&self) -> &Path {
        &self.vendor_dir
    }

    /// Renders the configuration, replacing crates.io and each supplied source.
    ///
    /// `replaced_sources` are `Cargo.lock` source ids such as
    /// `registry+https://github.com/rust-lang/crates.io-index`; duplicates and
    /// the canonical crates.io id are folded into `[source.crates-io]` so Cargo
    /// never sees the same source defined twice.
    #[must_use]
    pub fn render_with_sources(&self, replaced_sources: &[String]) -> String {
        let mut sources: BTreeSet<&str> = BTreeSet::new();
        for source in replaced_sources {
            let source = source.trim();
            if !source.is_empty() && source != CRATES_IO_SOURCE {
                sources.insert(source);
            }
        }

        let mut text = String::new();
        text.push_str("[source.crates-io]\n");
        text.push_str(&format!("replace-with = {VENDOR_SOURCE_NAME:?}\n"));
        for source in sources {
            text.push('\n');
            text.push_str(&format!("[source.{}]\n", toml_string(source)));
            // A source id that is not the built-in `crates-io` entry must also
            // be defined before it can be replaced.
            if let Some(registry) = source.strip_prefix("registry+") {
                text.push_str(&format!("registry = {}\n", toml_string(registry)));
            }
            text.push_str(&format!("replace-with = {VENDOR_SOURCE_NAME:?}\n"));
        }
        text.push('\n');
        text.push_str(&format!("[source.{VENDOR_SOURCE_NAME}]\n"));
        text.push_str(&format!(
            "directory = {}\n",
            toml_string(&self.vendor_dir.to_string_lossy())
        ));
        text.push('\n');
        text.push_str("[net]\noffline = true\n");
        text
    }

    /// Renders a crates.io-only configuration.
    #[must_use]
    pub fn render(&self) -> String {
        self.render_with_sources(&[])
    }

    /// Writes the configuration, creating parent directories as needed.
    pub fn write(&self, path: &Path, replaced_sources: &[String]) -> Result<(), BuildError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| BuildError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        std::fs::write(path, self.render_with_sources(replaced_sources)).map_err(|source| {
            BuildError::Io {
                path: path.to_path_buf(),
                source,
            }
        })
    }
}

fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn renders_deterministic_source_replacement() {
        let replacement = SourceReplacement::new(std::path::PathBuf::from("/store/vendor"));
        let text = replacement.render_with_sources(&[
            CRATES_IO_SOURCE.to_owned(),
            "registry+http://127.0.0.1:9000/".to_owned(),
            "registry+http://127.0.0.1:9000/".to_owned(),
        ]);
        assert!(text.contains("[source.crates-io]\nreplace-with = \"wolfrs-store\""));
        assert!(text.contains(
            "[source.\"registry+http://127.0.0.1:9000/\"]\nregistry = \"http://127.0.0.1:9000/\"\nreplace-with = \"wolfrs-store\""
        ));
        assert_eq!(
            text.matches("[source.\"registry+http://127.0.0.1:9000/\"]")
                .count(),
            1
        );
        assert!(text.contains("directory = \"/store/vendor\""));
        assert!(text.contains("[net]\noffline = true"));
    }

    #[test]
    fn rendered_config_parses_as_toml() {
        let text = SourceReplacement::new(std::path::PathBuf::from("C:\\vendor dir")).render();
        let parsed: toml::Table = toml::from_str(&text).expect("valid TOML");
        assert_eq!(
            parsed["source"]["wolfrs-store"]["directory"].as_str(),
            Some("C:\\vendor dir")
        );
        assert_eq!(parsed["net"]["offline"].as_bool(), Some(true));
    }

    #[test]
    fn writes_the_configuration_and_creates_parents() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("nested").join("config.toml");
        SourceReplacement::new(directory.path().join("vendor"))
            .write(&path, &[])
            .expect("write config");
        let text = std::fs::read_to_string(&path).expect("read config");
        assert!(text.contains("wolfrs-store"));
    }
}
