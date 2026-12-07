//! Integration tests for [`SparseHttpRegistry`] against a local mock server.

// Test helpers are not annotated with `#[test]`, so Clippy's `expect_used`
// restriction applies to them even though failure is intended.
#![allow(clippy::expect_used)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use wolfrs_registry::{RegistryBackend, RegistryOptions, SparseHttpRegistry};

const CHECKSUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// One captured incoming HTTP request.
#[derive(Clone, Debug, Default)]
pub struct RecordedRequest {
    /// HTTP method.
    pub method: String,
    /// Request target.
    pub path: String,
    /// Header name (lowercase) / value pairs.
    pub headers: Vec<(String, String)>,
}

impl RecordedRequest {
    /// Returns a header value by lowercase name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Canned HTTP response.
#[derive(Clone, Debug)]
pub struct MockResponse {
    /// Status code.
    pub status: u16,
    /// Extra response headers.
    pub headers: Vec<(String, String)>,
    /// Body bytes.
    pub body: Vec<u8>,
}

/// A minimal single-threaded HTTP/1.1 mock server bound to localhost.
#[derive(Debug)]
pub struct MockServer {
    base_url: String,
    requests: Receiver<RecordedRequest>,
}

impl MockServer {
    /// Starts a server; `responder` receives the request and base URL.
    pub fn start<F>(responder: F) -> Self
    where
        F: Fn(&RecordedRequest, &str) -> MockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind localhost");
        let address = listener.local_addr().expect("local address");
        let base_url = format!("http://{address}");
        let (sender, requests) = channel::<RecordedRequest>();
        let base = base_url.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let Some(request) = read_request(&mut stream) else {
                    continue;
                };
                sender.send(request.clone()).ok();
                let response = responder(&request, &base);
                let _ = write_response(&mut stream, &response);
            }
        });
        Self { base_url, requests }
    }

    /// Base URL (`http://127.0.0.1:PORT`).
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Drains requests received so far.
    pub fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.try_iter().collect()
    }

    /// Waits up to `timeout` for `count` requests, then drains them.
    pub fn recorded_n(&self, count: usize, timeout: Duration) -> Vec<RecordedRequest> {
        let mut collected = Vec::new();
        let deadline = std::time::Instant::now() + timeout;
        while collected.len() < count && std::time::Instant::now() < deadline {
            match self.requests.recv_timeout(Duration::from_millis(100)) {
                Ok(request) => collected.push(request),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        collected.extend(self.requests.try_iter());
        collected
    }
}

fn read_request(stream: &mut TcpStream) -> Option<RecordedRequest> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
                if buffer.len() > 64 * 1024 {
                    break;
                }
            }
            Err(_) => return None,
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let mut lines = text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let headers = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Some(RecordedRequest {
        method,
        path,
        headers,
    })
}

fn write_response(stream: &mut TcpStream, response: &MockResponse) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Length: {len}\r\nConnection: close\r\n",
        status = response.status,
        len = response.body.len(),
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()
}

fn registry(
    server: &MockServer,
    cache_root: &std::path::Path,
    offline: bool,
) -> SparseHttpRegistry {
    SparseHttpRegistry::new(RegistryOptions {
        index_url: server.base_url().to_owned(),
        offline,
        allow_insecure_local: true,
        cache_root: cache_root.to_path_buf(),
        user_agent: "wolfrs-test".to_owned(),
    })
    .expect("registry")
}

fn ok(body: impl Into<Vec<u8>>) -> MockResponse {
    MockResponse {
        status: 200,
        headers: Vec::new(),
        body: body.into(),
    }
}

fn config_json(api_base: &str) -> Vec<u8> {
    format!(
        r#"{{"dl":"https://cdn.test/{{crate}}/{{version}}","api":"{api_base}","auth-required":false}}"#
    )
    .into_bytes()
}

fn index_line(name: &str, version: &str) -> Vec<u8> {
    format!(
        r#"{{"name":"{name}","vers":"{version}","deps":[],"cksum":"{CHECKSUM}","features":{{}},"yanked":false}}"#
    )
    .into_bytes()
}

