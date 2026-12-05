//! Lossless `toml_edit` mutations for `Cargo.toml`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value};
use wolfrs_core::PackageName;

use crate::error::ManifestError;
use crate::model::Dependency;
use crate::parse::MAX_MANIFEST_BYTES;

/// Top-level dependency table addressed by [`ManifestEditor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyTable {
    /// `[dependencies]`.
    Dependencies,
    /// `[dev-dependencies]`.
    DevDependencies,
    /// `[build-dependencies]`.
    BuildDependencies,
}

impl DependencyTable {
    /// Returns the TOML table name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dependencies => "dependencies",
            Self::DevDependencies => "dev-dependencies",
            Self::BuildDependencies => "build-dependencies",
        }
    }
}

/// Comment-preserving editor for a `Cargo.toml` document.
#[derive(Clone, Debug)]
pub struct ManifestEditor {
    path: Option<PathBuf>,
    document: DocumentMut,
}

impl std::fmt::Display for ManifestEditor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.document.to_string())
    }
}

impl ManifestEditor {
    /// Parses manifest text for editing.
    pub fn parse_str(source: &str, label: impl Into<PathBuf>) -> Result<Self, ManifestError> {
        let label = label.into();
        if source.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                path: label,
                size: source.len() as u64,
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let parsed: Result<DocumentMut, _> =
            source.strip_prefix('\u{feff}').unwrap_or(source).parse();
        let document = parsed.map_err(|error| ManifestError::Edit {
            path: label,
            reason: error.to_string(),
        })?;
        Ok(Self {
            path: None,
            document,
        })
    }

