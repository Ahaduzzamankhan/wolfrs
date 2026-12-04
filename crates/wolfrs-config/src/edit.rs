//! Comment-preserving configuration file mutations.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value};

use crate::error::ConfigError;
use crate::model::validate_key;

/// Sets a dotted key in a configuration file, creating parent tables as needed.
///
/// Existing comments, key order, and unrelated formatting are preserved.
pub fn set_value(path: &Path, key: &str, value: &toml::Value) -> Result<(), ConfigError> {
    validate_key(key)?;
    let mut document = read_document(path)?;
    let segments: Vec<&str> = key.split('.').collect();
    let item = item_from_toml(value, path)?;
    let table = table_for_mutation(document.as_table_mut(), &segments, key)?;
    let leaf = segments[segments.len() - 1];
    insert_preserving_decor(table, leaf, item);
    write_document(path, &document)
}

/// Removes a dotted key from a configuration file.
///
/// Returns `false` when the file or key does not exist. Empty parent tables are
/// retained to avoid disturbing surrounding formatting.
pub fn remove_value(path: &Path, key: &str) -> Result<bool, ConfigError> {
    validate_key(key)?;
    if !path.exists() {
        return Ok(false);
    }
    let mut document = read_document(path)?;
    let segments: Vec<&str> = key.split('.').collect();
    let removed = remove_path(document.as_table_mut(), &segments, key)?;
    if removed {
        write_document(path, &document)?;
    }
    Ok(removed)
}

fn read_document(path: &Path) -> Result<DocumentMut, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let document: Result<DocumentMut, _> = text.parse();
    document.map_err(|error| ConfigError::Edit {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })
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

fn table_for_mutation<'a>(
    mut table: &'a mut Table,
    segments: &[&str],
    full_key: &str,
) -> Result<&'a mut Table, ConfigError> {
    for segment in &segments[..segments.len() - 1] {
        if !table.contains_key(segment) {
            table.insert(segment, Item::Table(Table::new()));
        }
        let item = table
            .get_mut(segment)
            .ok_or_else(|| ConfigError::NotATable {
                key: full_key.to_owned(),
            })?;
        table = item.as_table_mut().ok_or_else(|| ConfigError::NotATable {
            key: full_key.to_owned(),
        })?;
    }
    Ok(table)
}

fn remove_path(
    mut table: &mut Table,
    segments: &[&str],
    full_key: &str,
) -> Result<bool, ConfigError> {
    for segment in &segments[..segments.len() - 1] {
        let Some(item) = table.get_mut(segment) else {
            return Ok(false);
        };
        table = item.as_table_mut().ok_or_else(|| ConfigError::NotATable {
            key: full_key.to_owned(),
        })?;
    }
    Ok(table.remove(segments[segments.len() - 1]).is_some())
}

fn item_from_toml(value: &toml::Value, path: &Path) -> Result<Item, ConfigError> {
    match value {
        toml::Value::Table(table) => Ok(Item::Table(table_from_toml(table, path)?)),
        value => Ok(Item::Value(value_from_toml(value, path)?)),
    }
}

fn table_from_toml(table: &toml::Table, path: &Path) -> Result<Table, ConfigError> {
    let mut edited = Table::new();
    for (key, value) in table {
        let item = item_from_toml(value, path)?;
        let _previous = edited.insert(key, item);
    }
    Ok(edited)
}

fn value_from_toml(value: &toml::Value, path: &Path) -> Result<Value, ConfigError> {
    match value {
        toml::Value::String(text) => Ok(Value::from(text.clone())),
        toml::Value::Integer(number) => Ok(Value::from(*number)),
        toml::Value::Float(number) => Ok(Value::from(*number)),
        toml::Value::Boolean(boolean) => Ok(Value::from(*boolean)),
        toml::Value::Datetime(datetime) => parse_inline_value(&datetime.to_string(), path),
        toml::Value::Array(values) => {
            let mut array = Array::new();
            for value in values {
                array.push(value_from_toml(value, path)?);
            }
            Ok(Value::Array(array))
        }
        toml::Value::Table(table) => {
            let mut inline = InlineTable::new();
            for (key, value) in table {
                let _previous = inline.insert(key, value_from_toml(value, path)?);
            }
            Ok(Value::InlineTable(inline))
        }
    }
}