#[tokio::test]
async fn fetch_index_caches_and_revalidates_with_etag() {
    let server = MockServer::start(|request, _base| match request.path.as_str() {
        "/config.json" => ok(config_json("https://crates.io")),
        "/1/a" => {
            if request.header("if-none-match") == Some("\"index-v1\"") {
                MockResponse {
                    status: 304,
                    headers: Vec::new(),
                    body: Vec::new(),
                }
            } else {
                MockResponse {
                    status: 200,
                    headers: vec![("ETag".to_owned(), "\"index-v1\"".to_owned())],
                    body: index_line("a", "1.0.0"),
                }
            }
        }
        _ => MockResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        },
    });

    let cache = tempfile::tempdir().expect("temp cache");
    let registry = registry(&server, cache.path(), false);

    let first = registry.fetch_crate_index("a").await.expect("first fetch");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].vers, "1.0.0");

    // The resolver-facing call trusts the fresh cache; the explicit
    // revalidation API is what issues the conditional request.
    let second = registry
        .revalidate_crate_index("a")
        .await
        .expect("conditional fetch");
    assert_eq!(second.len(), 1);

    let requests = server.recorded_n(3, Duration::from_secs(5));
    let index_requests: Vec<_> = requests
        .iter()
        .filter(|request| request.path == "/1/a")
        .collect();
    assert_eq!(index_requests.len(), 2, "requests: {requests:?}");
    assert!(index_requests[0].header("if-none-match").is_none());
    assert_eq!(
        index_requests[1].header("if-none-match"),
        Some("\"index-v1\"")
    );
    assert!(
        index_requests
            .iter()
            .all(|request| request.header("user-agent") == Some("wolfrs-test"))
    );
}

#[tokio::test]
async fn offline_mode_reads_only_the_cache() {
    let server = MockServer::start(|request, _base| match request.path.as_str() {
        "/config.json" => ok(config_json("https://crates.io")),
        "/1/a" => ok(index_line("a", "1.0.0")),
        _ => MockResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        },
    });
    let cache = tempfile::tempdir().expect("temp cache");

    let online = registry(&server, cache.path(), false);
    online.fetch_crate_index("a").await.expect("warm cache");
    online.get_config().await.expect("warm config");

    // Clear requests issued while warming the cache.
    let _ = server.recorded();
    let offline = registry(&server, cache.path(), true);
    let cached = offline
        .fetch_crate_index("a")
        .await
        .expect("offline cached");
    assert_eq!(cached[0].vers, "1.0.0");

    let miss = offline.fetch_crate_index("zz").await;
    assert!(matches!(
        miss,
        Err(wolfrs_registry::RegistryError::Offline { .. })
    ));

    let search = offline.search("a", 5).await;
    assert!(matches!(
        search,
        Err(wolfrs_registry::RegistryError::Offline { .. })
    ));

    assert!(
        server.recorded().is_empty(),
        "offline mode must not issue network requests"
    );
}

#[tokio::test]
async fn missing_crate_is_not_found_and_never_falls_back_to_crates_io() {
    let server = MockServer::start(|_request, _base| MockResponse {
        status: 404,
        headers: Vec::new(),
        body: Vec::new(),
    });
    let cache = tempfile::tempdir().expect("temp cache");
    let registry = registry(&server, cache.path(), false);

    let error = registry.fetch_crate_index("definitely-not-a-crate").await;
    assert!(matches!(
        error,
        Err(wolfrs_registry::RegistryError::NotFound { .. })
    ));

    let requests = server.recorded();
    assert!(
        requests.iter().all(|request| request.path.starts_with('/')),
        "no out-of-scope requests"
    );
    assert!(
        requests
            .iter()
            .all(|request| !request.path.contains("crates.io"))
    );
}

#[tokio::test]
async fn search_uses_the_web_api_and_download_templates_resolve() {
    let server = MockServer::start(|request, base| {
        match request.path.as_str() {
        "/config.json" => ok(config_json(base)),
        p if p.starts_with("/api/v1/crates") => ok(
            br#"{"crates":[{"name":"demo","max_version":"1.2.3","description":"demo crate","downloads":4}],"meta":{}}"#
                .to_vec(),
        ),
        _ => MockResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        },
    }
    });
    let cache = tempfile::tempdir().expect("temp cache");
    let registry = registry(&server, cache.path(), false);

    let results = registry.search("demo", 5).await.expect("search");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "demo");
    assert_eq!(results[0].version, "1.2.3");

    let requests = server.recorded_n(2, Duration::from_secs(5));
    let search = requests
        .iter()
        .find(|request| request.path.starts_with("/api/v1/crates"))
        .expect("search request");
    assert!(search.path.contains("q=demo"), "path: {}", search.path);
    assert!(search.path.contains("per_page=5"), "path: {}", search.path);

    let download = registry
        .download_url("demo", "1.2.3", CHECKSUM)
        .await
        .expect("download url");
    assert_eq!(download, "https://cdn.test/demo/1.2.3");
}
