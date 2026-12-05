//! Bounded HTTP download engine.
//!
//! Phase 5 `FEAT-DL-001`: [`DownloadCoordinator`] with `tokio::sync::Semaphore`
//! concurrency bounding, single-flight deduplication, jittered exponential
//! backoff + `Retry-After`, streaming dual-hash (SHA-256 + BLAKE3) to a temp
//! `.part` file, authoritative SHA-256 verification, cancellation `.part`
//! cleanup, HTTPS-to-HTTP downgrade rejection, and content-length / stream-size
//! bounds. A [`tokio_util::sync::CancellationToken`] aborts transfers without
//! leaking `.part` files, custom PEM roots extend the platform trust store, and
//! redirect hops are validated before any request leaves the machine.
//!
//! Single-flight semantics: concurrent calls with the same
//! [`DownloadKey`] share one transfer. Followers wait on a `watch` channel that
//! stores the leader's terminal outcome (committed path or failure reason), so
//! a follower that arrives after completion still observes the result instead
//! of waiting forever. Each follower yields the artifact at its own
//! destination, copying the leader's verified file when the paths differ.

pub mod error;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;

pub use error::{DownloadError, INTEGRITY_MISMATCH, NETWORK, OVERSIZED};

/// Read chunk size used when re-hashing a committed artifact.
const HASH_CHUNK: usize = 64 * 1024;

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

/// Terminal state shared with followers through a `watch` channel.
#[derive(Clone, Debug)]
enum SharedOutcome {
    /// The leader is still transferring.
    Running,
    /// The leader finished; carries the committed path or a failure reason.
    Done(Result<PathBuf, String>),
}

#[derive(Debug)]
struct Inflight {
    /// Terminal outcome for followers, including the leader's committed path.
    outcome: watch::Sender<SharedOutcome>,
}

/// Bounded single-flight download coordinator.
#[derive(Clone, Debug)]
pub struct DownloadCoordinator {
    client: Client,
    semaphore: Arc<Semaphore>,
    inflight: Arc<Mutex<HashMap<DownloadKey, Arc<Inflight>>>>,
    retry: RetryPolicy,
    max_content_length: u64,
    read_timeout: Duration,
    shutdown: CancellationToken,
    http2_prior_knowledge: bool,
    root_certificates: Vec<Vec<u8>>,
}