fn parse_inline_value(text: &str, path: &Path) -> Result<Value, ConfigError> {
    let parsed: Result<DocumentMut, _> = format!("value = {text}").parse();
    let document = parsed.map_err(|error| ConfigError::Edit {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    document
        .as_table()
        .get("value")
        .and_then(Item::as_value)
        .cloned()
        .ok_or_else(|| ConfigError::Edit {
            path: path.to_path_buf(),
            reason: format!("could not parse inline value `{text}`"),
        })
}

fn write_document(path: &Path, document: &DocumentMut) -> Result<(), ConfigError> {
    write_atomic(path, &document.to_string())
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), ConfigError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let temporary: PathBuf = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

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
) -> Result<(), ConfigError> {
    let mut file = fs::File::create(temporary).map_err(|source| ConfigError::Write {
        path: destination.to_path_buf(),
        source,
    })?;
    file.write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|source| ConfigError::Write {
            path: destination.to_path_buf(),
            source,
        })?;
    drop(file);
    fs::rename(temporary, destination).map_err(|source| ConfigError::Write {
        path: destination.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(name);
        (directory, path)
    }

    #[test]
    fn setting_a_value_preserves_comments_and_order() {
        let (directory, path) = temp_path("config.toml");
        fs::write(
            &path,
            "# keep this header\n[build]\n# linker comment\nlinker = \"auto\" # trailing\n\n[security]\ntrust-policy = \"default\"\n",
        )
        .expect("seed config");

        set_value(
            &path,
            "build.linker",
            &toml::Value::String("lld".to_owned()),
        )
        .expect("set value");
        let rendered = fs::read_to_string(&path).expect("read config");
        assert!(rendered.contains("# keep this header"));
        assert!(rendered.contains("# linker comment"));
        assert!(rendered.contains("# trailing"));
        assert!(rendered.contains("linker = \"lld\""));
        assert!(rendered.contains("trust-policy = \"default\""));
        drop(directory);
    }

    #[test]
    fn setting_a_new_nested_key_creates_parent_tables() {
        let (directory, path) = temp_path("config.toml");
        fs::write(&path, "# root\n").expect("seed config");
        set_value(
            &path,
            "security.trust-policy",
            &toml::Value::String("strict".to_owned()),
        )
        .expect("set value");
        let rendered = fs::read_to_string(&path).expect("read config");
        assert!(rendered.contains("# root"));
        assert!(rendered.contains("[security]"));
        assert!(rendered.contains("trust-policy = \"strict\""));
        drop(directory);
    }

    #[test]
    fn unsetting_removes_only_the_requested_key() {
        let (directory, path) = temp_path("config.toml");
        fs::write(&path, "[build]\nlinker = \"lld\"\njobs = 4\n").expect("seed config");
        assert!(remove_value(&path, "build.jobs").expect("remove"));
        let rendered = fs::read_to_string(&path).expect("read config");
        assert!(rendered.contains("linker = \"lld\""));
        assert!(!rendered.contains("jobs"));
        assert!(!remove_value(&path, "build.jobs").expect("remove missing"));
        drop(directory);
    }

    #[test]
    fn setting_below_a_scalar_is_rejected() {
        let (directory, path) = temp_path("config.toml");
        fs::write(&path, "build = \"not a table\"\n").expect("seed config");
        let error = set_value(
            &path,
            "build.linker",
            &toml::Value::String("lld".to_owned()),
        )
        .expect_err("not a table");
        assert!(matches!(error, ConfigError::NotATable { .. }));
        drop(directory);
    }

    #[test]
    fn setting_an_array_round_trips() {
        let (directory, path) = temp_path("config.toml");
        let value = toml::Value::Array(vec![
            toml::Value::String("--deny".to_owned()),
            toml::Value::String("warnings".to_owned()),
        ]);
        set_value(&path, "build.rustflags", &value).expect("set array");
        let text = fs::read_to_string(&path).expect("read config");
        let parsed: toml::Table = toml::from_str(&text).expect("valid toml");
        assert_eq!(parsed["build"]["rustflags"], value);
        drop(directory);
    }

    #[test]
    fn invalid_keys_are_rejected_before_touching_the_file() {
        let (directory, path) = temp_path("config.toml");
        let error = set_value(&path, "", &toml::Value::Boolean(true)).expect_err("invalid key");
        assert!(matches!(error, ConfigError::InvalidKey { .. }));
        assert!(!path.exists());
        drop(directory);
    }
}