    /// Opens a manifest for editing.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ManifestError> {
        let path = path.as_ref();
        let metadata = fs::metadata(path).map_err(|source| ManifestError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        if metadata.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                path: path.to_path_buf(),
                size: metadata.len(),
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let source = fs::read_to_string(path).map_err(|source| ManifestError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut editor = Self::parse_str(&source, path)?;
        editor.path = Some(path.to_path_buf());
        Ok(editor)
    }

    /// Returns the underlying `toml_edit` document.
    #[must_use]
    pub fn document(&self) -> &DocumentMut {
        &self.document
    }

    /// Returns the current document text.
    #[must_use]
    pub fn render(&self) -> String {
        self.document.to_string()
    }

    /// Sets a dotted key under `[package]`.
    pub fn set_package_field(
        &mut self,
        key: &str,
        value: &toml::Value,
    ) -> Result<(), ManifestError> {
        let label = self.label();
        let item = item_from_toml(value, &label)?;
        let package = self
            .document
            .as_table_mut()
            .entry("package")
            .or_insert(Item::Table(Table::new()));
        let package = package.as_table_mut().ok_or_else(|| ManifestError::Edit {
            path: label.clone(),
            reason: "`package` is not a table".to_owned(),
        })?;
        insert_preserving_decor(package, key, item);
        Ok(())
    }

    /// Adds or replaces a dependency while preserving surrounding comments.
    pub fn set_dependency(
        &mut self,
        table: DependencyTable,
        name: &str,
        dependency: &Dependency,
    ) -> Result<(), ManifestError> {
        let label = self.label();
        PackageName::new(name.to_owned()).map_err(|source| ManifestError::InvalidPackageName {
            name: name.to_owned(),
            source,
        })?;
        let item = dependency_to_item(dependency, &label)?;
        let dependencies = self
            .document
            .as_table_mut()
            .entry(table.as_str())
            .or_insert(Item::Table(Table::new()));
        let dependencies = dependencies
            .as_table_mut()
            .ok_or_else(|| ManifestError::Edit {
                path: label.clone(),
                reason: format!("`{}` is not a table", table.as_str()),
            })?;
        insert_preserving_decor(dependencies, name, item);
        Ok(())
    }

    /// Removes a dependency entry, returning whether it existed.
    pub fn remove_dependency(
        &mut self,
        table: DependencyTable,
        name: &str,
    ) -> Result<bool, ManifestError> {
        let label = self.label();
        let Some(dependencies) = self.document.as_table_mut().get_mut(table.as_str()) else {
            return Ok(false);
        };
        let dependencies = dependencies
            .as_table_mut()
            .ok_or_else(|| ManifestError::Edit {
                path: label,
                reason: format!("`{}` is not a table", table.as_str()),
            })?;
        Ok(dependencies.remove(name).is_some())
    }

    /// Writes the edited document back, using an atomic rename.
    pub fn save(&self) -> Result<(), ManifestError> {
        let path = self.path.as_ref().ok_or_else(|| ManifestError::Edit {
            path: PathBuf::from("Cargo.toml"),
            reason: "no destination path was supplied".to_owned(),
        })?;
        write_atomic(path, &self.document.to_string())
    }

    fn label(&self) -> PathBuf {
        self.path
            .clone()
            .unwrap_or_else(|| PathBuf::from("Cargo.toml"))
    }
}

fn insert_preserving_decor(table: &mut Table, key: &str, item: Item) {
    let key_decor = table.key(key).map(|existing| {
        (
            existing.leaf_decor().clone(),
            existing.dotted_decor().clone(),
        )
    });
    let value_decor = table.get(key).and_then(|existing| match existing {
        Item::Value(value) => Some(value.decor().clone()),
        Item::Table(table) => Some(table.decor().clone()),
        _ => None,
    });

    let _previous = table.insert(key, item);

    if let Some((leaf, dotted)) = key_decor
        && let Some(mut replacement) = table.key_mut(key)
    {
        *replacement.leaf_decor_mut() = leaf;
        *replacement.dotted_decor_mut() = dotted;
    }
    if let Some(decor) = value_decor {
        match table.get_mut(key) {
            Some(Item::Value(value)) => *value.decor_mut() = decor,
            Some(Item::Table(table)) => *table.decor_mut() = decor,
            _ => {}
        }
    }
}

fn dependency_to_item(dependency: &Dependency, label: &Path) -> Result<Item, ManifestError> {
    let simple = dependency.version.is_some()
        && dependency.path.is_none()
        && dependency.git.is_none()
        && dependency.branch.is_none()
        && dependency.tag.is_none()
        && dependency.rev.is_none()
        && dependency.registry.is_none()
        && dependency.package.is_none()
        && !dependency.workspace
        && !dependency.optional
        && dependency.default_features
        && dependency.features.is_empty();
    if simple {
        let version = dependency
            .version
            .as_ref()
            .map(version_to_cargo_text)
            .unwrap_or_default();
        return Ok(Item::Value(Value::from(version)));
    }

    let mut table = Table::new();
    if let Some(version) = &dependency.version {
        let _previous = table.insert(
            "version",
            Item::Value(Value::from(version_to_cargo_text(version))),
        );
    }
    if let Some(package) = &dependency.package {
        let _previous = table.insert(
            "package",
            Item::Value(Value::from(package.as_str().to_owned())),
        );
    }
    if let Some(path) = &dependency.path {
        let path = path.to_string_lossy().replace('\\', "/");
        let _previous = table.insert("path", Item::Value(Value::from(path)));
    }
    if let Some(git) = &dependency.git {
        let _previous = table.insert("git", Item::Value(Value::from(git.clone())));
    }
    if let Some(branch) = &dependency.branch {
        let _previous = table.insert("branch", Item::Value(Value::from(branch.clone())));
    }
    if let Some(tag) = &dependency.tag {
        let _previous = table.insert("tag", Item::Value(Value::from(tag.clone())));
    }
    if let Some(rev) = &dependency.rev {
        let _previous = table.insert("rev", Item::Value(Value::from(rev.clone())));
    }
    if let Some(registry) = &dependency.registry {
        let _previous = table.insert("registry", Item::Value(Value::from(registry.clone())));
    }
    if dependency.workspace {
        let _previous = table.insert("workspace", Item::Value(Value::from(true)));
    }
    if dependency.optional {
        let _previous = table.insert("optional", Item::Value(Value::from(true)));
    }
    if !dependency.default_features {
        let _previous = table.insert("default-features", Item::Value(Value::from(false)));
    }
    if !dependency.features.is_empty() {
        let mut features = Array::new();
        for feature in &dependency.features {
            features.push(feature.clone());
        }
        let _previous = table.insert("features", Item::Value(Value::Array(features)));
    }
    let _ = label;
    Ok(Item::Table(table))
}

/// Renders a requirement the way Cargo writes it: `1.0.0` for an exact
/// caret requirement, the requirement text otherwise.
fn version_to_cargo_text(requirement: &semver::VersionReq) -> String {
    if requirement.comparators.len() == 1
        && requirement.comparators[0].op == semver::Op::Caret
        && requirement.comparators[0].minor.is_some()
        && requirement.comparators[0].patch.is_some()
    {
        let comparator = &requirement.comparators[0];
        if let (Some(minor), Some(patch)) = (comparator.minor, comparator.patch) {
            return format!("{}.{}.{}", comparator.major, minor, patch);
        }
    }
    requirement.to_string()
}

fn item_from_toml(value: &toml::Value, label: &Path) -> Result<Item, ManifestError> {
    match value {
        toml::Value::Table(table) => {
            let mut edited = Table::new();
            for (key, value) in table {
                let _previous = edited.insert(key, item_from_toml(value, label)?);
            }
            Ok(Item::Table(edited))
        }
        value => Ok(Item::Value(value_from_toml(value, label)?)),
    }
}

fn value_from_toml(value: &toml::Value, label: &Path) -> Result<Value, ManifestError> {
    match value {
        toml::Value::String(text) => Ok(Value::from(text.clone())),
        toml::Value::Integer(number) => Ok(Value::from(*number)),
        toml::Value::Float(number) => Ok(Value::from(*number)),
        toml::Value::Boolean(boolean) => Ok(Value::from(*boolean)),
        toml::Value::Datetime(datetime) => parse_inline_value(&datetime.to_string(), label),
        toml::Value::Array(values) => {
            let mut array = Array::new();
            for value in values {
                array.push(value_from_toml(value, label)?);
            }
            Ok(Value::Array(array))
        }
        toml::Value::Table(table) => {
            let mut inline = InlineTable::new();
            for (key, value) in table {
                let _previous = inline.insert(key, value_from_toml(value, label)?);
            }
            Ok(Value::InlineTable(inline))
        }
    }
}

fn parse_inline_value(text: &str, label: &Path) -> Result<Value, ManifestError> {
    let parsed: Result<DocumentMut, _> = format!("value = {text}").parse();
    let document = parsed.map_err(|error| ManifestError::Edit {
        path: label.to_path_buf(),
        reason: error.to_string(),
    })?;
    document
        .as_table()
        .get("value")
        .and_then(Item::as_value)
        .cloned()
        .ok_or_else(|| ManifestError::Edit {
            path: label.to_path_buf(),
            reason: format!("could not parse inline value `{text}`"),
        })
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), ManifestError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| ManifestError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Cargo.toml");
    let temporary = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));
    let result = write_and_rename(&temporary, path, contents);
    if result.is_err() {
        // Best-effort cleanup: the primary write error is returned unchanged.
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn write_and_rename(
    temporary: &Path,
    destination: &Path,
    contents: &str,
) -> Result<(), ManifestError> {
    let mut file = fs::File::create(temporary).map_err(|source| ManifestError::Write {
        path: destination.to_path_buf(),
        source,
    })?;
    file.write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|source| ManifestError::Write {
            path: destination.to_path_buf(),
            source,
        })?;
    drop(file);
    fs::rename(temporary, destination).map_err(|source| ManifestError::Write {
        path: destination.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use semver::VersionReq;

    fn version(text: &str) -> VersionReq {
        VersionReq::parse(text).expect("valid requirement")
    }

    fn dependency(version_text: &str) -> Dependency {
        Dependency {
            name: "serde".to_owned(),
            package: None,
            version: Some(version(version_text)),
            path: None,
            git: None,
            branch: None,
            tag: None,
            rev: None,
            registry: None,
            workspace: false,
            optional: false,
            default_features: true,
            features: Vec::new(),
            public: false,
        }
    }

    #[test]
    fn dependency_edits_preserve_comments_and_order() {
        let source = r#"
# manifest header
[package]
name = "demo"
version = "0.1.0"

[dependencies]
# keep this comment
anyhow = "1"
"#;
        let mut editor = ManifestEditor::parse_str(source, "Cargo.toml").expect("parse");
        editor
            .set_dependency(DependencyTable::Dependencies, "serde", &dependency("1.0"))
            .expect("set dependency");
        let rendered = editor.to_string();
        assert!(rendered.contains("# manifest header"));
        assert!(rendered.contains("# keep this comment"));
        assert!(rendered.contains("anyhow = \"1\""));
        assert!(rendered.contains("serde = \"^1.0\""));

        assert!(
            editor
                .remove_dependency(DependencyTable::Dependencies, "anyhow")
                .expect("remove")
        );
        let rendered = editor.to_string();
        assert!(!rendered.contains("anyhow"));
        assert!(rendered.contains("serde"));
    }

    #[test]
    fn package_field_edits_are_lossless() {
        let source = "# header\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
        let mut editor = ManifestEditor::parse_str(source, "Cargo.toml").expect("parse");
        editor
            .set_package_field("edition", &toml::Value::String("2024".to_owned()))
            .expect("set edition");
        let rendered = editor.to_string();
        assert!(rendered.contains("# header"));
        assert!(rendered.contains("edition = \"2024\""));
        assert!(rendered.contains("name = \"demo\""));
    }

    #[test]
    fn complex_dependencies_round_trip() {
        let mut dependency = dependency("1.0");
        dependency.package = Some(PackageName::new("regex").expect("valid package"));
        dependency.default_features = false;
        dependency.features = vec!["std".to_owned()];
        dependency.optional = true;
        let source = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
        let mut editor = ManifestEditor::parse_str(source, "Cargo.toml").expect("parse");
        editor
            .set_dependency(DependencyTable::Dependencies, "renamed", &dependency)
            .expect("set dependency");
        let parsed = crate::model::Manifest::parse(&editor.to_string(), "Cargo.toml")
            .expect("edited manifest parses");
        let dependency = parsed
            .dependencies
            .get("renamed")
            .expect("dependency present");
        assert_eq!(dependency.package_name(), "regex");
        assert!(!dependency.default_features);
        assert!(dependency.optional);
        assert_eq!(dependency.features, ["std"]);
    }

    #[test]
    fn invalid_dependency_names_are_rejected() {
        let source = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
        let mut editor = ManifestEditor::parse_str(source, "Cargo.toml").expect("parse");
        let error = editor
            .set_dependency(
                DependencyTable::Dependencies,
                "not a name",
                &dependency("1.0"),
            )
            .expect_err("invalid name");
        assert!(matches!(error, ManifestError::InvalidPackageName { .. }));
    }
}
