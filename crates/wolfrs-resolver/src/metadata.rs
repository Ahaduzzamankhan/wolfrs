//! `cargo metadata`-compatible schema (format-version 1) subset.
//!
//! Mirrors Cargo's `--format-version 1` JSON shape for the fields WOLFRS can
//! populate from a resolved graph. Unavailable source/manifest/target details
//! are `null`/empty rather than fabricated. Not a full schema-parity claim.

use serde::Serialize;

use crate::model::Resolution;

/// `cargo metadata` root object.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CargoMetadata {
    /// Schema version; `1`.
    pub version: u32,
    /// Packages in the graph.
    pub packages: Vec<PackageMeta>,
    /// Workspace member package ids.
    pub workspace_members: Vec<String>,
    /// Workspace default members.
    pub workspace_default_members: Vec<String>,
    /// Resolve graph, or `null` with `--no-deps`-style input.
    pub resolve: Option<Resolve>,
    /// Workspace root directory.
    pub workspace_root: String,
    /// Target directory.
    pub target_directory: String,
    /// Free-form metadata.
    pub metadata: serde_json::Value,
}

/// One package (subset).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PackageMeta {
    /// Crate name.
    pub name: String,
    /// Version.
    pub version: String,
    /// Cargo package id (`name@version`).
    pub id: String,
    /// Registry source, `null` for local.
    pub source: Option<String>,
    /// SPDX license, when known.
    pub license: Option<String>,
    /// Description, when known.
    pub description: Option<String>,
    /// Dependencies.
    pub dependencies: Vec<DependencyMeta>,
    /// Feature table.
    pub features: std::collections::BTreeMap<String, Vec<String>>,
    /// Manifest path.
    pub manifest_path: Option<String>,
    /// Rust edition.
    pub edition: Option<String>,
    /// Native `links`.
    pub links: Option<String>,
}

/// One dependency edge (subset).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DependencyMeta {
    /// Alias/name.
    pub name: String,
    /// Registry source.
    pub source: Option<String>,
    /// SemVer requirement.
    pub req: String,
    /// `null`, `dev`, or `build`.
    pub kind: Option<String>,
    /// Optional.
    pub optional: bool,
    /// `uses_default_features`.
    pub uses_default_features: bool,
    /// Requested features.
    pub features: Vec<String>,
    /// Target constraint.
    pub target: Option<String>,
    /// Rename, when renamed.
    pub rename: Option<String>,
    /// Alternative registry.
    pub registry: Option<String>,
    /// Cargo `public = true` dependency.
    pub public: bool,
}

/// `resolve` object.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Resolve {
    /// Resolved nodes.
    pub nodes: Vec<ResolveNode>,
    /// Root package id.
    pub root: Option<String>,
}

/// `resolve.nodes[]`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ResolveNode {
    /// Package id.
    pub id: String,
    /// Dependency package ids.
    pub dependencies: Vec<String>,
    /// `deps` with kinds.
    pub deps: Vec<ResolveDep>,
    /// Enabled features.
    pub features: Vec<String>,
}

/// `resolve.nodes[].deps[]`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ResolveDep {
    /// Edge name.
    pub name: String,
    /// Target package id.
    pub pkg: String,
    /// `dep_kinds`.
    pub dep_kinds: Vec<DepKind>,
}

/// `dep_kinds[]`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DepKind {
    /// `null`, `dev`, `build`.
    pub kind: Option<String>,
    /// Target constraint.
    pub target: Option<String>,
}

/// Builds a `cargo metadata` schema subset from a resolved graph.
#[must_use]
pub fn from_resolution(
    resolution: &Resolution,
    workspace_root: &str,
    target_directory: &str,
) -> CargoMetadata {
    let mut packages = Vec::new();
    let mut nodes = Vec::new();
    let mut workspace_members = Vec::new();

    for package in resolution.packages.values() {
        let id = format!("{}@{}", package.name, package.version);
        let dependencies: Vec<String> = package
            .dependencies
            .iter()
            .map(|name| {
                resolution
                    .packages
                    .get(name)
                    .map(|dependency| format!("{}@{}", dependency.name, dependency.version))
                    .unwrap_or_else(|| name.clone())
            })
            .collect();
        let deps: Vec<ResolveDep> = package
            .dependencies
            .iter()
            .map(|name| ResolveDep {
                name: name.clone(),
                pkg: resolution
                    .packages
                    .get(name)
                    .map(|dependency| format!("{}@{}", dependency.name, dependency.version))
                    .unwrap_or_else(|| name.clone()),
                dep_kinds: vec![DepKind {
                    kind: None,
                    target: None,
                }],
            })
            .collect();

        packages.push(PackageMeta {
            name: package.name.clone(),
            version: package.version.to_string(),
            id: id.clone(),
            source: None,
            license: None,
            description: None,
            dependencies: Vec::new(),
            features: std::collections::BTreeMap::new(),
            manifest_path: None,
            edition: None,
            links: package.links.clone(),
        });
        nodes.push(ResolveNode {
            id: id.clone(),
            dependencies,
            deps,
            features: package.features.iter().cloned().collect(),
        });
        if resolution.roots.contains(&package.name) {
            workspace_members.push(id.clone());
        }
    }

    let root = workspace_members.first().cloned();
    CargoMetadata {
        version: 1,
        packages,
        workspace_members: workspace_members.clone(),
        workspace_default_members: workspace_members,
        resolve: Some(Resolve { nodes, root }),
        workspace_root: workspace_root.to_owned(),
        target_directory: target_directory.to_owned(),
        metadata: serde_json::Value::Null,
    }
}
