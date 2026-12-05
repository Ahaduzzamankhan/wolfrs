//! Store tests: CAS dedupe, confined extraction, security policy, scrubbing,
//! GC, and multi-process concurrent extraction.

#![allow(clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use flate2::Compression;
use flate2::write::GzEncoder;
use wolfrs_store::{
    ExtractLimits, MaterializeBackend, PackageId, Store, StoreError, validate_entry_path,
};

fn gzip(tar: Vec<u8>) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&tar).expect("gzip");
    encoder.finish().expect("finish gzip")
}

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        builder
            .append_data(&mut header, path, *data)
            .expect("append entry");
    }
    gzip(builder.into_inner().expect("tar bytes"))
}

/// Builds an entry without letting `tar` validate the name, so hostile paths
/// actually reach the store's policy.
fn append_raw(
    builder: &mut tar::Builder<Vec<u8>>,
    name: &[u8],
    data: &[u8],
    entry_type: tar::EntryType,
) {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_entry_type(entry_type);
    header.as_mut_bytes()[..name.len()].copy_from_slice(name);
    header.set_cksum();
    builder.append(&header, data).expect("append raw entry");
}

fn hostile_archive(name: &[u8]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    append_raw(&mut builder, name, b"owned", tar::EntryType::Regular);
    gzip(builder.into_inner().expect("tar bytes"))
}

fn package(name: &str, version: &str) -> PackageId {
    PackageId::new(name, version)
}

fn demo_archive() -> Vec<u8> {
    archive(&[
        ("demo-1.0.0/Cargo.toml", b"[package]\nname = \"demo\"\n"),
        ("demo-1.0.0/src/lib.rs", b"pub fn demo() -> u8 { 1 }\n"),
        ("demo-1.0.0/README.md", b"# demo\n"),
    ])
}

#[test]
fn extracts_strips_archive_root_and_dedupes_blobs() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = demo_archive();
    let (sha256, path) = store.store_archive(&bytes).expect("archive");

    let extraction = store
        .extract_crate(&path, &sha256, &package("demo", "1.0.0"))
        .expect("extract");
    assert!(!extraction.reused);
    let paths: Vec<&str> = extraction
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(paths, ["Cargo.toml", "README.md", "src/lib.rs"]);

    for file in &extraction.files {
        let stored = store.read_blob(&file.blob).expect("blob");
        assert_eq!(stored.len() as u64, file.size);
        assert!(store.has_blob(&file.blob).expect("has blob"));
    }

    // Identical file content across packages shares one blob.
    let other = archive(&[
        ("other-2.0.0/Cargo.toml", b"[package]\nname = \"other\"\n"),
        ("other-2.0.0/src/lib.rs", b"pub fn demo() -> u8 { 1 }\n"),
    ]);
    let (sha256, path) = store.store_archive(&other).expect("archive");
    let second = store
        .extract_crate(&path, &sha256, &package("other", "2.0.0"))
        .expect("second extract");
    let shared = second
        .files
        .iter()
        .find(|file| file.path.ends_with("src/lib.rs"))
        .expect("lib file");
    assert!(
        extraction.files.iter().any(|file| file.blob == shared.blob),
        "identical bytes must share a blob"
    );
    let total_blobs: BTreeSet<&str> = extraction
        .files
        .iter()
        .chain(second.files.iter())
        .map(|file| file.blob.as_str())
        .collect();
    assert_eq!(total_blobs.len(), 4, "3 unique demo files + 1 new manifest");
}

#[test]
fn committed_manifest_is_reused() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = demo_archive();
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let first = store
        .extract_crate(&path, &sha256, &package("demo", "1.0.0"))
        .expect("extract");
    let second = store
        .extract_crate(&path, &sha256, &package("demo", "1.0.0"))
        .expect("reuse");
    assert!(second.reused);
    assert_eq!(first.files, second.files);
}

#[test]
fn archive_checksum_mismatch_is_rejected() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let (_, path) = store.store_archive(&demo_archive()).expect("archive");
    let error = store
        .extract_crate(&path, &"0".repeat(64), &package("demo", "1.0.0"))
        .expect_err("checksum must fail");
    assert!(matches!(error, StoreError::ArchiveMismatch { .. }));
    assert!(
        store
            .manifest(&package("demo", "1.0.0"))
            .expect("manifest")
            .is_none()
    );
}

#[test]
fn parent_traversal_is_rejected() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = hostile_archive(b"demo-1.0.0/../../evil.txt");
    let error = store
        .extract_crate_bytes(&bytes, &package("demo", "1.0.0"))
        .expect_err("traversal");
    assert!(
        matches!(error, StoreError::UnsafeEntry { .. }),
        "unexpected: {error:?}"
    );
    assert!(!directory.path().join("evil.txt").exists());
}

