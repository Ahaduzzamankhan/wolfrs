//! Vendor tree construction from the content-addressed store.
//!
//! Cargo's directory source requires a `.cargo-checksum.json` in every package
//! directory. WOLFRS materializes the verified store contents and writes the
//! file with the SHA-256 of every file plus the `.crate` checksum from the
//! lockfile, so Cargo's own verification agrees with the store's BLAKE3 CAS.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wolfrs_store::{PackageId, Store};

use crate::error::BuildError;

/// One package to place in the vendor tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VendorPackage {
    /// Crate name.
    pub name: String,
    /// Crate version.
    pub version: String,
    /// `Cargo.lock` checksum of the `.crate` archive.
    pub checksum: String,
}

impl VendorPackage {
    /// Creates a vendor entry.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        checksum: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            checksum: checksum.into(),
        }
    }

    /// Directory name inside the vendor tree; the version keeps multiple
    /// versions of one crate distinct.
    #[must_use]
    pub fn directory_name(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

/// Result of building a vendor tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VendorReport {
    /// Packages materialized.
    pub packages: usize,
    /// Files checksummed.
    pub files: usize,
    /// Logical bytes materialized.
    pub bytes: u64,
}

/// Recreates `destination` from the store and writes Cargo checksum manifests.
///
/// Any previous vendor tree is removed first so stale packages can never leak
/// into a build.
pub fn vendor(
    store: &Store,
    destination: &Path,
    packages: &[VendorPackage],
) -> Result<VendorReport, BuildError> {
    reset_directory(destination)?;
    let mut ordered: Vec<&VendorPackage> = packages.iter().collect();
    ordered.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));

    let mut report = VendorReport::default();
    for package in ordered {
        let id = PackageId::new(package.name.clone(), package.version.clone());
        let directory = destination.join(package.directory_name());
        let materialized = store.materialize(&id, &directory)?;
        let manifest = store.manifest(&id)?.ok_or_else(|| {
            BuildError::Store(wolfrs_store::StoreError::UnknownPackage {
                name: package.name.clone(),
                version: package.version.clone(),
            })
        })?;

        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for file in &manifest {
            let path = directory.join(Path::new(&file.path));
            let bytes = fs::read(&path).map_err(|source| BuildError::Io {
                path: path.clone(),
                source,
            })?;
            files.insert(file.path.clone(), sha256_hex(&bytes));
        }
        let checksum = if package.checksum.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::Value::String(package.checksum.clone())
        };
        let document = serde_json::json!({ "files": files, "package": checksum });
        let rendered = serde_json::to_vec_pretty(&document)
            .map_err(|source| BuildError::Checksum(source.to_string()))?;
        let checksum_path = directory.join(".cargo-checksum.json");
        fs::write(&checksum_path, rendered).map_err(|source| BuildError::Io {
            path: checksum_path,
            source,
        })?;

        report.packages += 1;
        report.files += materialized.files;
        report.bytes = report.bytes.saturating_add(materialized.bytes);
    }
    Ok(report)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn reset_directory(destination: &Path) -> Result<(), BuildError> {
    if destination.is_dir() {
        fs::remove_dir_all(destination).map_err(|source| BuildError::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    } else if destination.exists() {
        fs::remove_file(destination).map_err(|source| BuildError::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    }
    fs::create_dir_all(destination).map_err(|source| BuildError::Io {
        path: destination.to_path_buf(),
        source,
    })
}

/// Returns the vendor directory for a workspace.
#[must_use]
pub fn vendor_dir(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join("target")
        .join("wolfrs")
        .join("build")
        .join("vendor")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use sha2::{Digest, Sha256};
    use wolfrs_store::Store;

    fn archive(manifest: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::Write;

        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(manifest.len() as u64);
        header.set_mode(0o644);
        builder
            .append_data(&mut header, "demo-1.0.0/Cargo.toml", manifest.as_bytes())
            .expect("append manifest");
        for (path, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            builder
                .append_data(&mut header, path, *data)
                .expect("append file");
        }
        let tar_bytes = builder.into_inner().expect("tar bytes");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar_bytes).expect("gzip");
        encoder.finish().expect("finish gzip")
    }

    #[test]
    fn vendor_tree_carries_checksums_for_every_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::open(directory.path().join("store")).expect("open store");
        let bytes = archive(
            "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            &[("demo-1.0.0/src/lib.rs", b"pub fn demo() {}\n")],
        );
        let archive_checksum = {
            let digest = Sha256::digest(&bytes);
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        let package = PackageId::new("demo", "1.0.0");
        store
            .extract_crate_bytes(&bytes, &package)
            .expect("extract crate");

        let destination = directory.path().join("vendor");
        let report = vendor(
            &store,
            &destination,
            &[VendorPackage::new(
                "demo",
                "1.0.0",
                archive_checksum.clone(),
            )],
        )
        .expect("vendor");

        assert_eq!(report.packages, 1);
        let package_dir = destination.join("demo-1.0.0");
        let checksum: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(package_dir.join(".cargo-checksum.json"))
                .expect("checksum manifest"),
        )
        .expect("valid json");
        assert_eq!(checksum["package"], archive_checksum);
        assert_eq!(
            checksum["files"]["Cargo.toml"].as_str().map(str::len),
            Some(64)
        );
        assert!(package_dir.join("src/lib.rs").is_file());
    }
}
