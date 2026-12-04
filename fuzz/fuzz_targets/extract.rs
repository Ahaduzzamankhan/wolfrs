//! Fuzz target: `.crate` extraction must never escape, panic, or hang.
//!
//! Run with `cargo +nightly fuzz run extract -- -max_total_time=60`.
//! The roadmap gate is 10M+ executions on Windows, Linux, and macOS.

#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use wolfrs_store::{PackageId, Store};

/// One store per fuzz process; inputs are deduplicated by digest.
static STORE: OnceLock<Option<Store>> = OnceLock::new();

fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > 1 << 20 {
        return;
    }
    let store = STORE.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("wolfrs-store-fuzz-{}", std::process::id()));
        Store::open(root).ok()
    });
    if let Some(store) = store {
        let package = PackageId::new("fuzz", "0.0.0");
        let _ = store.extract_crate_bytes(data, &package);
    }
});
