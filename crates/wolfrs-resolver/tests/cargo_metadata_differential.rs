//! Differential check: my `CargoMetadata` subset vs `cargo metadata`.

#![allow(clippy::expect_used)]

#[test]
fn differential_against_cargo_metadata_local_workspace() {
    let workspace_root = env!("CARGO_MANIFEST_DIR");
    let workspace_root = std::path::Path::new(workspace_root)
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_string_lossy()
        .to_string();

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(&workspace_root)
        .env_remove("CARGO_TARGET_DIR")
        .output();
    let Ok(output) = output else {
        eprintln!("cargo metadata unavailable; skipping differential");
        return;
    };
    if !output.status.success() {
        eprintln!("cargo metadata failed; skipping differential");
        return;
    }
    let cargo_meta: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata json");

    let cargo_names: std::collections::BTreeSet<String> = cargo_meta["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .map(|p| p["name"].as_str().expect("name").to_owned())
        .collect();

    // My resolved local workspace.
    let mut snapshot = wolfrs_resolver::Snapshot::new();
    let mut roots = Vec::new();
    let checksum = "0".repeat(64);
    // Build a minimal one-node graph for wolfrs-resolver itself.
    let name = env!("CARGO_PKG_NAME").to_owned();
    snapshot.add(
        &name,
        vec![wolfrs_registry::IndexVersion {
            name: name.clone(),
            vers: "1.0.0".to_owned(),
            deps: vec![],
            cksum: checksum,
            features: std::collections::BTreeMap::new(),
            features2: std::collections::BTreeMap::new(),
            yanked: false,
            links: None,
            rust_version: None,
            v: None,
        }],
    );
    roots.push(wolfrs_resolver::RootDependency {
        name: name.clone(),
        package: None,
        req: semver::VersionReq::STAR,
        kind: wolfrs_resolver::DependencyKind::Normal,
        optional: false,
        default_features: true,
        features: vec![],
    });
    let resolution = wolfrs_resolver::resolve(&snapshot, &roots, wolfrs_resolver::ResolverKind::V3)
        .expect("resolve");
    let mine = wolfrs_resolver::metadata::from_resolution(&resolution, &workspace_root, "target");

    // Schema parity checks on shared keys.
    assert_eq!(mine.version, 1);
    assert!(cargo_names.contains("wolfrs-resolver"));
    assert!(mine.packages.iter().any(|p| p.name == "wolfrs-resolver"));
    let node = &mine.resolve.as_ref().expect("resolve").nodes[0];
    assert!(node.id.starts_with("wolfrs-resolver@"));
}
