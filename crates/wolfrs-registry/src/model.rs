//! Registry data model shared by transports, caches, and CLI output.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::RegistryError;
use crate::index::expand_dl_template;

/// Default crates.io sparse index URL.
pub const DEFAULT_SPARSE_URL: &str = "sparse+https://index.crates.io/";
/// Default crates.io web API origin used by `search`.
pub const DEFAULT_API_BASE: &str = "https://crates.io";

/// Options controlling a registry client instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryOptions {
    /// Sparse index URL (`sparse+https://...` or `https://...`).
    pub index_url: String,
    /// Read-only cache mode; no network requests are made.
    pub offline: bool,
    /// Permit `http://localhost` transports for local test registries.
    pub allow_insecure_local: bool,
    /// Directory in which index cache entries are stored.
    pub cache_root: PathBuf,
    /// User-Agent sent with every HTTP request.
    pub user_agent: String,
}

impl Default for RegistryOptions {
    fn default() -> Self {
        Self {
            index_url: DEFAULT_SPARSE_URL.to_owned(),
            offline: false,
            allow_insecure_local: false,
            cache_root: PathBuf::from(".wolfrs/registry/index"),
            user_agent: "wolfrs".to_owned(),
        }
    }
}

/// Resolved `config.json` for a sparse registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryConfig {
    /// Download URL template.
    pub dl_template: String,
    /// Web API origin used by `search`.
    pub api_base: String,
    /// Whether the registry requires authentication.
    pub auth_required: bool,
}

impl RegistryConfig {
    /// Expands the download template for one crate version.
    pub fn download_url(
        &self,
        name: &str,
        version: &str,
        checksum: &str,
    ) -> Result<String, RegistryError> {
        expand_dl_template(&self.dl_template, name, version, checksum)
    }
}

/// One dependency entry from a sparse index line.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct IndexDependency {
    /// Dependency name (may be a renamed key).
    pub name: String,
    /// SemVer requirement text.
    pub req: String,
    /// Enabled features.
    pub features: Vec<String>,
    /// Whether the dependency is optional.
    pub optional: bool,
    /// Whether default features are enabled.
    pub default_features: bool,
    /// Optional target triple or `cfg(...)` expression.
    pub target: Option<String>,
    /// Dependency kind: `normal`, `dev`, or `build`.
    pub kind: Option<String>,
    /// Alternative registry name, when present.
    pub registry: Option<String>,
    /// Actual crate name when the dependency is renamed.
    pub package: Option<String>,
    /// Cargo `public = true` dependency (not feature-unified as private).
    #[serde(default)]
    pub public: bool,
}

/// One version from a sparse index line.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct IndexVersion {
    /// Crate name.
    pub name: String,
    /// Version text.
    pub vers: String,
    /// Declared dependencies.
    #[serde(default)]
    pub deps: Vec<IndexDependency>,
    /// SHA-256 checksum of the `.crate` archive.
    pub cksum: String,
    /// Original feature table.
    #[serde(default)]
    pub features: BTreeMap<String, Vec<String>>,
    /// Feature table used by resolver v2 and later.
    #[serde(default)]
    pub features2: BTreeMap<String, Vec<String>>,
    /// Whether this version was yanked.
    pub yanked: bool,
    /// Native library name, when the crate links one.
    #[serde(default)]
    pub links: Option<String>,
    /// Minimum supported Rust version.
    #[serde(default)]
    pub rust_version: Option<String>,
    /// Index schema version.
    #[serde(default)]
    pub v: Option<u32>,
}

impl IndexVersion {
    /// Returns the effective feature table.
    #[must_use]
    pub fn effective_features(&self) -> &BTreeMap<String, Vec<String>> {
        if self.features2.is_empty() {
            &self.features
        } else {
            &self.features2
        }
    }
}

/// Compact crate summary produced by `wolfrs info`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CrateInfo {
    /// Crate name.
    pub name: String,
    /// Selected version.
    pub version: String,
    /// Number of indexed versions.
    pub versions: usize,
    /// Minimum supported Rust version of the selected version.
    pub rust_version: Option<String>,
    /// Whether the selected version is yanked.
    pub yanked: bool,
    /// Native library name, when present.
    pub links: Option<String>,
}

/// One result from the registry search API.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    /// Crate name.
    pub name: String,
    /// Latest stable version.
    #[serde(rename(deserialize = "max_version", serialize = "version"))]
    pub version: String,
    /// Short description, when provided.
    #[serde(default)]
    pub description: Option<String>,
    /// Lifetime download count.
    #[serde(default)]
    pub downloads: u64,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    crates: Vec<SearchResult>,
}

/// Parses a registry search API response.
pub fn parse_search_response(body: &[u8]) -> Result<Vec<SearchResult>, RegistryError> {
    let response: SearchResponse =
        serde_json::from_slice(body).map_err(|source| RegistryError::InvalidIndex {
            name: "search response".to_owned(),
            reason: source.to_string(),
        })?;
    Ok(response.crates)
}
