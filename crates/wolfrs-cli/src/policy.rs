//! Trust-policy preflight for compile-time code execution.
//!
//! Crate archives are inspected without extracting or running anything: the
//! root `Cargo.toml` and a root `build.rs` are read from the tar entries.

use std::fmt;
use std::io::Read;

use flate2::read::GzDecoder;
use tar::Archive as TarArchive;
use toml::Table as TomlTable;
use wolfrs_config::TrustPolicy;

use wolfrs_download::DownloadCoordinator;
use wolfrs_registry::{RegistryBackend, SparseHttpRegistry};

/// Compile-time facts observed in a crate manifest or archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrateFacts {
    /// The crate declares a build script (`build` in `[package]`, or a root
    /// `build.rs` entry).
    pub has_build_script: bool,
    /// The crate is a proc-macro crate (`crate-type` containing `proc-macro`).
    pub is_proc_macro: bool,
}

impl CrateFacts {
    /// Returns whether the crate triggers compile-time code execution.
    #[must_use]
    pub fn is_unapproved(&self) -> bool {
        self.has_build_script || self.is_proc_macro
    }
}

/// Trust-policy decision for one crate under evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyDecision {
    /// No policy violation applies.
    Allow,
    /// The policy permits the crate but reports a warning.
    Warn,
    /// The policy blocks the crate.
    Block,
}

/// Decides the compile-time facts under the effective trust policy.
///
/// `Trusted` permits vetted compile-time code execution; there is no
/// per-crate allowlist in the Phase 7 policy engine, so `Trusted` is the
/// permissive mode. `Strict` blocks unapproved crates; `Default` warns.
#[must_use]
pub fn decide(policy: TrustPolicy, unapproved: bool) -> PolicyDecision {
    if !unapproved {
        return PolicyDecision::Allow;
    }
    match policy {
        TrustPolicy::Strict => PolicyDecision::Block,
        TrustPolicy::Default => PolicyDecision::Warn,
        TrustPolicy::Trusted | TrustPolicy::Custom => PolicyDecision::Allow,
    }
}

/// Failure while inspecting a crate manifest or archive.
#[derive(Debug)]
pub enum PolicyError {
    /// An I/O failure while reading an archive entry.
    Io(String),
    /// The crate manifest is not valid TOML.
    Manifest(String),
    /// The crate archive could not be read as a tar stream.
    Archive(String),
    /// A registry lookup failed.
    Registry(String),
    /// The crate archive has no root `Cargo.toml`.
    MissingManifest,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(text) => formatter.write_str(&format!("io error: {text}")),
            Self::Manifest(text) => formatter.write_str(&format!("invalid crate manifest: {text}")),
            Self::Archive(text) => formatter.write_str(&format!("invalid crate archive: {text}")),
            Self::Registry(text) => formatter.write_str(&format!("registry error: {text}")),
            Self::MissingManifest => formatter.write_str("crate archive has no root Cargo.toml"),
        }
    }
}

impl std::error::Error for PolicyError {}

/// A `.crate` archive's relevant entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrateArchive {
    /// The root `Cargo.toml` text, when present.
    pub manifest: Option<String>,
    /// A root `build.rs` entry is present.
    pub has_build_rs: bool,
}

/// Extracts compile-time facts from a crate manifest's TOML text.
///
/// A build script is declared by `[package] build = ...`; proc-macro crates
/// declare `crate-type = ["proc-macro"]` (or `crate-type = "proc-macro"`).
pub fn facts_from_manifest(manifest: &str) -> Result<CrateFacts, PolicyError> {
    let table: TomlTable =
        toml::from_str(manifest).map_err(|source| PolicyError::Manifest(source.to_string()))?;
    let mut facts = CrateFacts::default();
    if let Some(package) = table.get("package").and_then(|value| value.as_table()) {
        if package.contains_key("build") {
            facts.has_build_script = true;
        }
        if package.get("crate-type").is_some_and(contains_proc_macro) {
            facts.is_proc_macro = true;
        }
    }
    if let Some(lib) = table.get("lib").and_then(|value| value.as_table())
        && lib.get("crate-type").is_some_and(contains_proc_macro)
    {
        facts.is_proc_macro = true;
    }
    Ok(facts)
}

fn contains_proc_macro(value: &toml::Value) -> bool {
    match value {
        toml::Value::String(text) => text.contains("proc-macro"),
        toml::Value::Array(values) => values
            .iter()
            .any(|entry| entry.as_str().is_some_and(|text| text == "proc-macro")),
        _ => false,
    }
}

