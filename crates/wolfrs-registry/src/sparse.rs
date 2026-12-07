//! Sparse HTTP registry transport with conditional requests and offline reads.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::{Client, StatusCode};
use wolfrs_config::Config;

use crate::backend::RegistryBackend;
use crate::cache::{CacheEntry, IndexCache};
use crate::error::RegistryError;
use crate::index::{
    cache_key, crate_index_path, http_index_url, parse_config_json, parse_index, validate_index_url,
};
use crate::model::{
    DEFAULT_SPARSE_URL, IndexVersion, RegistryConfig, RegistryOptions, SearchResult,
    parse_search_response,
};

/// How long a cached index response is trusted without revalidation.
const INDEX_FRESHNESS: Duration = Duration::from_secs(60 * 60);

/// Cargo-compatible sparse HTTP registry client.
#[derive(Clone, Debug)]
pub struct SparseHttpRegistry {
    client: Client,
    http_url: String,
    options: RegistryOptions,
    cache: IndexCache,
}

impl SparseHttpRegistry {
    /// Creates a client from explicit options.
    pub fn new(options: RegistryOptions) -> Result<Self, RegistryError> {
        validate_index_url(&options.index_url, options.allow_insecure_local)?;
        let http_url = http_index_url(&options.index_url)?;
        let cache = IndexCache::new(options.cache_root.join(cache_key(&http_url)));
        let client = Client::builder()
            .user_agent(&options.user_agent)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|source| RegistryError::Transport {
                url: http_url.clone(),
                source,
            })?;
        Ok(Self {
            client,
            http_url,
            options,
            cache,
        })
    }

    /// Creates a client from effective WOLFRS configuration.
    ///
    /// `home` supplies the cache root (normally `$WOLFRS_HOME` or `$CARGO_HOME`).
    pub fn from_config(
        config: &Config,
        home: impl AsRef<std::path::Path>,
    ) -> Result<Self, RegistryError> {
        let index_url = config
            .get("registry.index")
            .and_then(|entry| entry.value.as_str())
            .map(str::to_owned);
        let default_registry = config
            .get("registry.default")
            .and_then(|entry| entry.value.as_str())
            .unwrap_or("crates-io");
        let index_url = match index_url {
            Some(url) => url,
            None if default_registry == "crates-io" => DEFAULT_SPARSE_URL.to_owned(),
            None => {
                return Err(RegistryError::InvalidIndex {
                    name: "registry.index".to_owned(),
                    reason: format!(
                        "registry `{default_registry}` has no URL; set `registry.index` to a sparse index URL"
                    ),
                });
            }
        };
        let offline = config.is_offline();
        let allow_insecure_local = config
            .get("registry.allow-insecure-local")
            .and_then(|entry| entry.value.as_bool())
            .unwrap_or(false);
        let options = RegistryOptions {
            index_url,
            offline,
            allow_insecure_local,
            cache_root: home.as_ref().join("registry").join("index"),
            user_agent: format!("wolfrs/{}", env!("CARGO_PKG_VERSION")),
        };
        Self::new(options)
    }

    /// Returns the cache directory used by this client.
    #[must_use]
    pub fn cache_root(&self) -> &std::path::Path {
        self.cache.root()
    }

    /// Returns whether this client is in read-only offline mode.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        self.options.offline
    }

    /// Returns the configured index URL (`sparse+https://...`).
    #[must_use]
    pub fn index_url(&self) -> &str {
        &self.options.index_url
    }

    async fn cached(&self, key: &str) -> Result<Option<CacheEntry>, RegistryError> {
        let cache = self.cache.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || cache.read(&key))
            .await
            .map_err(|source| RegistryError::Task { source })?
    }

    async fn store(
        &self,
        key: &str,
        body: &[u8],
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<(), RegistryError> {
        let cache = self.cache.clone();
        let key = key.to_owned();
        let body = body.to_vec();
        let etag = etag.map(str::to_owned);
        let last_modified = last_modified.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            cache.write(&key, &body, etag.as_deref(), last_modified.as_deref())
        })
        .await
        .map_err(|source| RegistryError::Task { source })?
    }

    /// Fetches a crate index entry, always revalidating any cached copy.
    ///
    /// [`RegistryBackend::fetch_crate_index`] trusts a cache entry younger than
    /// one hour so resolver prefetching does not re-request the same index on
    /// every lookup. This method skips that shortcut and issues a conditional
    /// request, returning the cached body on `304 Not Modified`.
    pub async fn revalidate_crate_index(
        &self,
        name: &str,
    ) -> Result<Vec<IndexVersion>, RegistryError> {
        let path = crate_index_path(name)?;
        let url = format!("{}/{path}", self.http_url);
        let body = self.fetch_cached_with(&path, &url, name, false).await?;
        parse_index(&body, name)
    }

    async fn fetch_cached(
        &self,
        key: &str,
        url: &str,
        label: &str,
    ) -> Result<Vec<u8>, RegistryError> {
        self.fetch_cached_with(key, url, label, true).await
    }

    async fn fetch_cached_with(
        &self,
        key: &str,
        url: &str,
        label: &str,
        allow_fresh: bool,
    ) -> Result<Vec<u8>, RegistryError> {
        let cached = self.cached(key).await?;
        if self.options.offline {
            return cached
                .map(|entry| entry.body)
                .ok_or_else(|| RegistryError::Offline {
                    name: label.to_owned(),
                });
        }
        if allow_fresh
            && let Some(entry) = &cached
            && entry.is_fresh(INDEX_FRESHNESS)
        {
            return Ok(entry.body.clone());
        }

        let mut request = self.client.get(url);
        if let Some(entry) = &cached {
            if let Some(etag) = &entry.etag {
                request = request.header(IF_NONE_MATCH, etag);
            }
            if let Some(last_modified) = &entry.last_modified {
                request = request.header(IF_MODIFIED_SINCE, last_modified);
            }
        }
        let response = request
            .send()
            .await
            .map_err(|source| RegistryError::Transport {
                url: url.to_owned(),
                source,
            })?;

        match response.status() {
            StatusCode::OK => {
                let etag = header_value(response.headers().get(ETAG));
                let last_modified = header_value(response.headers().get(LAST_MODIFIED));
                let body = response
                    .bytes()
                    .await
                    .map_err(|source| RegistryError::Transport {
                        url: url.to_owned(),
                        source,
                    })?;
                self.store(key, &body, etag.as_deref(), last_modified.as_deref())
                    .await?;
                Ok(body.to_vec())
            }
            StatusCode::NOT_MODIFIED => {
                cached
                    .map(|entry| entry.body)
                    .ok_or_else(|| RegistryError::InvalidIndex {
                        name: label.to_owned(),
                        reason: "server returned 304 without a cached response".to_owned(),
                    })
            }
            StatusCode::NOT_FOUND => Err(RegistryError::NotFound {
                name: label.to_owned(),
            }),
            status => Err(RegistryError::Http {
                url: url.to_owned(),
                status: status.as_u16(),
            }),
        }
    }
}