impl DownloadCoordinator {
    /// Creates a coordinator with `max_concurrency` simultaneous transfers.
    #[must_use]
    pub fn new(max_concurrency: usize, retry: RetryPolicy) -> Self {
        let client = client_builder().build().unwrap_or_else(|_| Client::new());
        Self {
            client,
            semaphore: Arc::new(Semaphore::new(max_concurrency.max(1))),
            inflight: Arc::new(Mutex::new(HashMap::new())),
            retry,
            max_content_length: 512 * 1024 * 1024,
            read_timeout: Duration::from_secs(60),
            shutdown: CancellationToken::new(),
            http2_prior_knowledge: false,
            root_certificates: Vec::new(),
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

    /// Sets the per-read idle timeout; a stalled stream is retried, never hung.
    #[must_use]
    pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    /// Shares a cancellation token; cancelling it aborts this coordinator's
    /// transfers and pending retries, removing any `.part` files.
    #[must_use]
    pub fn with_cancellation_token(mut self, token: CancellationToken) -> Self {
        self.shutdown = token;
        self
    }

    /// Returns a handle that cancels every transfer started by this coordinator.
    #[must_use]
    pub fn cancellation_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Cancels all in-flight and queued transfers.
    pub fn cancel(&self) {
        self.shutdown.cancel();
    }

    /// Adds a PEM-encoded root certificate on top of the platform trust store.
    ///
    /// Use this for private registries with an internal CA.
    pub fn with_root_certificate_pem(mut self, pem: &[u8]) -> Result<Self, DownloadError> {
        // `reqwest`'s PEM reader is lenient about trailing or non-PEM bytes, so
        // require an actual certificate block before accepting the input.
        if !contains_certificate_block(pem) {
            return Err(DownloadError::Tls {
                reason: "PEM input contains no CERTIFICATE block".to_owned(),
            });
        }
        reqwest::Certificate::from_pem(pem).map_err(tls_error)?;
        self.root_certificates.push(pem.to_vec());
        self.rebuild_client()?;
        Ok(self)
    }

    /// Negotiates HTTP/2 without TLS (h2c), for loopback registries and tests.
    ///
    /// HTTPS connections already offer `h2` through ALPN.
    pub fn with_http2_prior_knowledge(mut self) -> Result<Self, DownloadError> {
        self.http2_prior_knowledge = true;
        self.rebuild_client()?;
        Ok(self)
    }

    fn rebuild_client(&mut self) -> Result<(), DownloadError> {
        let mut builder = client_builder();
        if self.http2_prior_knowledge {
            builder = builder.http2_prior_knowledge();
        }
        for pem in &self.root_certificates {
            let certificate = reqwest::Certificate::from_pem(pem).map_err(tls_error)?;
            builder = builder.add_root_certificate(certificate);
        }
        self.client = builder.build().map_err(tls_error)?;
        Ok(())
    }

    /// Number of currently in-flight downloads.
    pub async fn inflight_len(&self) -> usize {
        self.lock_inflight().len()
    }

    fn lock_inflight(&self) -> MutexGuard<'_, HashMap<DownloadKey, Arc<Inflight>>> {
        // A poisoned lock still guards a consistent map: recover it rather than
        // panicking in production.
        match self.inflight.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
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
        validate_url_transport(url)?;
        if self.shutdown.is_cancelled() {
            return Err(cancelled(url));
        }
        let key = DownloadKey {
            url: url.to_owned(),
            expected_sha256: expected_sha256.to_ascii_lowercase(),
        };

        // Cache hit: an already committed, verified artifact needs no transfer.
        if destination.is_file()
            && let Ok(artifact) = hash_committed(destination, expected_sha256).await
        {
            return Ok(artifact);
        }

        // Single-flight registration.
        let (slot, leader) = {
            let mut map = self.lock_inflight();
            if let Some(existing) = map.get(&key) {
                (existing.clone(), false)
            } else {
                let (outcome, _receiver) = watch::channel(SharedOutcome::Running);
                let slot = Arc::new(Inflight { outcome });
                map.insert(key.clone(), slot.clone());
                (slot, true)
            }
        };

        if !leader {
            return follow(&slot, url, expected_sha256, destination, &self.shutdown).await;
        }

        // Removing the entry on drop covers cancellation (the future being
        // dropped) as well as normal completion, so followers never wait on a
        // leader that will not report.
        let _registration = Registration {
            inflight: self.inflight.clone(),
            key: key.clone(),
            slot: slot.clone(),
        };

        let result = self.do_download(url, &key, destination).await;
        let outcome = match &result {
            Ok(artifact) => Ok(artifact.path.clone()),
            Err(error) => Err(error.to_string()),
        };
        let _ = slot.outcome.send_replace(SharedOutcome::Done(outcome));
        result
    }

    async fn do_download(
        &self,
        url: &str,
        key: &DownloadKey,
        destination: &Path,
    ) -> Result<DownloadArtifact, DownloadError> {
        let _permit = tokio::select! {
            biased;
            _ = self.shutdown.cancelled() => return Err(cancelled(url)),
            permit = self.semaphore.acquire() => permit.map_err(|source| {
                DownloadError::Cancelled {
                    url: url.to_owned(),
                    reason: source.to_string(),
                }
            })?,
        };

        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|source| DownloadError::Io {
                    path: destination.to_path_buf(),
                    source,
                })?;
        }
        let part_path = part_path(destination);
        // RAII cleanup: an error return, an early `?`, or a dropped future all
        // unlink the partial file.
        let guard = PartGuard::new(part_path.clone());