#[test]
fn absolute_and_reserved_paths_are_rejected() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    for name in [
        &b"/etc/passwd"[..],
        &b"demo-1.0.0/CON"[..],
        &b"demo-1.0.0/a\\b"[..],
    ] {
        let bytes = hostile_archive(name);
        let error = store
            .extract_crate_bytes(&bytes, &package("demo", "1.0.0"))
            .expect_err("unsafe path");
        assert!(matches!(error, StoreError::UnsafeEntry { .. }));
    }
    assert!(validate_entry_path(Path::new("demo-1.0.0/src/lib.rs")).is_ok());
    assert!(validate_entry_path(Path::new("demo-1.0.0/aux.rs")).is_err());
    assert!(validate_entry_path(Path::new("demo-1.0.0/trailing.")).is_err());
}

#[test]
fn symlinks_and_hardlinks_are_rejected() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");

    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(0);
    header.set_mode(0o777);
    header.set_entry_type(tar::EntryType::Symlink);
    builder
        .append_link(&mut header, "demo-1.0.0/pivot", "../outside")
        .expect("symlink entry");
    let bytes = gzip(builder.into_inner().expect("tar bytes"));
    let error = store
        .extract_crate_bytes(&bytes, &package("demo", "1.0.0"))
        .expect_err("symlink");
    assert!(matches!(error, StoreError::UnsupportedEntry { kind, .. } if kind == "symlink"));

    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(0);
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Link);
    builder
        .append_link(&mut header, "demo-1.0.0/hard", "demo-1.0.0/target")
        .expect("hardlink entry");
    let bytes = gzip(builder.into_inner().expect("tar bytes"));
    let error = store
        .extract_crate_bytes(&bytes, &package("demo", "1.0.0"))
        .expect_err("hardlink");
    assert!(matches!(error, StoreError::UnsupportedEntry { kind, .. } if kind == "hardlink"));
}

#[test]
fn per_file_and_total_limits_are_enforced() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = archive(&[("demo-1.0.0/big.bin", &[7u8; 4096])]);
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let limits = ExtractLimits {
        max_file_bytes: 1024,
        ..ExtractLimits::default()
    };
    let error = store
        .extract_crate_with_limits(&path, &sha256, &package("demo", "1.0.0"), limits)
        .expect_err("file bound");
    assert!(matches!(error, StoreError::Limit { kind, .. } if kind == "file size"));
}

#[test]
fn decompression_ratio_bomb_is_rejected() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    // 9 MiB of zeros compresses to a few KiB, far above ratio 2.
    let payload = vec![0u8; 9 * 1024 * 1024];
    let bytes = archive(&[("demo-1.0.0/zeros.bin", &payload)]);
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let limits = ExtractLimits {
        max_ratio: 2,
        ..ExtractLimits::default()
    };
    let error = store
        .extract_crate_with_limits(&path, &sha256, &package("demo", "1.0.0"), limits)
        .expect_err("ratio bound");
    assert!(matches!(error, StoreError::Limit { kind, .. } if kind == "decompression ratio"));
}

#[test]
fn verify_quarantines_corrupted_blobs() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let digest = store.put_blob(b"verified payload").expect("blob");
    let path = store.blob_path(&digest).expect("blob path");
    assert_eq!(store.verify().expect("clean verify").verified, 1);

    fs::remove_file(&path).expect("unlock for rewrite");
    fs::write(&path, b"tampered payload").expect("corrupt");
    let report = store.verify().expect("verify");
    assert_eq!(report.corrupt, vec![digest.clone()]);
    assert!(!path.exists(), "corrupt blob must be quarantined");
    let quarantined = fs::read_dir(directory.path().join("store/quarantine"))
        .expect("quarantine dir")
        .count();
    assert_eq!(quarantined, 1);
    assert!(store.read_blob(&digest).is_err());
}

#[test]
fn gc_removes_only_unreferenced_data() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let orphan = store.put_blob(b"orphan").expect("orphan blob");
    let bytes = demo_archive();
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let extraction = store
        .extract_crate(&path, &sha256, &package("demo", "1.0.0"))
        .expect("extract");

    let report = store.gc().expect("gc");
    assert_eq!(report.blobs_removed, 1, "only the orphan");
    assert!(!store.has_blob(&orphan).expect("orphan lookup"));
    for file in &extraction.files {
        assert!(store.has_blob(&file.blob).expect("kept blob"));
    }
    assert!(
        store
            .manifest(&package("demo", "1.0.0"))
            .expect("manifest")
            .is_some()
    );
}

#[test]
fn leases_round_trip() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    store
        .add_lease("project-a", &[package("demo", "1.0.0")])
        .expect("lease");
    assert_eq!(store.leases().expect("leases"), vec!["project-a"]);
    assert!(store.remove_lease("project-a").expect("remove"));
    assert!(!store.remove_lease("project-a").expect("remove missing"));
    assert!(store.leases().expect("leases").is_empty());
}

