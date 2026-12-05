//! Fuzz `Retry-After` parsing and the cleartext transport policy.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let (url, header) = text.split_once('\n').unwrap_or((text, ""));
        let _ = wolfrs_download::validate_url_transport(url);
        let _ = wolfrs_download::RetryPolicy::retry_after(Some(header));
    }
});
