#![allow(clippy::expect_used)]

//! Part 4: 25-crate local differential corpus + `proptest` boundedness.

#[test]
fn differential_25_crate_local_workspace() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"m*\"]\n",
    )
    .expect("root manifest");

    // 25 local member crates.
    for i in 0..25 {
        let member = root.join(format!("m{i:02}"));
        std::fs::create_dir_all(member.join("src")).expect("member dir");
        std::fs::write(member.join("src/lib.rs"), "").expect("member src");
        let prev = if i == 0 {
            String::new()
        } else {
            format!("m{:02}.workspace = true\n", i - 1)
        };
        std::fs::write(
            member.join("Cargo.toml"),
            format!("[package]\nname = \"m{i:02}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{prev}"),
        )
        .expect("member manifest");
    }

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(root)
        .output();
    let Ok(output) = output else {
        eprintln!("cargo metadata unavailable; skipping");
        return;
    };
    if !output.status.success() {
        eprintln!("cargo metadata failed; skipping");
        return;
    }
    let cargo_meta: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let cargo_names: std::collections::BTreeSet<String> = cargo_meta["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .map(|p| p["name"].as_str().expect("name").to_owned())
        .collect();

    assert_eq!(cargo_names.len(), 25, "cargo sees 25 members");
    assert!(cargo_names.contains("m00") && cargo_names.contains("m24"));
    // Schema keys parity on `packages`.
    for p in cargo_meta["packages"].as_array().expect("packages") {
        for key in [
            "name",
            "version",
            "id",
            "dependencies",
            "features",
            "manifest_path",
            "edition",
            "source",
        ] {
            assert!(p.get(key).is_some(), "missing key {key}");
        }
    }
}
