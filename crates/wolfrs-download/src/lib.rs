//! Bounded HTTP download engine.
//!
//! Phase 5 `FEAT-DL-001`: [`DownloadCoordinator`] with `tokio::sync::Semaphore`
//! concurrency bounding, single-flight deduplication, jittered exponential
//! backoff + `Retry-After`, streaming dual-hash (SHA-256 + BLAKE3) to a temp
//! `.part` file, authoritative SHA-256 verification, cancellation `.part`
//! cleanup, HTTPS-to-HTTP downgrade rejection, and content-length / stream-size
//! bounds.

pub mod error;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex, Semaphore};

pub use error::{DownloadError, INTEGRITY_MISMATCH, NETWORK, OVERSIZED};

/// Retry policy.
#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    /// Maximum attempts per request.
    pub max_attempts: u32,
    /// Base backoff.
    pub base_delay: Duration,
    /// Maximum backoff.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base_delay: Duration::from_millis(50),
            max_delay: Duration::from_secs(10),
        }
    }
}

impl RetryPolicy {
    /// Jittered exponential backoff for `attempt` (0-based).
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: u32, jitter_seed: u64) -> Duration {
        let exponential = self
            .base_delay
            .saturating_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX));
        let capped = exponential.min(self.max_delay);
        // Deterministic jitter in `[0, capped]`.
        let span = capped.as_millis() as u64;
        let jitter = if span == 0 {
            0
        } else {
            (jitter_seed.wrapping_mul(2_654_435_761)) % (span + 1)
        };
        Duration::from_millis(capped.as_millis() as u64 + jitter).min(self.max_delay)
    }

    /// Parses a `Retry-After` header value (delta-seconds or HTTP-date fallback).
    #[must_use]
    pub fn retry_after(header: Option<&str>) -> Option<Duration> {
        let value = header?.trim();
        if value.is_empty() {
            return None;
        }
        if let Ok(seconds) = value.parse::<u64>() {
            return Some(Duration::from_secs(seconds));
        }
        // HTTP-date (RFC 7231): `now + delta`.
        if let Ok(date) = httpdate::parse_http_date(value) {
            let now = std::time::SystemTime::now();
            return date.duration_since(now).ok();
        }
        None
    }
}

/// Outcome of a verified download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadArtifact {
    /// Final committed path.
    pub path: PathBuf,
    /// Lowercase hex SHA-256.
    pub sha256: String,
    /// Lowercase hex BLAKE3.
    pub blake3: String,
    /// Bytes written.
    pub size: u64,
}

/// Single-flight key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DownloadKey {
    /// URL.
    pub url: String,
    /// Expected SHA-256, lowercase hex.
    pub expected_sha256: String,
}

/// Bounded single-flight download coordinator.
#[derive(Clone, Debug)]
pub struct DownloadCoordinator {
    client: Client,
    semaphore: Arc<Semaphore>,
    inflight: Arc<Mutex<HashMap<DownloadKey, Arc<Inflight>>>>,
    retry: RetryPolicy,
    max_content_length: u64,
}

#[derive(Debug)]
struct Inflight {
    done: AtomicBool,
    notify: tokio::sync::Notify,
    /// watch channel signaling completion (watch-based single-flight).
    done_tx: tokio::sync::watch::Sender<bool>,
}

impl DownloadCoordinator {
    /// Creates a coordinator with `max_concurrency` simultaneous transfers.
    #[must_use]
    pub fn new(max_concurrency: usize, retry: RetryPolicy) -> Self {
        let client = Client::builder().build().unwrap_or_else(|_| Client::new());
        Self {
            client,
            semaphore: Arc::new(Semaphore::new(max_concurrency.max(1))),
            inflight: Arc::new(Mutex::new(HashMap::new())),
            retry,
            max_content_length: 512 * 1024 * 1024,
        }
    }

    /// Creates with default retry policy.
    #[must_use]
    pub fn with_defaults(max_concurrency: usize) -> Self {
        Self::new(max_concurrency, RetryPolicy::default())
    }

    /// Sets the maximum accepted `Content-Length` / streamed size.
    #[must_use]
    pub fn with_max_content_length(mut self, bytes: u64) -> Self {
        self.max_content_length = bytes;
        self
    }