        let mut attempt = 0;
        loop {
            match self
                .attempt_once(url, &part_path, &key.expected_sha256)
                .await
            {
                Ok(artifact) => {
                    tokio::fs::rename(&part_path, destination)
                        .await
                        .map_err(|source| DownloadError::Io {
                            path: destination.to_path_buf(),
                            source,
                        })?;
                    guard.commit();
                    return Ok(DownloadArtifact {
                        path: destination.to_path_buf(),
                        ..artifact
                    });
                }
                Err(error) => {
                    // Cancellation/corruption cleanup before a possible retry.
                    let _ = tokio::fs::remove_file(&part_path).await;
                    attempt += 1;
                    if !error.retryable() || attempt >= self.retry.max_attempts {
                        return Err(error);
                    }
                    let seed = attempt as u64 ^ key.url.bytes().map(u64::from).sum::<u64>();
                    tokio::select! {
                        biased;
                        _ = self.shutdown.cancelled() => return Err(cancelled(url)),
                        () = tokio::time::sleep(self.retry.delay_for_attempt(attempt - 1, seed)) => {}
                    }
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
        // Inner guard removes the partial file on every early return below; it
        // is disarmed only after the SHA-256 matches.
        let guard = PartGuard::new(part_path.to_path_buf());
        // Headers are bounded by the same idle budget as body reads so a peer
        // that accepts the connection and never answers cannot stall the run.
        let response = tokio::select! {
            biased;
            _ = self.shutdown.cancelled() => return Err(cancelled(url)),
            result = tokio::time::timeout(self.read_timeout, self.client.get(url).send()) => {
                result
                    .map_err(|_| DownloadError::Network {
                        url: url.to_owned(),
                        reason: "timeout waiting for response headers".to_owned(),
                        retryable: true,
                    })?
                    .map_err(|source| DownloadError::Network {
                        url: url.to_owned(),
                        reason: source.to_string(),
                        retryable: true,
                    })?
            }
        };

        let status = response.status();
        // The client stops redirects that would leave the validated transport;
        // turn such a stop into a precise downgrade error.
        if status.is_redirection() {
            let target = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| response.url().join(value).ok());
            if let Some(target) = target
                && validate_url_transport(target.as_str()).is_err()
            {
                return Err(DownloadError::Downgrade {
                    url: target.to_string(),
                });
            }
        }
        if !status.is_success() {
            let retryable =
                status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            let retry_after = RetryPolicy::retry_after(
                response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok()),
            );
            // 429: honor Retry-After before the caller applies its own backoff.
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                && let Some(delay) = retry_after
            {
                tokio::select! {
                    biased;
                    _ = self.shutdown.cancelled() => return Err(cancelled(url)),
                    () = tokio::time::sleep(delay) => {}
                }
            }
            return Err(DownloadError::Network {
                url: url.to_owned(),
                reason: format!("HTTP {status}"),
                retryable,
            });
        }

        // Reject HTTPS-to-HTTP downgrade on the redirect target.
        let final_url = response.url().to_string();
        validate_url_transport(&final_url)?;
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
        loop {
            let chunk = tokio::select! {
                biased;
                _ = self.shutdown.cancelled() => return Err(cancelled(url)),
                result = tokio::time::timeout(self.read_timeout, stream.next()) => result
                    .map_err(|_| DownloadError::Network {
                        url: url.to_owned(),
                        reason: "read timeout while streaming body".to_owned(),
                        retryable: true,
                    })?,
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk.map_err(|source| DownloadError::Network {
                url: url.to_owned(),
                reason: source.to_string(),
                retryable: true,
            })?;
            size += chunk.len() as u64;
            if size > self.max_content_length {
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
        // Durability before the rename makes the commit atomic across crashes.
        file.sync_all().await.map_err(|source| DownloadError::Io {
            path: part_path.to_path_buf(),
            source,
        })?;
        drop(file);

        let sha256_hex = hex(&sha256.finalize());
        let blake3_hex = blake3.finalize().to_hex().to_string();

        // Authoritative SHA-256 verification; reject and let the caller unlink.
        if !sha256_hex.eq_ignore_ascii_case(expected_sha256) {
            return Err(DownloadError::IntegrityMismatch {
                url: url.to_owned(),
                expected: expected_sha256.to_owned(),
                actual: sha256_hex.clone(),
            });
        }

        guard.commit();
        Ok(DownloadArtifact {
            path: part_path.to_path_buf(),
            sha256: sha256_hex,
            blake3: blake3_hex,
            size,
        })
    }
}

/// Base client: timeouts plus a redirect policy that refuses hops the transport
/// policy forbids, so a cleartext redirect is never actually requested.
fn client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if validate_url_transport(attempt.url().as_str()).is_ok() {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
}

fn contains_certificate_block(pem: &[u8]) -> bool {
    const MARKER: &[u8] = b"-----BEGIN CERTIFICATE-----";
    pem.windows(MARKER.len()).any(|window| window == MARKER)
}

fn tls_error(source: impl std::fmt::Display) -> DownloadError {
    DownloadError::Tls {
        reason: source.to_string(),
    }
}

fn cancelled(url: &str) -> DownloadError {
    DownloadError::Cancelled {
        url: url.to_owned(),
        reason: "cancellation token triggered".to_owned(),
    }
}

/// Removes the in-flight entry when the leader future ends, however it ends.
#[derive(Debug)]
struct Registration {
    inflight: Arc<Mutex<HashMap<DownloadKey, Arc<Inflight>>>>,
    key: DownloadKey,
    slot: Arc<Inflight>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let mut map = match self.inflight.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        // Only remove our own registration; a later leader may have replaced it.
        if map
            .get(&self.key)
            .is_some_and(|existing| Arc::ptr_eq(existing, &self.slot))
        {
            map.remove(&self.key);
        }
    }
}

/// Waits for the leader's terminal outcome and materialises the follower's copy.
async fn follow(
    slot: &Inflight,
    url: &str,
    expected_sha256: &str,
    destination: &Path,
    shutdown: &CancellationToken,
) -> Result<DownloadArtifact, DownloadError> {
    let mut receiver = slot.outcome.subscribe();
    loop {
        let state = receiver.borrow_and_update().clone();
        match state {
            SharedOutcome::Running => {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => return Err(cancelled(url)),
                    changed = receiver.changed() => {
                        changed.map_err(|_| DownloadError::Network {
                            url: url.to_owned(),
                            reason: "shared download ended without a result".to_owned(),
                            retryable: true,
                        })?;
                    }
                }
            }
            SharedOutcome::Done(Ok(committed)) => {
                return materialise(&committed, destination, expected_sha256).await;
            }
            SharedOutcome::Done(Err(reason)) => {
                return Err(DownloadError::Network {
                    url: url.to_owned(),
                    reason: format!("shared download failed: {reason}"),
                    retryable: false,
                });
            }
        }
    }
}

/// Produces the follower's verified artifact, reusing the leader's file when the
/// destinations differ.
async fn materialise(
    committed: &Path,
    destination: &Path,
    expected_sha256: &str,
) -> Result<DownloadArtifact, DownloadError> {
    if committed != destination {
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|source| DownloadError::Io {
                    path: destination.to_path_buf(),
                    source,
                })?;
        }
        tokio::fs::copy(committed, destination)
            .await
            .map_err(|source| DownloadError::Io {
                path: destination.to_path_buf(),
                source,
            })?;
    }
    hash_committed(destination, expected_sha256).await
}

