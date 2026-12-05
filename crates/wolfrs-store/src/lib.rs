//! `wolfrs-store`: immutable BLAKE3 content-addressed package storage.
//!
//! Layout under the store root:
//!
//! ```text
//! archives/sha256/<ab>/<sha256>.crate   verified registry archives
//! blobs/blake3/<ab>/<cd>/<digest>       immutable extracted files (0444 on Unix)
//! locks/                                 per-package advisory locks
//! tmp/                                   staging directories and temp files
//! quarantine/                            blobs that failed scrubbing
//! store.sqlite                           WAL metadata index
//! ```
//!
//! Extraction is confined with [`cap_std::fs::Dir`] and every entry passes
//! [`validate_entry_path`] first: traversal, absolute paths, Windows device
//! names, symlinks, hardlinks, FIFOs, device nodes, entry-count limits and
//! decompression-ratio bounds are rejected before bytes are written.
//!
//! Concurrent extraction of the same package is serialized by
//! [`std::fs::File::lock`] (stable since Rust 1.89); losers of that race return
//! the committed manifest without doing any work.

mod db;
mod error;
mod security;

pub use error::StoreError;
pub use security::validate_entry_path;

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use blake3::Hasher as Blake3Hasher;
use flate2::read::GzDecoder;
use rusqlite::params;
use sha2::{Digest, Sha256};

use crate::db::Database;
use crate::security::strip_archive_root;

/// Streaming buffer size for hashing and extraction.
const COPY_CHUNK: usize = 64 * 1024;
/// Uncompressed sizes below this are never treated as decompression bombs.
const RATIO_FLOOR: u64 = 8 * 1024 * 1024;
/// Attempts for a Windows sharing-violation rename retry.
const RENAME_ATTEMPTS: u32 = 5;

/// Package identity inside the store.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageId {
    /// Crate name.
    pub name: String,
    /// Crate version.
    pub version: String,
}

impl PackageId {
    /// Creates a package identity.
    #[must_use]
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }

    fn lock_key(&self) -> String {
        blake3::hash(format!("{}@{}", self.name, self.version).as_bytes())
            .to_hex()
            .to_string()
    }
}

/// One extracted file projected from a package archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    /// Forward-slash relative path inside the package.
    pub path: String,
    /// Lowercase hex BLAKE3 digest of the file bytes.
    pub blob: String,
    /// Size in bytes.
    pub size: u64,
    /// Unix permission bits recorded from the archive.
    pub mode: u32,
}

/// Result of extracting (or reusing) one package archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extraction {
    /// Package identity.
    pub package: PackageId,
    /// Verified lowercase hex SHA-256 of the archive.
    pub sha256: String,
    /// Whether an existing manifest was reused without extracting.
    pub reused: bool,
    /// Files in the committed manifest, ordered by path.
    pub files: Vec<StoredFile>,
}

/// Entry-count and decompression bounds for one archive.
#[derive(Clone, Copy, Debug)]
pub struct ExtractLimits {
    /// Maximum tar entries.
    pub max_entries: u64,
    /// Maximum bytes for any single file.
    pub max_file_bytes: u64,
    /// Maximum total uncompressed bytes.
    pub max_total_bytes: u64,
    /// Maximum uncompressed:compressed ratio above [`RATIO_FLOOR`].
    pub max_ratio: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: 200_000,
            max_file_bytes: 256 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_ratio: 512,
        }
    }
}

/// Garbage-collection outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcReport {
    /// Unreferenced blobs deleted.
    pub blobs_removed: u64,
    /// Bytes reclaimed from those blobs.
    pub bytes_reclaimed: u64,
    /// Archive files with no `packages` row deleted.
    pub archives_removed: u64,
}

/// Backend used to place package files into a target directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterializeBackend {
    /// macOS APFS copy-on-write clone (`cp -c`, which uses `clonefile`).
    Clonefile,
    /// Zero-copy hardlink into the target filesystem.
    Hardlink,
    /// Portable byte copy, used across devices and when links are exhausted.
    Copy,
}

impl MaterializeBackend {
    /// Stable spelling used in diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clonefile => "clonefile",
            Self::Hardlink => "hardlink",
            Self::Copy => "copy",
        }
    }
}

/// Outcome of materializing one package into a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterializeReport {
    /// Materialized package.
    pub package: PackageId,
    /// Backend used for the files.
    pub backend: MaterializeBackend,
    /// Files written.
    pub files: usize,
    /// Logical bytes placed.
    pub bytes: u64,
}