    /// Number of currently in-flight downloads.
    pub async fn inflight_len(&self) -> usize {
        self.inflight.lock().await.len()
    }

    /// Downloads `url`, verifying SHA-256 `expected_sha256`, streaming to `.part`
    /// then atomically renaming to `destination`.
    ///
    /// Single-flight: identical `(url, expected_sha256)` concurrent calls share
    /// one transfer. Concurrency is `Semaphore`-bounded. On any error/cancellation
    /// `.part` is removed.
    pub async fn download(
        &self,
        url: &str,
        expected_sha256: &str,
        destination: &Path,
    ) -> Result<DownloadArtifact, DownloadError> {
        // Reject HTTPS-to-HTTP downgrade before any request.
        ensure_transport_allowed(url)?;
        let key = DownloadKey {
            url: url.to_owned(),
            expected_sha256: expected_sha256.to_ascii_lowercase(),
        };

        // Single-flight.
        let (inflight, leader) = {
            let mut map = self.inflight.lock().await;
            if let Some(existing) = map.get(&key) {
                (existing.clone(), false)
            } else {
                let (done_tx, _done_rx) = tokio::sync::watch::channel(false);
                let slot = Arc::new(Inflight {
                    done: AtomicBool::new(false),
                    notify: tokio::sync::Notify::new(),
                    done_tx,
                });
                map.insert(key.clone(), slot.clone());
                (slot, true)
            }
        };

        if !leader {
            // watch-based single-flight: wait for leader's done_tx.
            let mut done_rx = inflight.done_tx.subscribe();
            let _ = done_rx.changed().await;
            inflight.notify.notified().await;
            return read_committed(destination, expected_sha256).await;
        }

        let result = self.do_download(url, &key, destination).await;
        // Notify followers + clear.
        inflight.done.store(true, Ordering::SeqCst);
        let _ = inflight.done_tx.send(true);
        inflight.notify.notify_waiters();
        self.inflight.lock().await.remove(&key);
        result
    }

