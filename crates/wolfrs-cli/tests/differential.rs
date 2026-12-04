//! Differential parity: `wolfrs tree` and `wolfrs metadata` against real
//! `cargo` on a small local-path workspace.
//!
//! Scope: the resolved normal/build package closure, its edges, and the resolve
//! root are compared. `packages[].dependencies`, `workspace_members`, and
//! source/manifest fields are still a documented metadata subset, so they are
//! not asserted here.

#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use assert_cmd::Command;

fn wolfrs() -> Command {
    Command::new(assert_cmd::cargo::cargo_bin("wolfrs"))
}

fn cargo_binary() -> std::ffi::OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

/// Writes a root package plus four workspace members, with a dev-only edge that
/// must not appear in the normal/build graph.
fn write_workspace(root: &Path) {
    fs::create_dir_all(root.join("src")).expect("app src");
    fs::write(root.join("src/lib.rs"), "").expect("app lib");
    fs::write(
        root.join("Cargo.toml"),
        r#"[package]
name = "app"
version = "0.2.0"
edition = "2021"

[workspace]
members = ["core-lib", "build-helper", "util", "testkit"]
resolver = "2"

[dependencies]
core-lib = { path = "core-lib" }

[build-dependencies]
build-helper = { path = "build-helper" }

[dev-dependencies]
testkit = { path = "testkit" }
"#,
    )
    .expect("root manifest");

    let members = [
        (
            "core-lib",
            r#"[package]
name = "core-lib"
version = "0.3.0"
edition = "2021"

[dependencies]
util = { path = "../util" }
"#,
        ),
        (
            "build-helper",
            r#"[package]
name = "build-helper"
version = "0.4.0"
edition = "2021"
"#,
        ),
        (
            "util",
            r#"[package]
name = "util"
version = "0.5.0"
edition = "2021"
"#,
        ),
        (
            "testkit",
            r#"[package]
name = "testkit"
version = "0.6.0"
edition = "2021"

[dependencies]
util = { path = "../util" }
"#,
        ),
    ];
    for (name, manifest) in members {
        let member = root.join(name);
        fs::create_dir_all(member.join("src")).expect("member src");
        fs::write(member.join("src/lib.rs"), "").expect("member lib");
        fs::write(member.join("Cargo.toml"), manifest).expect("member manifest");
    }
}

/// Package set, edges, and root name of a resolved graph.
type ResolvedGraph = (
    BTreeSet<(String, String)>,
    BTreeSet<(String, String)>,
    String,
);

/// Package set, edges, and root name of the resolved normal/build closure.
fn resolved_graph(metadata: &serde_json::Value) -> ResolvedGraph {
    let packages = metadata["packages"].as_array().expect("packages array");
    let ids: BTreeMap<String, (String, String)> = packages
        .iter()
        .map(|package| {
            (
                package["id"].as_str().expect("package id").to_owned(),
                (
                    package["name"].as_str().expect("package name").to_owned(),
                    package["version"]
                        .as_str()
                        .expect("package version")
                        .to_owned(),
                ),
            )
        })
        .collect();
    let resolve = metadata["resolve"].as_object().expect("resolve object");
    let root_id = resolve["root"].as_str().expect("resolve root").to_owned();
    let nodes = resolve["nodes"].as_array().expect("resolve nodes");

    let mut seen = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut stack = vec![root_id.clone()];
    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let node = nodes
            .iter()
            .find(|node| node["id"].as_str() == Some(id.as_str()))
            .expect("node for resolved package");
        for dep in node["deps"].as_array().expect("node deps") {
            let included = dep["dep_kinds"].as_array().is_none_or(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind["kind"].as_str() != Some("dev"))
            });
            if !included {
                continue;
            }
            let pkg = dep["pkg"].as_str().expect("dep pkg").to_owned();
            let parent = ids.get(&id).expect("parent package").0.clone();
            let child = ids.get(&pkg).expect("child package").0.clone();
            edges.insert((parent, child));
            if !seen.contains(&pkg) {
                stack.push(pkg);
            }
        }
    }

    let packages = seen
        .iter()
        .map(|id| ids.get(id).expect("resolved package").clone())
        .collect();
    let root = ids.get(&root_id).expect("root package").0.clone();
    (packages, edges, root)
}

/// Parses `cargo tree --prefix depth` into names and `(parent, child)` edges.
fn cargo_tree_graph(output: &str) -> (BTreeSet<String>, BTreeSet<(String, String)>) {
    let mut names = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut stack: Vec<String> = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
        let depth: usize = digits.parse().expect("cargo tree depth");
        let rest = line[digits.len()..].trim();
        let name = rest
            .split_whitespace()
            .next()
            .expect("cargo tree package name")
            .to_owned();
        stack.truncate(depth);
        if depth > 0 {
            let parent = stack
                .get(depth - 1)
                .expect("parent for cargo tree depth")
                .clone();
            edges.insert((parent, name.clone()));
        }
        stack.push(name.clone());
        names.insert(name);
    }
    (names, edges)
}