/// Scrubbing outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifyReport {
    /// Blobs whose digest still matched.
    pub verified: u64,
    /// Digests that hashed differently; the files were quarantined.
    pub corrupt: Vec<String>,
    /// Digests recorded in SQLite whose file is gone.
    pub missing: Vec<String>,
}

/// Content-addressed store handle.
#[derive(Debug)]
pub struct Store {
    root: PathBuf,
    db: Database,
}

impl Store {
    /// Opens (creating if needed) a store rooted at `root`.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let root = root.into();
        for directory in [
            "archives/sha256",
            "blobs/blake3",
            "locks",
            "tmp",
            "quarantine",
        ] {
            let path = root.join(directory);
            fs::create_dir_all(&path).map_err(|source| StoreError::io(&path, source))?;
        }
        let db = Database::open(&root.join("store.sqlite"))?;
        Ok(Self { root, db })
    }

    /// Default store root: `$WOLFRS_HOME/store/v1`, `$CARGO_HOME/store/v1`, or
    /// `~/.wolfrs/store/v1`.
    #[must_use]
    pub fn default_root() -> PathBuf {
        if let Some(home) = std::env::var_os("WOLFRS_HOME") {
            return PathBuf::from(home).join("store").join("v1");
        }
        if let Some(home) = std::env::var_os("CARGO_HOME") {
            return PathBuf::from(home).join("store").join("v1");
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            return PathBuf::from(home).join(".wolfrs").join("store").join("v1");
        }
        PathBuf::from(".wolfrs").join("store").join("v1")
    }

    /// Store root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Path of a verified archive, after validating the digest.
    pub fn archive_path(&self, sha256: &str) -> Result<PathBuf, StoreError> {
        let digest = ensure_digest(sha256)?;
        Ok(self
            .root
            .join("archives/sha256")
            .join(&digest[..2])
            .join(format!("{digest}.crate")))
    }

    /// Path of a content-addressed blob, after validating the digest.
    pub fn blob_path(&self, digest: &str) -> Result<PathBuf, StoreError> {
        let digest = ensure_digest(digest)?;
        Ok(self
            .root
            .join("blobs/blake3")
            .join(&digest[..2])
            .join(&digest[2..4])
            .join(&digest))
    }

    /// Stores `bytes` as a verified archive, returning its SHA-256 and path.
    ///
    /// The archive is written atomically; existing archives are reused.
    pub fn store_archive(&self, bytes: &[u8]) -> Result<(String, PathBuf), StoreError> {
        let sha256 = sha256_hex(bytes);
        let path = self.archive_path(&sha256)?;
        if !path.is_file() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|source| StoreError::io(parent, source))?;
            }
            let mut temporary = tempfile::NamedTempFile::new_in(self.root.join("tmp"))
                .map_err(|source| StoreError::io(self.root.join("tmp"), source))?;
            temporary
                .write_all(bytes)
                .map_err(|source| StoreError::io(temporary.path(), source))?;
            temporary
                .as_file()
                .sync_all()
                .map_err(|source| StoreError::io(temporary.path(), source))?;
            persist(temporary, &path)?;
        }
        Ok((sha256, path))
    }

    /// Writes `bytes` to the CAS as a BLAKE3 blob, returning its digest.
    pub fn put_blob(&self, bytes: &[u8]) -> Result<String, StoreError> {
        let digest = blake3::hash(bytes).to_hex().to_string();
        let path = self.blob_path(&digest)?;
        if !path.is_file() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|source| StoreError::io(parent, source))?;
            }
            let mut temporary = tempfile::NamedTempFile::new_in(self.root.join("tmp"))
                .map_err(|source| StoreError::io(self.root.join("tmp"), source))?;
            temporary
                .write_all(bytes)
                .map_err(|source| StoreError::io(temporary.path(), source))?;
            persist(temporary, &path)?;
            restrict_read_only(&path)?;
        }
        let connection = self.db.lock();
        connection.execute(
            "INSERT INTO blobs(digest, size, refcount) VALUES (?1, ?2, 0)
             ON CONFLICT(digest) DO NOTHING",
            params![digest, bytes.len() as i64],
        )?;
        Ok(digest)
    }

    /// Reads a blob's bytes.
    pub fn read_blob(&self, digest: &str) -> Result<Vec<u8>, StoreError> {
        let path = self.blob_path(digest)?;
        fs::read(&path).map_err(|source| StoreError::io(&path, source))
    }

    /// Whether a blob file exists.
    pub fn has_blob(&self, digest: &str) -> Result<bool, StoreError> {
        Ok(self.blob_path(digest)?.is_file())
    }

    /// Extracts `archive` (verifying `expected_sha256`) into the CAS.
    ///
    /// A committed manifest for the same package and checksum is reused. The
    /// archive's single top-level directory is stripped, matching `.crate`
    /// packaging.
    pub fn extract_crate(
        &self,
        archive: &Path,
        expected_sha256: &str,
        package: &PackageId,
    ) -> Result<Extraction, StoreError> {
        self.extract_crate_with_limits(archive, expected_sha256, package, ExtractLimits::default())
    }

    /// [`Self::extract_crate`] with explicit bounds.
    pub fn extract_crate_with_limits(
        &self,
        archive: &Path,
        expected_sha256: &str,
        package: &PackageId,
        limits: ExtractLimits,
    ) -> Result<Extraction, StoreError> {
        let expected = ensure_digest(expected_sha256)?;
        let actual = sha256_file(archive)?;
        if actual != expected {
            return Err(StoreError::ArchiveMismatch { expected, actual });
        }

        let _lock = self.lock_package(package)?;
        if self.committed_sha256(package)?.as_deref() == Some(expected.as_str())
            && let Some(files) = self.manifest(package)?
        {
            return Ok(Extraction {
                package: package.clone(),
                sha256: expected,
                reused: true,
                files,
            });
        }

        let compressed = fs::metadata(archive)
            .map_err(|source| StoreError::io(archive, source))?
            .len();
        let staging = tempfile::Builder::new()
            .prefix("extract-")
            .tempdir_in(self.root.join("tmp"))
            .map_err(|source| StoreError::io(self.root.join("tmp"), source))?;
        let staging_dir =
            cap_std::fs::Dir::open_ambient_dir(staging.path(), cap_std::ambient_authority())
                .map_err(|source| StoreError::io(staging.path(), source))?;

        let mut staged = Vec::new();
        let mut total = 0u64;
        let mut entries = 0u64;
        let file = File::open(archive).map_err(|source| StoreError::io(archive, source))?;
        let mut tar = tar::Archive::new(GzDecoder::new(file));

        for entry in tar
            .entries()
            .map_err(|source| StoreError::io(archive, source))?
        {
            let mut entry = entry.map_err(|source| StoreError::io(archive, source))?;
            entries += 1;
            if entries > limits.max_entries {
                return Err(StoreError::Limit {
                    kind: "entry count",
                    limit: limits.max_entries,
                    actual: entries,
                });
            }
            let entry_type = entry.header().entry_type();
            let raw_path = entry
                .path()
                .map_err(|source| StoreError::io(archive, source))?
                .into_owned();
            let components = validate_entry_path(&raw_path)?;

            if entry_type.is_dir() {
                if let Some(relative) = strip_archive_root(&components) {
                    let directory = join_relative(relative);
                    staging_dir.create_dir_all(&directory).map_err(|source| {
                        StoreError::io(staging.path().join(&directory), source)
                    })?;
                }
                continue;
            }
            if !entry_type.is_file() {
                return Err(StoreError::UnsupportedEntry {
                    path: raw_path.to_string_lossy().into_owned(),
                    kind: entry_kind(entry_type),
                });
            }

            let Some(relative) = strip_archive_root(&components) else {
                continue;
            };
            let declared = entry
                .header()
                .size()
                .map_err(|source| StoreError::io(archive, source))?;
            if declared > limits.max_file_bytes {
                return Err(StoreError::Limit {
                    kind: "file size",
                    limit: limits.max_file_bytes,
                    actual: declared,
                });
            }
            let directory = join_relative(relative);
            if let Some(parent) = directory.parent()
                && !parent.as_os_str().is_empty()
            {
                staging_dir
                    .create_dir_all(parent)
                    .map_err(|source| StoreError::io(staging.path().join(parent), source))?;
            }
            let mut options = cap_std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            let mut output = staging_dir
                .open_with(&directory, &options)
                .map_err(|source| StoreError::io(staging.path().join(&directory), source))?;

            let mut hasher = Blake3Hasher::new();
            let mut buffer = vec![0u8; COPY_CHUNK];
            let mut written = 0u64;
            loop {
                let read = entry
                    .read(&mut buffer)
                    .map_err(|source| StoreError::io(archive, source))?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                if written > limits.max_file_bytes {
                    return Err(StoreError::Limit {
                        kind: "file size",
                        limit: limits.max_file_bytes,
                        actual: written,
                    });
                }
                if total.saturating_add(written) > limits.max_total_bytes {
                    return Err(StoreError::Limit {
                        kind: "uncompressed size",
                        limit: limits.max_total_bytes,
                        actual: total.saturating_add(written),
                    });
                }
                hasher.update(&buffer[..read]);
                output
                    .write_all(&buffer[..read])
                    .map_err(|source| StoreError::io(staging.path().join(&directory), source))?;
            }
            output
                .flush()
                .map_err(|source| StoreError::io(staging.path().join(&directory), source))?;
            drop(output);

            let digest = hasher.finalize().to_hex().to_string();
            let mode = entry
                .header()
                .mode()
                .map_err(|source| StoreError::io(archive, source))?
                & 0o777;
            total = total.saturating_add(written);
            staged.push(StagedFile {
                relative: staging.path().join(&directory),
                path: relative.join("/"),
                digest,
                size: written,
                mode,
            });
        }

        // Drain the gzip stream so its CRC/trailer is validated.
        let mut decoder = tar.into_inner();
        let mut sink = vec![0u8; COPY_CHUNK];
        loop {
            let read = decoder
                .read(&mut sink)
                .map_err(|source| StoreError::io(archive, source))?;
            if read == 0 {
                break;
            }
        }

        if total > RATIO_FLOOR && total > compressed.saturating_mul(limits.max_ratio) {
            return Err(StoreError::Limit {
                kind: "decompression ratio",
                limit: compressed.saturating_mul(limits.max_ratio),
                actual: total,
            });
        }

        for file in &staged {
            self.place_blob(&file.relative, &file.digest)?;
        }
        // Path order keeps the extraction result identical to a later
        // `manifest` read, so reuse comparisons are deterministic.
        let mut files: Vec<StoredFile> = staged
            .iter()
            .map(|file| StoredFile {
                path: file.path.clone(),
                blob: file.digest.clone(),
                size: file.size,
                mode: file.mode,
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.commit_manifest(package, &expected, archive, &files)?;

        Ok(Extraction {
            package: package.clone(),
            sha256: expected,
            reused: false,
            files,
        })
    }

    /// Extracts an in-memory archive (used by tests and the fuzz target).
    pub fn extract_crate_bytes(
        &self,
        archive: &[u8],
        package: &PackageId,
    ) -> Result<Extraction, StoreError> {
        let (sha256, path) = self.store_archive(archive)?;
        self.extract_crate(&path, &sha256, package)
    }

    /// Committed manifest for a package, or `None` when absent.
    pub fn manifest(&self, package: &PackageId) -> Result<Option<Vec<StoredFile>>, StoreError> {
        let connection = self.db.lock();
        let mut statement = connection.prepare(
            "SELECT path, blob, size, mode FROM package_files
             WHERE name = ?1 AND version = ?2 ORDER BY path",
        )?;
        let rows = statement.query_map(params![package.name, package.version], |row| {
            Ok(StoredFile {
                path: row.get(0)?,
                blob: row.get(1)?,
                size: row.get::<_, i64>(2)? as u64,
                mode: row.get::<_, i64>(3)? as u32,
            })
        })?;
        let files = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(if files.is_empty() { None } else { Some(files) })
    }

    /// Materializes a committed package into `destination` using the platform's
    /// preferred backend (`clonefile` on macOS, hardlink elsewhere, copy
    /// fallback).
    pub fn materialize(
        &self,
        package: &PackageId,
        destination: &Path,
    ) -> Result<MaterializeReport, StoreError> {
        self.materialize_with(package, destination, None)
    }

    /// [`Self::materialize`] with an explicitly forced backend, used to test
    /// the copy and hardlink paths on every platform.
    pub fn materialize_with(
        &self,
        package: &PackageId,
        destination: &Path,
        backend: Option<MaterializeBackend>,
    ) -> Result<MaterializeReport, StoreError> {
        let manifest = self
            .manifest(package)?
            .ok_or_else(|| StoreError::UnknownPackage {
                name: package.name.clone(),
                version: package.version.clone(),
            })?;
        fs::create_dir_all(destination).map_err(|source| StoreError::io(destination, source))?;
        let preferred = backend.unwrap_or_else(preferred_materialize_backend);
        let mut used = preferred;
        let mut bytes = 0u64;
        for file in &manifest {
            // The manifest is store-owned, but re-validate anyway so a corrupted
            // index can never steer a write outside the destination.
            let components = validate_entry_path(Path::new(&file.path))?;
            let mut target = destination.to_path_buf();
            for component in &components {
                target.push(component);
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|source| StoreError::io(parent, source))?;
            }
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
            let source = self.blob_path(&file.blob)?;
            if !source.is_file() {
                return Err(StoreError::Io {
                    path: source,
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "blob is missing from the content-addressed store",
                    ),
                });
            }
            used = materialize_file(&source, &target, preferred)?;
            bytes += file.size;
        }
        Ok(MaterializeReport {
            package: package.clone(),
            backend: used,
            files: manifest.len(),
            bytes,
        })
    }

    /// All committed packages with their archive checksums.
    pub fn packages(&self) -> Result<Vec<(PackageId, String)>, StoreError> {
        let connection = self.db.lock();
        let mut statement = connection
            .prepare("SELECT name, version, sha256 FROM packages ORDER BY name, version")?;
        let rows = statement.query_map([], |row| {
            Ok((
                PackageId {
                    name: row.get(0)?,
                    version: row.get(1)?,
                },
                row.get::<_, String>(2)?,
            ))
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Adds or replaces a project lease over packages.
    pub fn add_lease(&self, lease: &str, packages: &[PackageId]) -> Result<(), StoreError> {
        let mut connection = self.db.lock();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO leases(lease_id, created_at) VALUES (?1, ?2)
             ON CONFLICT(lease_id) DO NOTHING",
            params![lease, unix_seconds()],
        )?;
        for package in packages {
            transaction.execute(
                "INSERT INTO lease_packages(lease_id, name, version) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO NOTHING",
                params![lease, package.name, package.version],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Removes a lease; returns whether it existed.
    pub fn remove_lease(&self, lease: &str) -> Result<bool, StoreError> {
        let connection = self.db.lock();
        let removed =
            connection.execute("DELETE FROM leases WHERE lease_id = ?1", params![lease])?;
        Ok(removed > 0)
    }

    /// Lease identifiers currently registered.
    pub fn leases(&self) -> Result<Vec<String>, StoreError> {
        let connection = self.db.lock();
        let mut statement = connection.prepare("SELECT lease_id FROM leases ORDER BY lease_id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Deletes unreferenced blobs and archive files no package row points at.
    ///
    /// Takes an exclusive GC lock so two sweeps cannot race. Referenced data is
    /// never removed, regardless of leases.
    pub fn gc(&self) -> Result<GcReport, StoreError> {
        let _exclusive = self.lock_file("gc")?;
        let mut report = GcReport::default();

        let orphans: Vec<(String, u64)> = {
            let connection = self.db.lock();
            let mut statement =
                connection.prepare("SELECT digest, size FROM blobs WHERE refcount <= 0")?;
            let rows =
                statement.query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as u64)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (digest, size) in orphans {
            let path = self.blob_path(&digest)?;
            if path.is_file() {
                fs::remove_file(&path).map_err(|source| StoreError::io(&path, source))?;
                report.blobs_removed += 1;
                report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(size);
            }
            let connection = self.db.lock();
            connection.execute("DELETE FROM blobs WHERE digest = ?1", params![digest])?;
        }

        let referenced: std::collections::BTreeSet<PathBuf> = self
            .packages()?
            .into_iter()
            .map(|(_, sha256)| self.archive_path(&sha256))
            .collect::<Result<_, _>>()?;
        let mut archives = Vec::new();
        collect_files(&self.root.join("archives/sha256"), &mut archives)?;
        for archive in archives {
            if !referenced.contains(&archive) {
                fs::remove_file(&archive).map_err(|source| StoreError::io(&archive, source))?;
                report.archives_removed += 1;
            }
        }
        Ok(report)
    }

    /// Recomputes BLAKE3 for every indexed blob and quarantines mismatches.
    pub fn verify(&self) -> Result<VerifyReport, StoreError> {
        let digests: Vec<String> = {
            let connection = self.db.lock();
            let mut statement = connection.prepare("SELECT digest FROM blobs ORDER BY digest")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut report = VerifyReport::default();
        for digest in digests {
            let path = self.blob_path(&digest)?;
            if !path.is_file() {
                report.missing.push(digest);
                continue;
            }
            let actual = blake3_file(&path)?;
            if actual != digest {
                report.corrupt.push(digest.clone());
                let quarantine = self
                    .root
                    .join("quarantine")
                    .join(format!("{digest}.{}", unix_nanos()));
                if let Some(parent) = quarantine.parent() {
                    fs::create_dir_all(parent).map_err(|source| StoreError::io(parent, source))?;
                }
                fs::rename(&path, &quarantine).map_err(|source| StoreError::io(&path, source))?;
                let connection = self.db.lock();
                connection.execute("DELETE FROM blobs WHERE digest = ?1", params![digest])?;
            } else {
                report.verified += 1;
            }
        }
        Ok(report)
    }

    fn committed_sha256(&self, package: &PackageId) -> Result<Option<String>, StoreError> {
        let connection = self.db.lock();
        let mut statement =
            connection.prepare("SELECT sha256 FROM packages WHERE name = ?1 AND version = ?2")?;
        let mut rows = statement.query(params![package.name, package.version])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    fn commit_manifest(
        &self,
        package: &PackageId,
        sha256: &str,
        archive: &Path,
        files: &[StoredFile],
    ) -> Result<(), StoreError> {
        let mut connection = self.db.lock();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO packages(name, version, sha256, archive_path, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(name, version) DO UPDATE SET
                sha256 = excluded.sha256,
                archive_path = excluded.archive_path,
                created_at = excluded.created_at",
            params![
                package.name,
                package.version,
                sha256,
                archive.to_string_lossy(),
                unix_seconds()
            ],
        )?;
        transaction.execute(
            "DELETE FROM package_files WHERE name = ?1 AND version = ?2",
            params![package.name, package.version],
        )?;
        for file in files {
            transaction.execute(
                "INSERT INTO blobs(digest, size, refcount) VALUES (?1, ?2, 0)
                 ON CONFLICT(digest) DO NOTHING",
                params![file.blob, file.size as i64],
            )?;
            transaction.execute(
                "INSERT INTO package_files(name, version, path, blob, size, mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    package.name,
                    package.version,
                    file.path,
                    file.blob,
                    file.size as i64,
                    i64::from(file.mode)
                ],
            )?;
        }
        // Recompute from truth so re-extraction cannot leak refcounts.
        transaction.execute(
            "UPDATE blobs SET refcount =
                (SELECT COUNT(*) FROM package_files WHERE package_files.blob = blobs.digest)",
            [],
        )?;
        transaction.commit()?;
        Ok(())
    }

    fn place_blob(&self, staged: &Path, digest: &str) -> Result<(), StoreError> {
        let target = self.blob_path(digest)?;
        if target.is_file() {
            let _ = fs::remove_file(staged);
            return Ok(());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|source| StoreError::io(parent, source))?;
        }
        rename_with_retry(staged, &target).map_err(|source| StoreError::io(staged, source))?;
        restrict_read_only(&target)?;
        Ok(())
    }

    fn lock_package(&self, package: &PackageId) -> Result<FileLock, StoreError> {
        self.lock_file(&format!("package-{}", package.lock_key()))
    }

    fn lock_file(&self, name: &str) -> Result<FileLock, StoreError> {
        let path = self.root.join("locks").join(format!("{name}.lock"));
        FileLock::acquire(path)
    }
}

/// One extracted file still in the staging directory.
#[derive(Debug)]
struct StagedFile {
    relative: PathBuf,
    path: String,
    digest: String,
    size: u64,
    mode: u32,
}

/// Advisory whole-file lock, released on drop.
#[derive(Debug)]
struct FileLock {
    file: File,
    #[allow(dead_code)]
    path: PathBuf,
}

impl FileLock {
    fn acquire(path: PathBuf) -> Result<Self, StoreError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| StoreError::io(&path, source))?;
        file.lock()
            .map_err(|source| StoreError::io(&path, source))?;
        Ok(Self { file, path })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn join_relative(components: &[String]) -> PathBuf {
    let mut path = PathBuf::new();
    for component in components {
        path.push(component);
    }
    path
}

fn entry_kind(entry_type: tar::EntryType) -> &'static str {
    if entry_type.is_symlink() {
        "symlink"
    } else if entry_type.is_hard_link() {
        "hardlink"
    } else if entry_type.is_fifo() {
        "fifo"
    } else if entry_type.is_character_special() {
        "character device"
    } else if entry_type.is_block_special() {
        "block device"
    } else {
        "special"
    }
}

fn ensure_digest(value: &str) -> Result<String, StoreError> {
    let digest = value.trim().to_ascii_lowercase();
    if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(digest)
    } else {
        Err(StoreError::InvalidDigest {
            value: value.to_owned(),
        })
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

fn sha256_file(path: &Path) -> Result<String, StoreError> {
    let mut file = File::open(path).map_err(|source| StoreError::io(path, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; COPY_CHUNK];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|source| StoreError::io(path, source))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

fn blake3_file(path: &Path) -> Result<String, StoreError> {
    let mut file = File::open(path).map_err(|source| StoreError::io(path, source))?;
    let mut hasher = Blake3Hasher::new();
    let mut buffer = vec![0u8; COPY_CHUNK];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|source| StoreError::io(path, source))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn persist(temporary: tempfile::NamedTempFile, target: &Path) -> Result<(), StoreError> {
    match temporary.persist(target) {
        Ok(_) => Ok(()),
        Err(error) => {
            let source = error.error;
            drop(error.file);
            // A concurrent writer may have created the same digest first.
            if target.is_file() {
                Ok(())
            } else {
                Err(StoreError::io(target, source))
            }
        }
    }
}

fn rename_with_retry(source: &Path, target: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(source, target) {
            Ok(()) => return Ok(()),
            Err(error) => {
                // Windows Defender / indexing can hold a handle briefly.
                if attempt < RENAME_ATTEMPTS && error.kind() == std::io::ErrorKind::PermissionDenied
                {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(20 * u64::from(attempt)));
                    continue;
                }
                // EXDEV (Linux) / ERROR_NOT_SAME_DEVICE (Windows): copy instead.
                if matches!(error.raw_os_error(), Some(18) | Some(17)) {
                    fs::copy(source, target)?;
                    fs::remove_file(source)?;
                    return Ok(());
                }
                return Err(error);
            }
        }
    }
}

#[cfg(unix)]
fn restrict_read_only(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o444))
        .map_err(|source| StoreError::io(path, source))
}

#[cfg(not(unix))]
fn restrict_read_only(_path: &Path) -> Result<(), StoreError> {
    // Windows read-only attributes would block store GC; digests are verified
    // by `verify` instead.
    Ok(())
}

/// Preferred materialization backend for this host.
#[must_use]
pub fn preferred_materialize_backend() -> MaterializeBackend {
    if cfg!(target_os = "macos") {
        MaterializeBackend::Clonefile
    } else {
        MaterializeBackend::Hardlink
    }
}

fn materialize_file(
    source: &Path,
    target: &Path,
    preferred: MaterializeBackend,
) -> Result<MaterializeBackend, StoreError> {
    if preferred == MaterializeBackend::Clonefile && clone_file(source, target).is_ok() {
        return Ok(MaterializeBackend::Clonefile);
    }
    if preferred != MaterializeBackend::Copy && fs::hard_link(source, target).is_ok() {
        return Ok(MaterializeBackend::Hardlink);
    }
    fs::copy(source, target).map_err(|source_error| StoreError::io(target, source_error))?;
    restrict_read_only(target)?;
    Ok(MaterializeBackend::Copy)
}

#[cfg(target_os = "macos")]
fn clone_file(source: &Path, target: &Path) -> std::io::Result<()> {
    // `cp -c` invokes `clonefile` without unsafe FFI. It degrades to a normal
    // copy on filesystems without clone support, which the caller still counts
    // as a successful clone; content is identical either way.
    let status = std::process::Command::new("/bin/cp")
        .arg("-c")
        .arg(source)
        .arg(target)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("clonefile failed"))
    }
}

#[cfg(not(target_os = "macos"))]
fn clone_file(_source: &Path, _target: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "clonefile is only available on macOS",
    ))
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), StoreError> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(|source| StoreError::io(directory, source))?;
        let path = entry.path();
        let metadata = entry
            .metadata()
            .map_err(|source| StoreError::io(&path, source))?;
        if metadata.is_dir() {
            collect_files(&path, files)?;
        } else if metadata.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default()
}
