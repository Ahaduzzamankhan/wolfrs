//! Cargo-compatible sparse HTTP registry client.
//!
//! This crate introduces the replaceable [`RegistryBackend`] boundary and the
//! default [`SparseHttpRegistry`] transport implementing the `sparse+https`
//! crates.io protocol. The transport resolves `config.json`, applies Cargo
//! `dl` template expansion, validates index JSON strictly, caches responses
//! with `ETag`/`Last-Modified`, honors `304 Not Modified`, and offers a
//! read-only `--offline` cache mode. HTTPS is required except for an explicitly
//! allowed localhost test registry, and a scoped registry never falls back to
//! `crates.io`.

pub mod backend;
pub mod cache;
pub mod error;
pub mod index;
pub mod model;
pub mod sparse;

pub use backend::RegistryBackend;
pub use cache::{CacheEntry, IndexCache};
pub use error::{
    CRATE_NOT_FOUND, INSECURE_TRANSPORT, INVALID_INDEX, OFFLINE_MISS, REGISTRY_IO,
    REGISTRY_NETWORK, RegistryError,
};
pub use index::{
    MAX_INDEX_BODY_BYTES, MAX_INDEX_LINE_BYTES, cache_key, crate_index_path, expand_dl_template,
    http_index_url, parse_config_json, parse_index, parse_index_line, validate_index_url,
};
pub use model::{
    CrateInfo, DEFAULT_API_BASE, DEFAULT_SPARSE_URL, IndexDependency, IndexVersion, RegistryConfig,
    RegistryOptions, SearchResult, parse_search_response,
};
pub use sparse::SparseHttpRegistry;
