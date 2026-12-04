//! Archive path policy: traversal, absolute paths, separators, reserved names.
//!
//! Validation is deliberately platform independent: an archive accepted on
//! Linux must also be safe to extract on Windows, so Windows-only hazards
//! (drive prefixes, `\` separators, reserved device names) are rejected
//! everywhere.

use std::path::Path;

use crate::error::StoreError;

/// Maximum path depth for a single archive entry.
const MAX_DEPTH: usize = 64;
/// Maximum bytes in one path component.
const MAX_COMPONENT: usize = 255;

/// Windows device names that cannot be used as file names.
const RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Characters Windows rejects in file names (alternative data streams,
/// wildcards, device separators).
const FORBIDDEN_CHARACTERS: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

/// Validates an archive entry path and returns its safe components.
///
/// Rejected: non-UTF-8 or NUL paths, absolute paths, drive prefixes, `\`
/// separators, `..` traversal, Windows reserved device names, trailing dots or
/// spaces, control characters, and over-long paths.
pub fn validate_entry_path(raw: &Path) -> Result<Vec<String>, StoreError> {
    let text = raw
        .to_str()
        .ok_or_else(|| unsafe_entry(raw, "path is not valid UTF-8"))?;
    if text.contains('\0') {
        return Err(unsafe_entry(raw, "path contains a NUL byte"));
    }
    if text.contains('\\') {
        return Err(unsafe_entry(raw, "path uses a backslash separator"));
    }
    if text.starts_with('/') {
        return Err(unsafe_entry(raw, "path is absolute"));
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(unsafe_entry(raw, "path starts with a drive prefix"));
    }

    let mut components = Vec::new();
    for component in text.split('/') {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            return Err(unsafe_entry(raw, "path traverses to a parent directory"));
        }
        if component.len() > MAX_COMPONENT {
            return Err(unsafe_entry(raw, "path component is too long"));
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Err(unsafe_entry(raw, "path component ends with a dot or space"));
        }
        if component.chars().any(char::is_control) {
            return Err(unsafe_entry(
                raw,
                "path component contains control characters",
            ));
        }
        if component
            .chars()
            .any(|character| FORBIDDEN_CHARACTERS.contains(&character))
        {
            return Err(unsafe_entry(
                raw,
                "path component contains a character Windows forbids",
            ));
        }
        let stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .to_lowercase();
        if RESERVED_NAMES.contains(&stem.as_str()) {
            return Err(unsafe_entry(
                raw,
                "path uses a reserved Windows device name",
            ));
        }
        components.push(component.to_owned());
    }

    if components.is_empty() {
        return Err(unsafe_entry(raw, "path has no components"));
    }
    if components.len() > MAX_DEPTH {
        return Err(unsafe_entry(raw, "path is nested too deeply"));
    }
    Ok(components)
}

/// Removes the single top-level archive directory (`.crate` convention).
///
/// Returns `None` when the entry is the archive root itself.
pub(crate) fn strip_archive_root(components: &[String]) -> Option<&[String]> {
    if components.len() <= 1 {
        None
    } else {
        Some(&components[1..])
    }
}

fn unsafe_entry(raw: &Path, reason: &str) -> StoreError {
    StoreError::UnsafeEntry {
        path: raw.to_string_lossy().into_owned(),
        reason: reason.to_owned(),
    }
}