/// Inspects a `.crate` archive (gzipped tar) without extracting it.
pub fn inspect_crate_archive(bytes: &[u8]) -> Result<CrateArchive, PolicyError> {
    let decoder = GzDecoder::new(bytes);
    let mut archive = TarArchive::new(decoder);
    let mut result = CrateArchive::default();
    let entries = match archive.entries() {
        Ok(entries) => entries,
        Err(source) => return Err(PolicyError::Archive(source.to_string())),
    };
    for entry in entries {
        let mut entry = entry.map_err(|source| PolicyError::Archive(source.to_string()))?;
        let path = entry
            .path()
            .map_err(|source| PolicyError::Archive(source.to_string()))?
            .to_path_buf();
        let path_text = path.to_string_lossy().into_owned();
        let components: Vec<&str> = path_text.split('/').collect();
        // `.crate` archives carry a single root directory (`name-version/`).
        let stripped: &[&str] = if components.len() > 1 {
            &components[1..]
        } else {
            &components[..]
        };
        if stripped.len() == 1 && stripped[0] == "Cargo.toml" && result.manifest.is_none() {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|source| PolicyError::Archive(source.to_string()))?;
            result.manifest = Some(text);
        } else if stripped.len() == 1 && stripped[0] == "build.rs" {
            result.has_build_rs = true;
        }
    }
    Ok(result)
}

/// Extracts compile-time facts from crate archive bytes.
pub fn facts_from_crate_bytes(bytes: &[u8]) -> Result<CrateFacts, PolicyError> {
    let archive = inspect_crate_archive(bytes)?;
    let mut facts = match archive.manifest {
        Some(manifest) => facts_from_manifest(&manifest)?,
        None => return Err(PolicyError::MissingManifest),
    };
    facts.has_build_script = facts.has_build_script || archive.has_build_rs;
    Ok(facts)
}

/// Downloads a registry crate and extracts its compile-time facts.
///
/// The download is verified against the registry checksum before the
/// archive is inspected.
pub async fn check_registry_crate(
    registry: &SparseHttpRegistry,
    name: &str,
    version: &str,
    expected_cksum: &str,
) -> Result<CrateFacts, PolicyError> {
    let url = registry
        .download_url(name, version, expected_cksum)
        .await
        .map_err(|source| PolicyError::Registry(source.to_string()))?;
    let directory = tempfile::tempdir().map_err(|source| PolicyError::Io(source.to_string()))?;
    let destination = directory.path().join("crate");
    let coordinator = DownloadCoordinator::with_defaults(2);
    coordinator
        .download(&url, expected_cksum, &destination)
        .await
        .map_err(|source| PolicyError::Registry(source.to_string()))?;
    let bytes =
        std::fs::read(&destination).map_err(|source| PolicyError::Io(source.to_string()))?;
    facts_from_crate_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn gzip(tar: Vec<u8>) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar).expect("gzip");
        encoder.finish().expect("finish gzip")
    }

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            builder
                .append_data(&mut header, path, *data)
                .expect("append entry");
        }
        gzip(builder.into_inner().expect("tar bytes"))
    }

    #[test]
    fn manifest_facts_detect_build_script_and_proc_macro() {
        let plain = "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n";
        let facts = facts_from_manifest(plain).expect("plain manifest parses");
        assert!(!facts.is_unapproved());

        let build = "[package]\nname = \"demo\"\nversion = \"1.0.0\"\nbuild = \"build.rs\"\n";
        let facts = facts_from_manifest(build).expect("build manifest parses");
        assert!(facts.has_build_script);
        assert!(facts.is_unapproved());

        let proc_macro = "[lib]\ncrate-type = [\"proc-macro\"]\n";
        let facts = facts_from_manifest(proc_macro).expect("proc-macro manifest parses");
        assert!(facts.is_proc_macro);
        assert!(facts.is_unapproved());

        let package_proc_macro =
            "[package]\nname = \"demo\"\nversion = \"1.0.0\"\ncrate-type = [\"proc-macro\"]\n";
        let facts = facts_from_manifest(package_proc_macro).expect("package proc-macro parses");
        assert!(facts.is_proc_macro);
    }

    #[test]
    fn archive_facts_include_root_manifest_and_build_rs() {
        let bytes = archive(&[
            ("demo-1.0.0/Cargo.toml", b"[package]\nname = \"demo\"\n"),
            ("demo-1.0.0/build.rs", b"fn main() {}"),
        ]);
        let archive = inspect_crate_archive(&bytes).expect("archive inspects");
        assert!(archive.has_build_rs);
        assert!(archive.manifest.is_some());
        let facts = facts_from_crate_bytes(&bytes).expect("crate facts");
        assert!(facts.has_build_script);
        assert!(facts.is_unapproved());
    }

    #[test]
    fn decide_follows_trust_policy() {
        use wolfrs_config::TrustPolicy;

        assert_eq!(decide(TrustPolicy::Default, false), PolicyDecision::Allow);
        assert_eq!(decide(TrustPolicy::Default, true), PolicyDecision::Warn);
        assert_eq!(decide(TrustPolicy::Trusted, true), PolicyDecision::Allow);
        assert_eq!(decide(TrustPolicy::Strict, true), PolicyDecision::Block);
    }
}