fn header_value(value: Option<&reqwest::header::HeaderValue>) -> Option<String> {
    value
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

#[async_trait]
impl RegistryBackend for SparseHttpRegistry {
    async fn get_config(&self) -> Result<RegistryConfig, RegistryError> {
        let key = "config.json";
        let url = format!("{}/config.json", self.http_url);
        let body = self.fetch_cached(key, &url, key).await?;
        parse_config_json(&body, &self.options.index_url)
    }

    async fn fetch_crate_index(&self, name: &str) -> Result<Vec<IndexVersion>, RegistryError> {
        let path = crate_index_path(name)?;
        let url = format!("{}/{path}", self.http_url);
        let body = self.fetch_cached(&path, &url, name).await?;
        parse_index(&body, name)
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, RegistryError> {
        if self.options.offline {
            return Err(RegistryError::Offline {
                name: "search".to_owned(),
            });
        }
        let config = self.get_config().await?;
        let mut url = reqwest::Url::parse(&format!("{}/api/v1/crates", config.api_base)).map_err(
            |source| RegistryError::InvalidIndex {
                name: "search API".to_owned(),
                reason: source.to_string(),
            },
        )?;
        url.query_pairs_mut()
            .append_pair("q", query)
            .append_pair("per_page", &limit.to_string());
        let url = url.to_string();
        let response =
            self.client
                .get(&url)
                .send()
                .await
                .map_err(|source| RegistryError::Transport {
                    url: url.clone(),
                    source,
                })?;
        if response.status() != StatusCode::OK {
            return Err(RegistryError::Http {
                url,
                status: response.status().as_u16(),
            });
        }
        let body = response
            .bytes()
            .await
            .map_err(|source| RegistryError::Transport {
                url: url.clone(),
                source,
            })?;
        parse_search_response(&body)
    }

    async fn download_url(
        &self,
        name: &str,
        version: &str,
        checksum: &str,
    ) -> Result<String, RegistryError> {
        let config = self.get_config().await?;
        config.download_url(name, version, checksum)
    }
}
