//! Download benchmark harness: 100 distinct artifacts through one coordinator.
//!
//! Run with `cargo bench -p wolfrs-download --bench download_bench`.
//! The mock server is local and deterministic, so this runs on every CI target.

#![allow(clippy::expect_used)]

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use sha2::{Digest, Sha256};
use wolfrs_download::DownloadCoordinator;

const ARTIFACTS: usize = 100;
const PAYLOAD_REPEAT: usize = 1024;

struct MockServer {
    base_url: String,
    requests: Arc<AtomicUsize>,
}

impl MockServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("local address");
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("/");
                let index = path
                    .rsplit('/')
                    .next()
                    .and_then(|value| value.strip_prefix("artifact-"))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0)
                    % ARTIFACTS;
                let body = payload(index);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
        }
    }
}

fn payload(index: usize) -> Vec<u8> {
    format!("artifact-{index}-payload")
        .repeat(PAYLOAD_REPEAT)
        .into_bytes()
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn main() {
    let directory = tempfile::tempdir().expect("temp directory");
    let server = MockServer::start();
    let root = Arc::new(directory.path().to_path_buf());

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .enable_all()
        .build()
        .expect("tokio runtime");

    runtime.block_on(async {
        let coordinator = DownloadCoordinator::with_defaults(16);
        let started = Instant::now();
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..ARTIFACTS {
            let coordinator = coordinator.clone();
            let root = root.clone();
            let url = format!("{}/artifact-{index}", server.base_url);
            let body = payload(index);
            tasks.spawn(async move {
                let destination = root.join(format!("artifact-{index}.bin"));
                (
                    body.len(),
                    coordinator
                        .download(&url, &sha256_hex(&body), &destination)
                        .await,
                )
            });
        }
        let mut bytes = 0u64;
        while let Some(joined) = tasks.join_next().await {
            let (expected, result) = joined.expect("join");
            let artifact = result.expect("download");
            assert_eq!(artifact.size as usize, expected);
            bytes += artifact.size;
        }
        let elapsed = started.elapsed();
        println!(
            "{ARTIFACTS} artifacts, {:.2} MiB in {elapsed:?} ({:.1} MiB/s, {} GETs)",
            bytes as f64 / (1024.0 * 1024.0),
            (bytes as f64 / (1024.0 * 1024.0)) / elapsed.as_secs_f64(),
            server.requests.load(Ordering::SeqCst)
        );
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            ARTIFACTS,
            "one GET per distinct artifact"
        );
    });
}
