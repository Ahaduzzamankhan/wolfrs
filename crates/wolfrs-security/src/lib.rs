//! `wolfrs-security`: compile-time code-execution policy preflight.
//!
//! This crate ships the build-time security engine: a trust policy is evaluated against
//! the facts a crate declares before compilation, and the decision is made
//! without executing any crate code. Crates are inspected from their manifest
//! text, a `.crate` archive, or an extracted package directory, so callers can
//! preflight registry archives and already-hydrated store packages alike.
//!
//! The full policy engine (RustSec advisories, SPDX licenses, capability
//! policies and OS sandboxing) is out of scope for now; this crate deliberately
//! contains only the build-time gate the MVP needs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use tar::Archive as TarArchive;
use toml::Table as TomlTable;
use wolfrs_config::TrustPolicy;

/// Compile-time facts observed in a crate manifest or archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompileTimeFacts {
    /// The crate declares a build script (`build` in `[package]`, a root
    /// `build.rs` entry, or a `build.rs` file in an extracted package).
    pub has_build_script: bool,
    /// The crate is a proc-macro crate (`crate-type` containing `proc-macro`,
    /// or `[lib] proc-macro = true`).
    pub is_proc_macro: bool,
}

impl CompileTimeFacts {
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

/// Stable spelling used in diagnostics.
impl PolicyDecision {
    /// Returns a short machine-friendly label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Warn => "warn",
            Self::Block => "block",
        }
    }
}

/// Decides the compile-time facts under a bare trust policy.
///
/// Kept for callers that do not carry an allowlist; [`TrustPolicyEngine`] adds
/// the allowlist behaviour.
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

/// A trust policy plus the crates explicitly approved for compile-time code.
#[derive(Clone, Debug)]
pub struct TrustPolicyEngine {
    policy: TrustPolicy,
    allowlist: BTreeSet<String>,
}

impl TrustPolicyEngine {
    /// Creates an engine for `policy` with an empty allowlist.
    #[must_use]
    pub fn new(policy: TrustPolicy) -> Self {
        Self {
            policy,
            allowlist: BTreeSet::new(),
        }
    }

    /// Adds crate names approved for compile-time code execution.
    ///
    /// Names are compared exactly against the crate name, matching the
    /// manifest spelling rather than a `name version` pin.
    #[must_use]
    pub fn with_allowlist<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        for name in names {
            let name = name.into();
            let name = name.trim();
            if !name.is_empty() {
                self.allowlist.insert(name.to_owned());
            }
        }
        self
    }

    /// The active trust policy.
    #[must_use]
    pub const fn policy(&self) -> TrustPolicy {
        self.policy
    }

    /// Returns whether `crate_name` is explicitly approved.
    #[must_use]
    pub fn is_allowlisted(&self, crate_name: &str) -> bool {
        self.allowlist.contains(crate_name)
    }

    /// Evaluates one crate's compile-time facts.
    ///
    /// An allowlisted crate is always permitted: the allowlist is the explicit
    /// human approval that `Strict` otherwise requires.
    #[must_use]
    pub fn evaluate(&self, crate_name: &str, facts: &CompileTimeFacts) -> PolicyDecision {
        if !facts.is_unapproved() {
            return PolicyDecision::Allow;
        }
        if self.is_allowlisted(crate_name) {
            return PolicyDecision::Allow;
        }
        decide(self.policy, true)
    }

    /// Evaluates every crate, collecting blocked crate names and warnings.
    #[must_use]
    pub fn preflight<'a, I>(&self, crates: I) -> PreflightReport
    where
        I: IntoIterator<Item = (&'a str, &'a CompileTimeFacts)>,
    {
        let mut report = PreflightReport::default();
        for (name, facts) in crates {
            match self.evaluate(name, facts) {
                PolicyDecision::Allow => {}
                PolicyDecision::Warn => report.warnings.push(name.to_owned()),
                PolicyDecision::Block => report.blocked.push(name.to_owned()),
            }
        }
        report
    }
}