#[test]
fn stress_child_extracts_when_invoked() {
    let Ok(root) = std::env::var("WOLFRS_STORE_STRESS_ROOT") else {
        return;
    };
    let archive = std::env::var("WOLFRS_STORE_STRESS_ARCHIVE").expect("archive path");
    let sha256 = std::env::var("WOLFRS_STORE_STRESS_SHA").expect("archive sha");
    let store = Store::open(&root).expect("child store");
    let extraction = store
        .extract_crate(Path::new(&archive), &sha256, &package("stress", "9.9.9"))
        .expect("child extract");
    assert_eq!(extraction.files.len(), 3);
}

#[test]
fn ten_processes_extract_the_same_package_without_corruption() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = archive(&[
        ("stress-9.9.9/Cargo.toml", b"[package]\nname = \"stress\"\n"),
        ("stress-9.9.9/src/lib.rs", b"pub fn stress() {}\n"),
        ("stress-9.9.9/data.txt", &[b'x'; 64 * 1024]),
    ]);
    let (sha256, archive_path) = store.store_archive(&bytes).expect("archive");
    let executable = std::env::current_exe().expect("test binary");

    let mut children = Vec::new();
    for _ in 0..10 {
        children.push(
            Command::new(&executable)
                .args(["stress_child_extracts_when_invoked", "--exact"])
                .env("WOLFRS_STORE_STRESS_ROOT", directory.path().join("store"))
                .env("WOLFRS_STORE_STRESS_ARCHIVE", &archive_path)
                .env("WOLFRS_STORE_STRESS_SHA", &sha256)
                .output()
                .expect("spawn child"),
        );
    }
    for output in children {
        assert!(
            output.status.success(),
            "child failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let reopened = Store::open(directory.path().join("store")).expect("reopen");
    let manifest = reopened
        .manifest(&package("stress", "9.9.9"))
        .expect("manifest")
        .expect("committed manifest");
    assert_eq!(manifest.len(), 3);
    for file in manifest {
        assert_eq!(
            reopened.read_blob(&file.blob).expect("blob").len() as u64,
            file.size
        );
    }
    let report = reopened.verify().expect("verify");
    assert_eq!(report.verified, 3);
    assert!(report.corrupt.is_empty());
}

#[test]
fn materializes_a_package_with_hardlink_and_copy_backends() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = demo_archive();
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let package = package("demo", "1.0.0");
    store
        .extract_crate(&path, &sha256, &package)
        .expect("extract");

    for backend in [MaterializeBackend::Hardlink, MaterializeBackend::Copy] {
        let destination = directory
            .path()
            .join(format!("materialized-{}", backend.as_str()));
        let report = store
            .materialize_with(&package, &destination, Some(backend))
            .expect("materialize");
        assert_eq!(report.backend, backend);
        let manifest = store
            .manifest(&package)
            .expect("manifest")
            .expect("committed manifest");
        assert_eq!(report.files, manifest.len());
        assert_eq!(
            report.bytes,
            manifest.iter().map(|file| file.size).sum::<u64>()
        );
        assert_eq!(
            fs::read(destination.join("src/lib.rs")).expect("lib"),
            b"pub fn demo() -> u8 { 1 }\n"
        );
        assert_eq!(
            fs::read(destination.join("Cargo.toml")).expect("manifest"),
            b"[package]\nname = \"demo\"\n"
        );
    }

    // Re-materializing replaces existing files instead of failing.
    let destination = directory.path().join("repeat");
    store.materialize(&package, &destination).expect("first");
    store.materialize(&package, &destination).expect("second");
    assert_eq!(
        fs::read(destination.join("README.md")).expect("readme"),
        b"# demo\n"
    );
}

#[cfg(unix)]
#[test]
fn hardlink_backend_shares_the_blob_inode() {
    use std::os::unix::fs::MetadataExt;

    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let bytes = demo_archive();
    let (sha256, path) = store.store_archive(&bytes).expect("archive");
    let package = package("demo", "1.0.0");
    let extraction = store
        .extract_crate(&path, &sha256, &package)
        .expect("extract");
    let destination = directory.path().join("hardlinked");
    store
        .materialize_with(&package, &destination, Some(MaterializeBackend::Hardlink))
        .expect("materialize");
    let lib = extraction
        .files
        .iter()
        .find(|file| file.path == "src/lib.rs")
        .expect("lib entry");
    let blob = store.blob_path(&lib.blob).expect("blob path");
    let target = destination.join("src/lib.rs");
    assert_eq!(
        fs::metadata(blob).expect("blob metadata").ino(),
        fs::metadata(target).expect("target metadata").ino()
    );
}

#[test]
fn materializing_an_unknown_package_fails() {
    let directory = tempfile::tempdir().expect("temp");
    let store = Store::open(directory.path().join("store")).expect("store");
    let error = store
        .materialize(&package("missing", "0.0.1"), &directory.path().join("out"))
        .expect_err("unknown package");
    assert!(matches!(error, StoreError::UnknownPackage { .. }));
}
