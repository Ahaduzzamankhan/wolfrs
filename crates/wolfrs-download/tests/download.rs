//! Download engine tests: backoff, dual-hash, single-flight, fault injection.

#![allow(clippy::expect_used)]

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use wolfrs_download::{DownloadCoordinator, DownloadError, RetryPolicy};

/// Minimal HTTP/1.1 fault-injecting server. `respond` receives the 0-based
/// request index and returns the raw response bytes.
struct MockServer {
    base_url: String,
    requests: Arc<AtomicUsize>,
}

impl MockServer {
    fn new<F>(respond: F) -> Self
    where
        F: Fn(usize) -> Vec<u8> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let index = counter.fetch_add(1, Ordering::SeqCst);
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer);
                let response = respond(index);
                let _ = stream.write_all(&response);
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            requests,
        }
    }

    fn url(&self) -> String {
        self.base_url.clone()
    }

    fn count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

fn ok_response(body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

fn status_response(status: &str, extra_headers: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n{extra_headers}Connection: close\r\n\r\n")
        .into_bytes()
}

/// Headers announcing a body that is then truncated by closing the stream.
fn truncated_response(declared: usize, partial: &[u8]) -> Vec<u8> {
    let mut response =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n")
            .into_bytes();
    response.extend_from_slice(partial);
    response
}

#[test]
fn backoff_and_retry_after_math() {
    let policy = RetryPolicy::default();
    assert!(policy.delay_for_attempt(0, 0) <= policy.max_delay);
    assert!(policy.delay_for_attempt(10, 1) <= policy.max_delay);
    assert_eq!(
        RetryPolicy::retry_after(Some("3")),
        Some(Duration::from_secs(3))
    );
    assert_eq!(RetryPolicy::retry_after(Some("nope")), None);
    assert_eq!(RetryPolicy::retry_after(None), None);
}

#[test]
fn retry_after_http_date_is_parsed() {
    let future = std::time::SystemTime::now() + Duration::from_secs(120);
    let header = httpdate::fmt_http_date(future);
    let parsed = RetryPolicy::retry_after(Some(&header));
    assert!(parsed.is_some_and(|delay| delay.as_secs() >= 60 && delay.as_secs() <= 130));
}

#[tokio::test]
async fn sha256_mismatch_is_rejected_and_part_removed() {
    let server = MockServer::new(|_| ok_response(b"hello"));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(4);
    let result = coordinator
        .download(&server.url(), &"0".repeat(64), &destination)
        .await;
    assert!(matches!(
        result,
        Err(DownloadError::IntegrityMismatch { .. })
    ));
    assert!(!destination.exists());
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn single_corrupted_byte_is_never_committed() {
    let good = b"wolfrs integrity payload";
    let mut corrupted = good.to_vec();
    corrupted[3] ^= 0xff;
    let server = MockServer::new(move |_| ok_response(&corrupted));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(4);
    let result = coordinator
        .download(&server.url(), &sha256_hex(good), &destination)
        .await;
    assert!(matches!(
        result,
        Err(DownloadError::IntegrityMismatch { .. })
    ));
    assert!(!destination.exists());
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn verified_download_streams_dual_hash() {
    let body = b"wolfrs download payload";
    let server = MockServer::new(|_| ok_response(body));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let sha = sha256_hex(body);
    let coordinator = DownloadCoordinator::with_defaults(4);
    let artifact = coordinator
        .download(&server.url(), &sha, &destination)
        .await
        .expect("download");
    assert!(artifact.path.exists());
    assert_eq!(artifact.size, body.len() as u64);
    assert_eq!(artifact.sha256, sha);
    assert_eq!(artifact.blake3, blake3_hex(body));
    assert_eq!(coordinator.inflight_len().await, 0);
}

#[tokio::test]
async fn committed_artifact_is_reused_without_a_request() {
    let body = b"already here";
    let server = MockServer::new(|_| ok_response(body));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    std::fs::write(&destination, body).expect("seed");
    let coordinator = DownloadCoordinator::with_defaults(4);
    let artifact = coordinator
        .download(&server.url(), &sha256_hex(body), &destination)
        .await
        .expect("cache hit");
    assert_eq!(artifact.size, body.len() as u64);
    assert_eq!(server.count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_concurrent_requests_trigger_one_get() {
    let body = b"same artifact";
    let server = MockServer::new(|_| {
        // Hold the transfer briefly so the followers join the leader.
        std::thread::sleep(Duration::from_millis(50));
        ok_response(body)
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = Arc::new(directory.path().join("artifact.bin"));
    let coordinator = DownloadCoordinator::with_defaults(8);
    let url = Arc::new(server.url());
    let sha = Arc::new(sha256_hex(body));

    let mut handles = Vec::new();
    for _ in 0..50 {
        let coordinator = coordinator.clone();
        let url = url.clone();
        let sha = sha.clone();
        let destination = destination.clone();
        handles.push(tokio::spawn(async move {
            coordinator.download(&url, &sha, &destination).await
        }));
    }
    for handle in handles {
        handle.await.expect("join").expect("shared download");
    }
    assert_eq!(
        server.count(),
        1,
        "single-flight must issue exactly one GET"
    );
    assert_eq!(coordinator.inflight_len().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn followers_receive_their_own_destination() {
    let body = b"fanned out";
    let server = MockServer::new(|_| {
        std::thread::sleep(Duration::from_millis(30));
        ok_response(body)
    });
    let directory = tempfile::tempdir().expect("tmp");
    let coordinator = DownloadCoordinator::with_defaults(8);
    let url = Arc::new(server.url());
    let sha = Arc::new(sha256_hex(body));
    let root = Arc::new(directory.path().to_path_buf());

    let mut handles = Vec::new();
    for index in 0..8 {
        let coordinator = coordinator.clone();
        let url = url.clone();
        let sha = sha.clone();
        let root = root.clone();
        handles.push(tokio::spawn(async move {
            let destination = root.join(format!("artifact-{index}.bin"));
            coordinator.download(&url, &sha, &destination).await
        }));
    }
    for handle in handles {
        handle.await.expect("join").expect("follower");
    }
    for index in 0..8 {
        let path = root.join(format!("artifact-{index}.bin"));
        assert_eq!(std::fs::read(path).expect("read"), body);
    }
    assert_eq!(server.count(), 1);
}

#[tokio::test]
async fn rate_limited_transfer_retries_after_retry_after() {
    let body = b"throttled";
    let server = MockServer::new(move |index| {
        if index == 0 {
            status_response("429 Too Many Requests", "Retry-After: 0\r\n")
        } else {
            ok_response(body)
        }
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(2);
    let artifact = coordinator
        .download(&server.url(), &sha256_hex(body), &destination)
        .await
        .expect("retry after 429");
    assert_eq!(artifact.size, body.len() as u64);
    assert_eq!(server.count(), 2);
}

#[tokio::test]
async fn server_error_is_retried() {
    let body = b"recovered";
    let server = MockServer::new(move |index| {
        if index == 0 {
            status_response("503 Service Unavailable", "")
        } else {
            ok_response(body)
        }
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(2);
    coordinator
        .download(&server.url(), &sha256_hex(body), &destination)
        .await
        .expect("retry after 503");
    assert_eq!(server.count(), 2);
}

#[tokio::test]
async fn truncated_stream_retries_then_fails_cleanly() {
    let server = MockServer::new(|_| truncated_response(64, b"short"));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let retry = RetryPolicy {
        max_attempts: 2,
        base_delay: Duration::from_millis(5),
        max_delay: Duration::from_millis(20),
    };
    let coordinator = DownloadCoordinator::new(2, retry)
        .with_max_content_length(1024)
        .with_read_timeout(Duration::from_secs(2));
    let result = coordinator
        .download(&server.url(), &"a".repeat(64), &destination)
        .await;
    assert!(matches!(result, Err(DownloadError::Network { .. })));
    assert_eq!(server.count(), 2);
    assert!(!destination.exists());
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn stalled_stream_times_out_instead_of_hanging() {
    let server = MockServer::new(|_| {
        std::thread::sleep(Duration::from_secs(5));
        truncated_response(1024, b"")
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator =
        DownloadCoordinator::with_defaults(1).with_read_timeout(Duration::from_millis(150));
    let started = Instant::now();
    let result = coordinator
        .download(&server.url(), &"b".repeat(64), &destination)
        .await;
    assert!(matches!(result, Err(DownloadError::Network { .. })));
    assert!(started.elapsed() < Duration::from_secs(4));
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn oversized_content_length_is_rejected_and_part_removed() {
    let server = MockServer::new(|_| truncated_response(99_999_999, b"X"));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(4).with_max_content_length(1024);
    let result = coordinator
        .download(&server.url(), &"0".repeat(64), &destination)
        .await;
    assert!(matches!(result, Err(DownloadError::Oversized { .. })));
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_removes_part_and_registration() {
    // Stall mid-body so the future is genuinely cancelled while streaming.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4096\r\nConnection: close\r\n\r\nx",
            );
            let _ = stream.flush();
            std::thread::sleep(Duration::from_secs(3));
            let _ = stream.shutdown(Shutdown::Both);
        }
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = Arc::new(directory.path().join("artifact.bin"));
    let part = destination.with_file_name("artifact.bin.part");
    let coordinator = DownloadCoordinator::with_defaults(2);
    let url = format!("http://{addr}");
    let handle = {
        let coordinator = coordinator.clone();
        let destination = destination.clone();
        tokio::spawn(async move {
            coordinator
                .download(&url, &"c".repeat(64), &destination)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(150)).await;
    handle.abort();
    let _ = handle.await;

    // Cleanup runs on drop without any explicit shutdown hook.
    for _ in 0..20 {
        if !part.exists() && coordinator.inflight_len().await == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!part.exists(), ".part must be removed on cancellation");
    assert_eq!(coordinator.inflight_len().await, 0);
    assert!(!destination.exists());
}

#[tokio::test]
async fn cleartext_non_loopback_transport_is_rejected() {
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(1);
    let result = coordinator
        .download(
            "http://example.com/crate.crate",
            &"0".repeat(64),
            &destination,
        )
        .await;
    assert!(matches!(result, Err(DownloadError::Downgrade { .. })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_token_aborts_streaming_and_removes_part() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4096\r\nConnection: close\r\n\r\nx",
            );
            let _ = stream.flush();
            std::thread::sleep(Duration::from_secs(3));
            let _ = stream.shutdown(Shutdown::Both);
        }
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = Arc::new(directory.path().join("artifact.bin"));
    let part = destination.with_file_name("artifact.bin.part");
    let coordinator = DownloadCoordinator::with_defaults(2);
    let token = coordinator.cancellation_token();
    let url = format!("http://{addr}");
    let handle = {
        let coordinator = coordinator.clone();
        let destination = destination.clone();
        tokio::spawn(async move {
            coordinator
                .download(&url, &"d".repeat(64), &destination)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(150)).await;
    token.cancel();
    let result = tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("cancellation must be prompt")
        .expect("join");
    assert!(matches!(result, Err(DownloadError::Cancelled { .. })));
    for _ in 0..20 {
        if !part.exists() && coordinator.inflight_len().await == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!part.exists());
    assert_eq!(coordinator.inflight_len().await, 0);
}

#[tokio::test]
async fn cleartext_redirect_is_rejected_without_following_it() {
    let server = MockServer::new(|_| {
        b"HTTP/1.1 302 Found\r\nLocation: http://example.com/crate.crate\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(1);
    let result = coordinator
        .download(&server.url(), &"0".repeat(64), &destination)
        .await;
    assert!(matches!(result, Err(DownloadError::Downgrade { .. })));
    assert_eq!(server.count(), 1, "the cleartext hop must not be requested");
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn chunked_stream_over_limit_is_rejected_and_part_removed() {
    fn chunked_response(chunks: &[&[u8]]) -> Vec<u8> {
        let mut response =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
        for chunk in chunks {
            response.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            response.extend_from_slice(chunk);
            response.extend_from_slice(b"\r\n");
        }
        response.extend_from_slice(b"0\r\n\r\n");
        response
    }
    let chunk = [b'z'; 1024];
    let server = MockServer::new(move |_| chunked_response(&[&chunk, &chunk, &chunk]));
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(1).with_max_content_length(1500);
    let result = coordinator
        .download(&server.url(), &"0".repeat(64), &destination)
        .await;
    assert!(matches!(result, Err(DownloadError::Oversized { .. })));
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[test]
fn invalid_root_certificate_pem_is_rejected() {
    let result = DownloadCoordinator::with_defaults(1)
        .with_root_certificate_pem(b"this is not a certificate");
    assert!(matches!(result, Err(DownloadError::Tls { .. })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http2_prior_knowledge_transfer_completes() {
    let body = b"h2c payload".to_vec();
    let response_body = body.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind h2");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut connection = h2::server::handshake(stream).await.expect("h2 handshake");
        while let Some(request) = connection.accept().await {
            let (_request, mut respond) = request.expect("h2 request");
            let response = http::Response::builder()
                .status(http::StatusCode::OK)
                .body(())
                .expect("response");
            let mut send = respond.send_response(response, false).expect("headers");
            send.send_data(bytes::Bytes::from(response_body.clone()), true)
                .expect("body");
        }
    });
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(1)
        .with_http2_prior_knowledge()
        .expect("h2c client");
    let artifact = coordinator
        .download(
            &format!("http://{addr}/artifact"),
            &sha256_hex(&body),
            &destination,
        )
        .await
        .expect("h2 transfer");
    assert_eq!(artifact.size, body.len() as u64);
    assert_eq!(std::fs::read(&destination).expect("read"), body);
    server.abort();
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn blake3_hex(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}