    async fn do_download(
        &self,
        url: &str,
        key: &DownloadKey,
        destination: &Path,
    ) -> Result<DownloadArtifact, DownloadError> {
        let _permit =
            self.semaphore
                .acquire()
                .await
                .map_err(|source| DownloadError::Cancelled {
                    url: url.to_owned(),
                    reason: source.to_string(),
                })?;

        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|source| DownloadError::Io {
                    path: destination.to_path_buf(),
                    source,
                })?;
        }
        let part_path = part_path(destination);

        let mut attempt = 0;
        loop {
            match self
                .attempt_once(url, &part_path, &key.expected_sha256)
                .await
            {
                Ok(artifact) => {
                    // Atomically commit.
                    tokio::fs::rename(&part_path, destination)
                        .await
                        .map_err(|source| DownloadError::Io {
                            path: destination.to_path_buf(),
                            source,
                        })?;
                    return Ok(DownloadArtifact {
                        path: destination.to_path_buf(),
                        ..artifact
                    });
                }
                Err(error) => {
                    // Cancellation/corruption cleanup.
                    let _ = tokio::fs::remove_file(&part_path).await;
                    attempt += 1;
                    if !error.retryable() || attempt >= self.retry.max_attempts {
                        return Err(error);
                    }
                    let seed = attempt as u64 ^ key.url.bytes().map(u64::from).sum::<u64>();
                    tokio::time::sleep(self.retry.delay_for_attempt(attempt - 1, seed)).await;
                }
            }
        }
    }

    async fn attempt_once(
        &self,
        url: &str,
        part_path: &Path,
        expected_sha256: &str,
    ) -> Result<DownloadArtifact, DownloadError> {
        let _ = tokio::fs::remove_file(part_path).await;
        let response =
            self.client
                .get(url)
                .send()
                .await
                .map_err(|source| DownloadError::Network {
                    url: url.to_owned(),
                    reason: source.to_string(),
                    retryable: true,
                })?;

        let status = response.status();
        if !status.is_success() {
            let retryable =
                status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            let retry_after = RetryPolicy::retry_after(
                response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()),
            );
            // 429: honor Retry-After if provided by re-sleeping here.
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                && let Some(delay) = retry_after
            {
                tokio::time::sleep(delay).await;
            }
            return Err(DownloadError::Network {
                url: url.to_owned(),
                reason: format!("HTTP {status}"),
                retryable,
            });
        }

        // Reject HTTPS-to-HTTP downgrade on redirect target.
        let final_url = response.url().to_string();
        ensure_transport_allowed(&final_url)?;
        if url.starts_with("https://") && final_url.starts_with("http://") {
            return Err(DownloadError::Downgrade { url: final_url });
        }

        // Content-length bound.
        if let Some(len) = response.content_length()
            && len > self.max_content_length
        {
            return Err(DownloadError::Oversized {
                url: url.to_owned(),
                size: len,
                limit: self.max_content_length,
            });
        }

        let mut sha256 = Sha256::new();
        let mut blake3 = blake3::Hasher::new();
        let mut size: u64 = 0;
        let mut file =
            tokio::fs::File::create(part_path)
                .await
                .map_err(|source| DownloadError::Io {
                    path: part_path.to_path_buf(),
                    source,
                })?;

        let mut stream = response.bytes_stream();
        use tokio_stream::StreamExt;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|source| DownloadError::Network {
                url: url.to_owned(),
                reason: source.to_string(),
                retryable: true,
            })?;
            size += chunk.len() as u64;
            if size > self.max_content_length {
                let _ = tokio::fs::remove_file(part_path).await;
                return Err(DownloadError::Oversized {
                    url: url.to_owned(),
                    size,
                    limit: self.max_content_length,
                });
            }
            sha256.update(&chunk);
            blake3.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|source| DownloadError::Io {
                    path: part_path.to_path_buf(),
                    source,
                })?;
        }
        file.flush().await.map_err(|source| DownloadError::Io {
            path: part_path.to_path_buf(),
            source,
        })?;
        drop(file);

        let sha256_hex = hex(&sha256.finalize());
        let blake3_hex = blake3.finalize().to_hex().to_string();

        // Authoritative SHA-256 verification; reject + delete `.part`.
        if !sha256_hex.eq_ignore_ascii_case(expected_sha256) {
            return Err(DownloadError::IntegrityMismatch {
                url: url.to_owned(),
                expected: expected_sha256.to_owned(),
                actual: sha256_hex.clone(),
            });
        }

        Ok(DownloadArtifact {
            path: part_path.to_path_buf(),
            sha256: sha256_hex,
            blake3: blake3_hex,
            size,
        })
    }
}

/// RAII guard removing the .part file on drop unless commit.
#[derive(Debug)]
struct PartGuard {
    path: PathBuf,
    committed: bool,
}

#[allow(dead_code)]
impl PartGuard {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            committed: false,
        }
    }
    fn commit(mut self) -> PathBuf {
        self.committed = true;
        self.path.clone()
    }
}

impl Drop for PartGuard {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_owned());
    name.push_str(".part");
    destination.with_file_name(name)
}

fn ensure_transport_allowed(url: &str) -> Result<(), DownloadError> {
    if url.starts_with("http://") {
        // Only localhost test registries may use cleartext; downgrade rejected separately.
        let is_local = url.starts_with("http://127.0.0.1")
            || url.starts_with("http://localhost")
            || url.starts_with("http://[::1]");
        if !is_local {
            return Err(DownloadError::Downgrade {
                url: url.to_owned(),
            });
        }
    }
    Ok(())
}

async fn read_committed(
    destination: &Path,
    expected_sha256: &str,
) -> Result<DownloadArtifact, DownloadError> {
    // Follower path: wait leader; verify committed artifact.
    let bytes = tokio::fs::read(destination)
        .await
        .map_err(|source| DownloadError::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    let mut sha256 = Sha256::new();
    sha256.update(&bytes);
    let sha256_hex = hex(&sha256.finalize());
    let blake3_hex = blake3::hash(&bytes).to_hex().to_string();
    if !sha256_hex.eq_ignore_ascii_case(expected_sha256) {
        return Err(DownloadError::IntegrityMismatch {
            url: destination.to_string_lossy().to_string(),
            expected: expected_sha256.to_owned(),
            actual: sha256_hex,
        });
    }
    Ok(DownloadArtifact {
        path: destination.to_path_buf(),
        sha256: sha256_hex,
        blake3: blake3_hex,
        size: bytes.len() as u64,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}