/// Outcome of evaluating many crates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreflightReport {
    /// Crates the policy blocks, sorted by name.
    pub blocked: Vec<String>,
    /// Crates the policy permits with a warning, sorted by name.
    pub warnings: Vec<String>,
}

impl PreflightReport {
    /// Returns whether any crate was blocked.
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        !self.blocked.is_empty()
    }
}

/// Failure while inspecting a crate manifest, archive, or directory.
#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    /// An I/O failure while reading a file.
    #[error("could not read `{}`: {source}", path.display())]
    Io {
        /// Path being read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The crate manifest is not valid TOML.
    #[error("invalid crate manifest: {0}")]
    Manifest(String),
    /// The crate archive could not be read as a tar stream.
    #[error("invalid crate archive: {0}")]
    Archive(String),
    /// The crate archive has no root `Cargo.toml`.
    #[error("crate archive has no root Cargo.toml")]
    MissingManifest,
}

/// Extracts compile-time facts from a crate manifest's TOML text.
///
/// A build script is declared by `[package] build = ...`; proc-macro crates
/// declare `crate-type = ["proc-macro"]` (or `crate-type = "proc-macro"`) in
/// `[package]` or `[lib]`, or set `[lib] proc-macro = true`.
pub fn facts_from_manifest(manifest: &str) -> Result<CompileTimeFacts, SecurityError> {
    let table: TomlTable =
        toml::from_str(manifest).map_err(|source| SecurityError::Manifest(source.to_string()))?;
    let mut facts = CompileTimeFacts::default();
    if let Some(package) = table.get("package").and_then(|value| value.as_table()) {
        if package.get("build").is_some_and(build_script_enabled) {
            facts.has_build_script = true;
        }
        if package.get("crate-type").is_some_and(contains_proc_macro) {
            facts.is_proc_macro = true;
        }
    }
    if let Some(lib) = table.get("lib").and_then(|value| value.as_table()) {
        if lib.get("crate-type").is_some_and(contains_proc_macro) {
            facts.is_proc_macro = true;
        }
        if lib
            .get("proc-macro")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
        {
            facts.is_proc_macro = true;
        }
    }
    Ok(facts)
}

fn build_script_enabled(value: &toml::Value) -> bool {
    match value {
        toml::Value::Boolean(enabled) => *enabled,
        _ => true,
    }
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

/// A `.crate` archive's relevant entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrateArchive {
    /// The root `Cargo.toml` text, when present.
    pub manifest: Option<String>,
    /// A root `build.rs` entry is present.
    pub has_build_rs: bool,
}

/// Inspects a `.crate` archive (gzipped tar) without extracting it.
pub fn inspect_crate_archive(bytes: &[u8]) -> Result<CrateArchive, SecurityError> {
    let decoder = GzDecoder::new(bytes);
    let mut archive = TarArchive::new(decoder);
    let mut result = CrateArchive::default();
    let entries = archive
        .entries()
        .map_err(|source| SecurityError::Archive(source.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|source| SecurityError::Archive(source.to_string()))?;
        let path = entry
            .path()
            .map_err(|source| SecurityError::Archive(source.to_string()))?
            .to_path_buf();
        let path_text = path.to_string_lossy().into_owned();
        let components: Vec<&str> = path_text
            .split(['/', '\\'])
            .filter(|component| !component.is_empty())
            .collect();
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
                .map_err(|source| SecurityError::Archive(source.to_string()))?;
            result.manifest = Some(text);
        } else if stripped.len() == 1 && stripped[0] == "build.rs" {
            result.has_build_rs = true;
        }
    }
    Ok(result)
}

/// Extracts compile-time facts from crate archive bytes.
pub fn facts_from_crate_bytes(bytes: &[u8]) -> Result<CompileTimeFacts, SecurityError> {
    let archive = inspect_crate_archive(bytes)?;
    let mut facts = match archive.manifest {
        Some(manifest) => facts_from_manifest(&manifest)?,
        None => return Err(SecurityError::MissingManifest),
    };
    facts.has_build_script = facts.has_build_script || archive.has_build_rs;
    Ok(facts)
}