/// Parses `wolfrs tree` branch glyphs into names and `(parent, child)` edges.
fn wolfrs_tree_graph(output: &str) -> (BTreeSet<String>, BTreeSet<(String, String)>) {
    let mut lines = output.lines().filter(|line| !line.trim().is_empty());
    let root = lines.next().expect("tree root").trim().to_owned();
    let mut names = BTreeSet::from([root.clone()]);
    let mut edges = BTreeSet::new();
    let mut stack = vec![root];
    for line in lines {
        if line.contains("(*)") {
            continue;
        }
        let characters: Vec<char> = line.chars().collect();
        let Some(marker) = characters
            .iter()
            .position(|character| *character == '├' || *character == '└')
        else {
            continue;
        };
        let depth = marker / 4;
        let name: String = characters[marker + 4..]
            .iter()
            .collect::<String>()
            .trim()
            .to_owned();
        let parent = stack.get(depth).expect("parent for tree depth").clone();
        edges.insert((parent, name.clone()));
        stack.truncate(depth + 1);
        stack.push(name.clone());
        names.insert(name);
    }
    (names, edges)
}

#[test]
fn tree_and_metadata_match_cargo_on_a_local_path_workspace() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path().join("ws");
    write_workspace(&root);

    // Real cargo: metadata graph and text tree.
    let cargo_metadata = std::process::Command::new(cargo_binary())
        .args(["metadata", "--format-version", "1", "--offline"])
        .current_dir(&root)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .expect("cargo metadata should run");
    assert!(
        cargo_metadata.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&cargo_metadata.stderr)
    );
    let cargo_metadata: serde_json::Value =
        serde_json::from_slice(&cargo_metadata.stdout).expect("cargo metadata JSON");
    let (cargo_packages, cargo_edges, cargo_root) = resolved_graph(&cargo_metadata);

    let cargo_tree = std::process::Command::new(cargo_binary())
        .args([
            "tree",
            "-p",
            "app",
            "--edges",
            "normal,build",
            "--prefix",
            "depth",
            "--offline",
        ])
        .current_dir(&root)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .expect("cargo tree should run");
    assert!(
        cargo_tree.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&cargo_tree.stderr)
    );
    let (cargo_tree_names, cargo_tree_edges) =
        cargo_tree_graph(std::str::from_utf8(&cargo_tree.stdout).expect("cargo tree is UTF-8"));

    // WOLFRS in an isolated home so no user registry cache leaks in.
    let home = directory.path().join("home");
    let wolfrs_home = directory.path().join("wolfrs-home");
    let cargo_home = directory.path().join("cargo-home");
    for path in [&home, &wolfrs_home, &cargo_home] {
        fs::create_dir_all(path).expect("home directory");
    }
    let mut command = wolfrs();
    command
        .arg("metadata")
        .current_dir(&root)
        .env_clear()
        .env("WOLFRS_HOME", &wolfrs_home)
        .env("CARGO_HOME", &cargo_home)
        .env("USERPROFILE", &home)
        .env("HOME", &home);
    let metadata_output = command.output().expect("wolfrs metadata should run");
    assert!(
        metadata_output.status.success(),
        "wolfrs metadata failed: {}",
        String::from_utf8_lossy(&metadata_output.stderr)
    );
    assert!(
        metadata_output.stderr.is_empty(),
        "unexpected fallback note: {}",
        String::from_utf8_lossy(&metadata_output.stderr)
    );
    let mine: serde_json::Value =
        serde_json::from_slice(&metadata_output.stdout).expect("wolfrs metadata JSON");
    let (mine_packages, mine_edges, mine_root) = resolved_graph(&mine);

    let mut command = wolfrs();
    command
        .arg("tree")
        .current_dir(&root)
        .env_clear()
        .env("WOLFRS_HOME", &wolfrs_home)
        .env("CARGO_HOME", &cargo_home)
        .env("USERPROFILE", &home)
        .env("HOME", &home);
    let tree_output = command.output().expect("wolfrs tree should run");
    assert!(
        tree_output.status.success(),
        "wolfrs tree failed: {}",
        String::from_utf8_lossy(&tree_output.stderr)
    );
    assert!(
        tree_output.stderr.is_empty(),
        "unexpected fallback note: {}",
        String::from_utf8_lossy(&tree_output.stderr)
    );
    let tree_text = std::str::from_utf8(&tree_output.stdout).expect("wolfrs tree is UTF-8");
    let (tree_names, tree_edges) = wolfrs_tree_graph(tree_text);

    assert_eq!(mine_root, cargo_root, "resolve root package");
    assert_eq!(
        mine_packages, cargo_packages,
        "resolved package closure must match cargo"
    );
    assert_eq!(
        mine_edges, cargo_edges,
        "resolved normal/build edges must match cargo"
    );
    assert_eq!(
        tree_names, cargo_tree_names,
        "tree packages must match `cargo tree`"
    );
    assert_eq!(
        tree_edges, cargo_tree_edges,
        "tree edges must match `cargo tree`"
    );
    assert_eq!(
        tree_edges, mine_edges,
        "tree and metadata must describe the same graph"
    );
}
