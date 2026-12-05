//! Fuzz the archive path policy used before any `.crate` entry is extracted.
#![no_main]

use std::path::Path;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = wolfrs_store::validate_entry_path(Path::new(text));
    }
});