/// Extracts compile-time facts from an extracted package directory.
///
/// The manifest is authoritative for a custom build-script path; a root
/// `build.rs` is also counted because Cargo compiles it by default.
pub fn facts_from_directory(directory: &Path) -> Result<CompileTimeFacts, SecurityError> {
    let manifest_path = directory.join("Cargo.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|source| SecurityError::Io {
        path: manifest_path,
        source,
    })?;
    let mut facts = facts_from_manifest(&text)?;
    facts.has_build_script = facts.has_build_script || directory.join("build.rs").is_file();
    Ok(facts)
}

impl fmt::Display for CompileTimeFacts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = BTreeMap::new();
        parts.insert("build-script", self.has_build_script);
        parts.insert("proc-macro", self.is_proc_macro);
        let text = parts
            .iter()
            .filter(|(_, enabled)| **enabled)
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ");
        formatter.write_str(&text)
    }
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

        let disabled = "[package]\nname = \"demo\"\nbuild = false\n";
        let facts = facts_from_manifest(disabled).expect("disabled build parses");
        assert!(!facts.has_build_script);

        let proc_macro = "[lib]\ncrate-type = [\"proc-macro\"]\n";
        let facts = facts_from_manifest(proc_macro).expect("proc-macro manifest parses");
        assert!(facts.is_proc_macro);
        assert!(facts.is_unapproved());

        let lib_flag = "[lib]\nproc-macro = true\n";
        let facts = facts_from_manifest(lib_flag).expect("lib flag parses");
        assert!(facts.is_proc_macro);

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
        assert_eq!(decide(TrustPolicy::Default, false), PolicyDecision::Allow);
        assert_eq!(decide(TrustPolicy::Default, true), PolicyDecision::Warn);
        assert_eq!(decide(TrustPolicy::Trusted, true), PolicyDecision::Allow);
        assert_eq!(decide(TrustPolicy::Strict, true), PolicyDecision::Block);
    }

    #[test]
    fn allowlist_overrides_strict_blocking() {
        let engine = TrustPolicyEngine::new(TrustPolicy::Strict)
            .with_allowlist(["builder", " "])
            .with_allowlist(["another"]);
        let unapproved = CompileTimeFacts {
            has_build_script: true,
            is_proc_macro: false,
        };
        assert_eq!(
            engine.evaluate("builder", &unapproved),
            PolicyDecision::Allow
        );
        assert_eq!(
            engine.evaluate("another", &unapproved),
            PolicyDecision::Allow
        );
        assert_eq!(
            engine.evaluate("unlisted", &unapproved),
            PolicyDecision::Block
        );
        assert!(!engine.is_allowlisted(""));
    }

    #[test]
    fn preflight_collects_blocked_and_warned_crates() {
        let unapproved = CompileTimeFacts {
            has_build_script: true,
            is_proc_macro: false,
        };
        let approved = CompileTimeFacts::default();
        let report = TrustPolicyEngine::new(TrustPolicy::Strict).preflight([
            ("a", &unapproved),
            ("b", &approved),
            ("c", &unapproved),
        ]);
        assert_eq!(report.blocked, ["a", "c"]);
        assert!(report.is_blocked());

        let report = TrustPolicyEngine::new(TrustPolicy::Default).preflight([("a", &unapproved)]);
        assert_eq!(report.warnings, ["a"]);
        assert!(!report.is_blocked());
    }

    #[test]
    fn directory_facts_read_manifest_and_build_rs() {
        let directory = tempfile::tempdir().expect("temporary directory");
        fs::write(
            directory.path().join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
        )
        .expect("write manifest");
        let facts = facts_from_directory(directory.path()).expect("facts");
        assert!(!facts.is_unapproved());

        fs::write(directory.path().join("build.rs"), "fn main() {}").expect("write build.rs");
        let facts = facts_from_directory(directory.path()).expect("facts");
        assert!(facts.has_build_script);
    }
}
