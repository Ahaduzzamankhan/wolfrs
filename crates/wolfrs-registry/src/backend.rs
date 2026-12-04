//! Replaceable registry backend boundary.
//!
//! The trait is intentionally transport-agnostic: resolvers and future
//! downloaders depend on this interface rather than on `reqwest` directly.
//! Only the sparse HTTP implementation ships in Phase 3.

use async_trait::async_trait;
use semver::Version;

use crate::error::RegistryError;
use crate::model::{CrateInfo, IndexVersion, RegistryConfig, SearchResult};

/// Async registry operations shared by all registry implementations.
#[async_trait]
pub trait RegistryBackend: Send + Sync {
    /// Returns the resolved registry `config.json`.
    async fn get_config(&self) -> Result<RegistryConfig, RegistryError>;

    /// Returns every indexed version of a crate, newest or oldest unspecified.
    async fn fetch_crate_index(&self, name: &str) -> Result<Vec<IndexVersion>, RegistryError>;

    /// Searches the registry, returning at most `limit` results.
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, RegistryError>;

    /// Expands the registry download URL for a crate version.
    async fn download_url(
        &self,
        name: &str,
        version: &str,
        checksum: &str,
    ) -> Result<String, RegistryError>;

    /// Returns a compact summary of the latest non-yanked crate version.
    async fn info(&self, name: &str) -> Result<CrateInfo, RegistryError> {
        let versions = self.fetch_crate_index(name).await?;
        let total = versions.len();
        let mut candidates: Vec<&IndexVersion> =
            versions.iter().filter(|entry| !entry.yanked).collect();
        let selected = if candidates.is_empty() {
            versions.iter().max_by_key(|entry| version_key(&entry.vers))
        } else {
            candidates.sort_by_key(|entry| version_key(&entry.vers));
            candidates.last().copied()
        };
        let selected = selected.ok_or_else(|| RegistryError::NotFound {
            name: name.to_owned(),
        })?;
        Ok(CrateInfo {
            name: selected.name.clone(),
            version: selected.vers.clone(),
            versions: total,
            rust_version: selected.rust_version.clone(),
            yanked: selected.yanked,
            links: selected.links.clone(),
        })
    }
}

fn version_key(text: &str) -> Option<Version> {
    Version::parse(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRegistry;

    #[async_trait]
    impl RegistryBackend for FakeRegistry {
        async fn get_config(&self) -> Result<RegistryConfig, RegistryError> {
            Ok(RegistryConfig {
                dl_template: "https://cdn.test/{crate}/{version}".to_owned(),
                api_base: "https://api.test".to_owned(),
                auth_required: false,
            })
        }

        async fn fetch_crate_index(&self, name: &str) -> Result<Vec<IndexVersion>, RegistryError> {
            let mut entries = Vec::new();
            for (version, yanked) in [("1.0.0", false), ("2.0.0", true), ("0.9.0", false)] {
                entries.push(IndexVersion {
                    name: name.to_owned(),
                    vers: version.to_owned(),
                    deps: Vec::new(),
                    cksum: String::new(),
                    features: std::collections::BTreeMap::new(),
                    features2: std::collections::BTreeMap::new(),
                    yanked,
                    links: None,
                    rust_version: None,
                    v: None,
                });
            }
            Ok(entries)
        }

        async fn search(
            &self,
            _query: &str,
            _limit: usize,
        ) -> Result<Vec<SearchResult>, RegistryError> {
            Ok(Vec::new())
        }

        async fn download_url(
            &self,
            name: &str,
            version: &str,
            _checksum: &str,
        ) -> Result<String, RegistryError> {
            Ok(format!("https://cdn.test/{name}/{version}"))
        }
    }

    #[tokio::test]
    async fn info_prefers_the_latest_non_yanked_version() {
        let registry = FakeRegistry;
        let info = registry.info("demo").await.expect("info");
        assert_eq!(info.version, "1.0.0");
        assert_eq!(info.versions, 3);
        assert!(!info.yanked);
    }
}