/// RAII guard removing the `.part` file on drop unless committed.
#[derive(Debug)]
struct PartGuard {
    path: PathBuf,
    committed: bool,
}

impl PartGuard {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            committed: false,
        }
    }

    fn commit(mut self) {
        self.committed = true;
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

/// Rejects cleartext transport for non-loopback hosts.
///
/// HTTPS everywhere except loopback, so tests and local registries work while
/// real artifacts can never be fetched over plain HTTP.
pub fn validate_url_transport(url: &str) -> Result<(), DownloadError> {
    if url.starts_with("http://") {
        // Only loopback test registries may use cleartext; downgrades are
        // rejected separately.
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

/// Streams a committed file through both hashers and verifies SHA-256.
async fn hash_committed(
    path: &Path,
    expected_sha256: &str,
) -> Result<DownloadArtifact, DownloadError> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|source| DownloadError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let mut sha256 = Sha256::new();
    let mut blake3 = blake3::Hasher::new();
    let mut size: u64 = 0;
    let mut buffer = vec![0u8; HASH_CHUNK];
    loop {
        let read = tokio::io::AsyncReadExt::read(&mut file, &mut buffer)
            .await
            .map_err(|source| DownloadError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        size += read as u64;
        sha256.update(chunk);
        blake3.update(chunk);
    }
    let sha256_hex = hex(&sha256.finalize());
    let blake3_hex = blake3.finalize().to_hex().to_string();
    if !sha256_hex.eq_ignore_ascii_case(expected_sha256) {
        return Err(DownloadError::IntegrityMismatch {
            url: path.to_string_lossy().into_owned(),
            expected: expected_sha256.to_owned(),
            actual: sha256_hex,
        });
    }
    Ok(DownloadArtifact {
        path: path.to_path_buf(),
        sha256: sha256_hex,
        blake3: blake3_hex,
        size,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}
