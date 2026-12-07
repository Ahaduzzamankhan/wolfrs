//! ETag-aware on-disk cache for sparse registry responses.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::error::RegistryError;

/// One cached response and its validators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    /// Raw response body.
    pub body: Vec<u8>,
    /// `ETag` returned by the server, when present.
    pub etag: Option<String>,
    /// `Last-Modified` returned by the server, when present.
    pub last_modified: Option<String>,
    /// When the body file was last written, from its filesystem metadata.
    pub fetched_at: Option<SystemTime>,
}

impl CacheEntry {
    /// Returns whether the entry was written within `max_age`.
    ///
    /// A fresh entry can be used without a conditional HTTP request, which
    /// keeps repeated builds from re-validating the whole dependency graph.
    #[must_use]
    pub fn is_fresh(&self, max_age: Duration) -> bool {
        self.fetched_at
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age < max_age)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct CacheMetadata {
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
}

/// Filesystem-backed index cache.
#[derive(Clone, Debug)]
pub struct IndexCache {
    root: PathBuf,
}

impl IndexCache {
    /// Creates a cache rooted at `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the cache root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads a cached entry, returning `None` when it is absent.
    pub fn read(&self, key: &str) -> Result<Option<CacheEntry>, RegistryError> {
        let stem = file_stem(key)?;
        let body_path = self.root.join(format!("{stem}.index"));
        let meta_path = self.root.join(format!("{stem}.meta.json"));

        let body = match fs::read(&body_path) {
            Ok(body) => body,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(RegistryError::Io {
                    path: body_path,
                    source,
                });
            }
        };
        let fetched_at = fs::metadata(&body_path)
            .and_then(|meta| meta.modified())
            .ok();
        let metadata = match fs::read(&meta_path) {
            Ok(bytes) => serde_json::from_slice::<CacheMetadata>(&bytes).map_err(|error| {
                RegistryError::Io {
                    path: meta_path.clone(),
                    source: std::io::Error::other(format!("corrupt cache metadata: {error}")),
                }
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => CacheMetadata::default(),
            Err(source) => {
                return Err(RegistryError::Io {
                    path: meta_path,
                    source,
                });
            }
        };
        Ok(Some(CacheEntry {
            body,
            etag: metadata.etag,
            last_modified: metadata.last_modified,
            fetched_at,
        }))
    }

    /// Writes a response and its validators atomically.
    pub fn write(
        &self,
        key: &str,
        body: &[u8],
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<(), RegistryError> {
        let stem = file_stem(key)?;
        let body_path = self.root.join(format!("{stem}.index"));
        let meta_path = self.root.join(format!("{stem}.meta.json"));
        let metadata = CacheMetadata {
            etag: etag.map(str::to_owned),
            last_modified: last_modified.map(str::to_owned),
        };
        let metadata_bytes = serde_json::to_vec(&metadata).map_err(|error| RegistryError::Io {
            path: meta_path.clone(),
            source: std::io::Error::other(format!("could not encode cache metadata: {error}")),
        })?;
        write_atomic(&body_path, body)?;
        write_atomic(&meta_path, &metadata_bytes)
    }
}

fn file_stem(key: &str) -> Result<String, RegistryError> {
    if key.is_empty() {
        return Err(RegistryError::InvalidIndex {
            name: "cache key".to_owned(),
            reason: "cache keys cannot be empty".to_owned(),
        });
    }
    if key.contains("..") {
        return Err(RegistryError::InvalidIndex {
            name: key.to_owned(),
            reason: "cache key contains a dot segment".to_owned(),
        });
    }
    let sanitized: String = key
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '-'
            }
        })
        .collect();
    Ok(sanitized)
}

fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), RegistryError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| RegistryError::Io {
        path: parent.to_path_buf(),
        source,
    })?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("cache-entry");
    let temporary = parent.join(format!(".{name}.tmp.{}", std::process::id()));
    fs::write(&temporary, contents).map_err(|source| RegistryError::Io {
        path: temporary.clone(),
        source,
    })?;
    if let Err(source) = fs::rename(&temporary, path) {
        // Best-effort rollback: the rename error is the useful failure.
        let _ = fs::remove_file(&temporary);
        return Err(RegistryError::Io {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_round_trip_with_validators() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let cache = IndexCache::new(directory.path().join("index"));
        assert!(cache.read("1/a").expect("read missing").is_none());

        cache
            .write(
                "1/a",
                b"index body",
                Some("etag-1"),
                Some("Mon, 01 Jan 2024 00:00:00 GMT"),
            )
            .expect("write");
        let entry = cache.read("1/a").expect("read").expect("entry");
        assert_eq!(entry.body, b"index body");
        assert_eq!(entry.etag.as_deref(), Some("etag-1"));
        assert_eq!(
            entry.last_modified.as_deref(),
            Some("Mon, 01 Jan 2024 00:00:00 GMT")
        );

        cache
            .write("1/a", b"new body", None, None)
            .expect("rewrite");
        let entry = cache.read("1/a").expect("read").expect("entry");
        assert_eq!(entry.body, b"new body");
        assert_eq!(entry.etag, None);
    }

    #[test]
    fn invalid_keys_are_rejected_before_touching_disk() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let cache = IndexCache::new(directory.path());
        assert!(cache.read("").is_err());
        assert!(cache.write("..", b"x", None, None).is_err());
        assert_eq!(
            cache.root(),
            directory.path(),
            "rejected keys must not alter the cache root"
        );
    }
}
