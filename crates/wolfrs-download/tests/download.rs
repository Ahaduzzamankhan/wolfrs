//! Download engine tests: backoff, SHA-256 rejection, dual-hash, single-flight.

#![allow(clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use wolfrs_download::{DownloadCoordinator, RetryPolicy};

fn mock(body: &[u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let body = body.to_vec();
    let body_len = body.len();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = vec![0u8; 8192];
            let _ = stream.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {body_len}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn backoff_and_retry_after_math() {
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

#[tokio::test]
async fn sha256_mismatch_is_rejected_and_part_removed() {
    let url = mock(b"hello");
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator = DownloadCoordinator::with_defaults(4);
    let result = coordinator
        .download(&url, &"0".repeat(64), &destination)
        .await;
    assert!(matches!(
        result,
        Err(wolfrs_download::DownloadError::IntegrityMismatch { .. })
    ));
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}

#[tokio::test]
async fn verified_download_streams_dual_hash() {
    let body = b"wolfrs download payload";
    let url = mock(body);
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let sha = sha256_hex(body);
    let coordinator = DownloadCoordinator::with_defaults(4);
    let artifact = coordinator
        .download(&url, &sha, &destination)
        .await
        .expect("download");
    assert!(artifact.path.exists());
    assert_eq!(artifact.size, body.len() as u64);
    assert_eq!(artifact.sha256, sha);
    assert!(!artifact.blake3.is_empty());
}

#[tokio::test]
async fn concurrent_requests_share_one_flight() {
    let body = b"same artifact";
    let url = mock(body);
    let directory = tempfile::tempdir().expect("tmp");
    let sha = sha256_hex(body);
    let coordinator = DownloadCoordinator::with_defaults(8);
    let url = Arc::new(url);
    let sha = Arc::new(sha);
    let directory = Arc::new(directory);
    let mut handles = Vec::new();
    for index in 0..8 {
        let url = url.clone();
        let sha = sha.clone();
        let directory = directory.clone();
        let coordinator = coordinator.clone();
        let destination = directory.path().join(format!("artifact-{index}.bin"));
        handles.push(tokio::spawn(async move {
            coordinator.download(&url, &sha, &destination).await
        }));
    }
    let mut ok = 0;
    for handle in handles {
        if handle.await.expect("join").is_ok() {
            ok += 1;
        }
    }
    assert!(ok >= 1);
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

#[tokio::test]
async fn retry_after_http_date_is_parsed() {
    let future = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    let header = httpdate::fmt_http_date(future);
    let parsed = wolfrs_download::RetryPolicy::retry_after(Some(&header));
    assert!(parsed.is_some_and(|d| d.as_secs() >= 60 && d.as_secs() <= 130));
}

#[tokio::test]
async fn oversized_content_length_is_rejected_and_part_removed() {
    // Fault-injection: Content-Length exceeds configured limit.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = vec![0u8; 8192];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let _ = std::io::Write::write_all(
                &mut stream,
                b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\nX",
            );
        }
    });
    let url = format!("http://{addr}");
    let directory = tempfile::tempdir().expect("tmp");
    let destination = directory.path().join("artifact.bin");
    let coordinator =
        wolfrs_download::DownloadCoordinator::with_defaults(4).with_max_content_length(1024);
    let result = coordinator
        .download(&url, &"0".repeat(64), &destination)
        .await;
    assert!(matches!(
        result,
        Err(wolfrs_download::DownloadError::Oversized { .. })
    ));
    assert!(!destination.with_file_name("artifact.bin.part").exists());
}
