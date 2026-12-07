//! Resolution core, feature, links, and DAG tests.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;

use semver::VersionReq;
use wolfrs_registry::{IndexDependency, IndexVersion};
use wolfrs_resolver::{
    DependencyGraph, DependencyKind, FeatureRequest, ResolverKind, RootDependency, Snapshot,
    compute_features, resolve,
};

const CHECKSUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn dep(name: &str, req: &str) -> IndexDependency {
    IndexDependency {
        name: name.to_owned(),
        req: req.to_owned(),
        ..Default::default()
    }
}

fn version(name: &str, vers: &str, deps: Vec<IndexDependency>) -> IndexVersion {
    IndexVersion {
        name: name.to_owned(),
        vers: vers.to_owned(),
        deps,
        cksum: CHECKSUM.to_owned(),
        features: BTreeMap::new(),
        features2: BTreeMap::new(),
        yanked: false,
        links: None,
        rust_version: None,
        v: None,
    }
}

fn root(name: &str, req: &str) -> RootDependency {
    RootDependency {
        name: name.to_owned(),
        package: None,
        req: VersionReq::parse(req).expect("req"),
        kind: DependencyKind::Normal,
        optional: false,
        default_features: true,
        features: Vec::new(),
    }
}

#[test]
fn resolves_newest_satisfying_and_backtracks() {
    let mut snapshot = Snapshot::new();
    snapshot.add(
        "a",
        vec![version("a", "1.0.0", vec![]), version("a", "1.2.0", vec![])],
    );
    snapshot.add("b", vec![version("b", "1.0.0", vec![dep("a", "=1.0.0")])]);

    // root a=1.2 conflicts with b's a=1.0.0; solver backtracks to a=1.0.0.
    let resolution = resolve(
        &snapshot,
        &[root("a", "1"), root("b", "1")],
        ResolverKind::V3,
    )
    .expect("resolve");
    assert_eq!(resolution.packages["a"].version.to_string(), "1.0.0");
    assert_eq!(resolution.packages["b"].version.to_string(), "1.0.0");
    assert!(resolution.packages["b"].dependencies.contains("a"));
}

/// The real-world graph that motivated multi-version resolution: `sha2`
/// 0.10.9 needs `cpufeatures ^0.2`, while `blake3` 1.8.9 needs
/// `cpufeatures ^0.3`. Cargo locks both versions; the resolver must do the
/// same instead of failing with "no solution".
#[test]
fn resolves_sha2_and_blake3_with_two_cpufeatures_versions() {
    let mut snapshot = Snapshot::new();
    snapshot.add(
        "sha2",
        vec![version(
            "sha2",
            "0.10.9",
            vec![dep("cpufeatures", "^0.2.0"), dep("digest", "^0.10.7")],
        )],
    );
    snapshot.add("digest", vec![version("digest", "0.10.7", vec![])]);
    snapshot.add(
        "blake3",
        vec![version(
            "blake3",
            "1.8.9",
            vec![
                dep("cpufeatures", "^0.3.0"),
                dep("cfg-if", "^1.0.0"),
                dep("constant_time_eq", "^0.3.0"),
            ],
        )],
    );
    snapshot.add("cfg-if", vec![version("cfg-if", "1.0.0", vec![])]);
    snapshot.add(
        "constant_time_eq",
        vec![version("constant_time_eq", "0.3.1", vec![])],
    );
    snapshot.add(
        "cpufeatures",
        vec![
            version("cpufeatures", "0.2.17", vec![]),
            version("cpufeatures", "0.3.1", vec![]),
        ],
    );

    let resolution = resolve(
        &snapshot,
        &[root("sha2", "=0.10.9"), root("blake3", "=1.8.9")],
        ResolverKind::V3,
    )
    .expect("multi-version resolve");

    let older = resolution
        .packages
        .get("cpufeatures@0.2.17")
        .expect("cpufeatures 0.2.17 is locked");
    let newer = resolution
        .packages
        .get("cpufeatures@0.3.1")
        .expect("cpufeatures 0.3.1 is locked");
    assert_eq!(older.name, "cpufeatures");
    assert_eq!(newer.name, "cpufeatures");
    assert_eq!(older.version.to_string(), "0.2.17");
    assert_eq!(newer.version.to_string(), "0.3.1");

    assert!(
        resolution.packages["sha2"]
            .dependencies
            .contains("cpufeatures@0.2.17"),
        "sha2 -> {:?}",
        resolution.packages["sha2"].dependencies
    );
    assert!(
        resolution.packages["blake3"]
            .dependencies
            .contains("cpufeatures@0.3.1"),
        "blake3 -> {:?}",
        resolution.packages["blake3"].dependencies
    );
}

#[test]
fn yanked_versions_are_not_selected_when_unyanked_exist() {
    let mut snapshot = Snapshot::new();
    let mut yanked = version("a", "2.0.0", vec![]);
    yanked.yanked = true;
    snapshot.add("a", vec![version("a", "1.0.0", vec![]), yanked]);
    let resolution = resolve(&snapshot, &[root("a", "1")], ResolverKind::V2).expect("resolve");
    assert_eq!(resolution.packages["a"].version.to_string(), "1.0.0");
}

#[test]
fn no_solution_is_reported() {
    let mut snapshot = Snapshot::new();
    snapshot.add("a", vec![version("a", "1.0.0", vec![])]);
    let result = resolve(&snapshot, &[root("a", "2")], ResolverKind::V1);
    assert!(result.is_err());
}

#[test]
fn duplicate_links_are_rejected() {
    let mut snapshot = Snapshot::new();
    let mut a = version("a", "1.0.0", vec![]);
    a.links = Some("native".to_owned());
    let mut b = version("b", "1.0.0", vec![]);
    b.links = Some("native".to_owned());
    snapshot.add("a", vec![a]);
    snapshot.add("b", vec![b]);
    let result = resolve(
        &snapshot,
        &[root("a", "1"), root("b", "1")],
        ResolverKind::V2,
    );
    assert!(result.is_err(), "duplicate links must be rejected");
}

#[test]
fn local_feature_closure_resolves_defaults_and_dep_specs() {
    let mut features = BTreeMap::new();
    features.insert("default".to_owned(), vec!["std".to_owned()]);
    features.insert("std".to_owned(), vec![]);
    features.insert("serde".to_owned(), vec!["dep:serde".to_owned()]);
    let mut v = version(
        "demo",
        "1.0.0",
        vec![IndexDependency {
            name: "serde".to_owned(),
            req: "1".to_owned(),
            optional: true,
            ..Default::default()
        }],
    );
    v.features = features;

    let computed = compute_features(
        &v,
        &FeatureRequest {
            features: ["serde".to_owned()].into_iter().collect(),
            default_features: true,
            optional_deps: Default::default(),
        },
    );
    assert!(computed.enabled.contains("default"));
    assert!(computed.enabled.contains("std"));
    assert!(computed.enabled.contains("serde"));
    assert!(
        computed.optional_deps.contains("serde"),
        "feature `serde` enables optional dep"
    );
}

#[test]
fn petgraph_dag_and_tree_render() {
    let mut snapshot = Snapshot::new();
    snapshot.add("app", vec![version("app", "0.1.0", vec![dep("lib", "1")])]);
    snapshot.add("lib", vec![version("lib", "1.0.0", vec![])]);
    let resolution =
        resolve(&snapshot, &[root("app", "0.1.0")], ResolverKind::V2).expect("resolve");

    let graph = DependencyGraph::from_resolution(&resolution);
    assert_eq!(graph.node_count(), 2);
    assert_eq!(graph.edge_count(), 1);
    assert!(!graph.is_cyclic());
    assert!(graph.topological_order().is_some());
    let tree = graph.render_tree(&resolution, "app");
    assert!(tree.contains("app"), "tree: {tree}");
    assert!(tree.contains("└── lib"), "tree: {tree}");
}

#[test]
fn pubgrub_resolve_is_called_and_matches_backtracking() {
    let mut snapshot = Snapshot::new();
    snapshot.add(
        "a",
        vec![version("a", "1.0.0", vec![]), version("a", "1.2.0", vec![])],
    );
    snapshot.add("b", vec![version("b", "1.0.0", vec![dep("a", "=1.0.0")])]);
    let roots = vec![root("a", "1"), root("b", "1")];

    let pubgrub = wolfrs_resolver::pubgrub_select(&snapshot, &roots).expect("pubgrub");
    assert_eq!(pubgrub["a"].to_string(), "1.0.0");
    assert_eq!(pubgrub["b"].to_string(), "1.0.0");

    let backtracking = resolve(&snapshot, &roots, ResolverKind::V3).expect("backtracking");
    assert_eq!(pubgrub["a"], backtracking.packages["a"].version);
    assert_eq!(pubgrub["b"], backtracking.packages["b"].version);
}

#[test]
fn optional_dependency_is_re_fed_and_re_solved() {
    let mut snapshot = Snapshot::new();
    snapshot.add(
        "app",
        vec![version(
            "app",
            "0.1.0",
            vec![IndexDependency {
                name: "extra".to_owned(),
                req: "1".to_owned(),
                optional: true,
                features: vec![],
                default_features: false,
                ..Default::default()
            }],
        )],
    );
    snapshot.add("extra", vec![version("extra", "1.0.0", vec![])]);

    // No feature enabled -> `extra` not selected.
    let bare = resolve(&snapshot, &[root("app", "0.1.0")], ResolverKind::V2).expect("bare");
    assert!(
        !bare.packages.contains_key("extra"),
        "optional not enabled: {:?}",
        bare.packages.keys()
    );

    // Request feature `extra` -> re-feed + re-solve includes `extra`.
    let enabled = RootDependency {
        name: "app".to_owned(),
        package: None,
        req: VersionReq::parse("0.1.0").expect("req"),
        kind: DependencyKind::Normal,
        optional: false,
        default_features: true,
        features: vec!["extra".to_owned()],
    };
    let with_extra = resolve(&snapshot, &[enabled], ResolverKind::V2).expect("with extra");
    assert!(
        with_extra.packages.contains_key("extra"),
        "optional re-fed: {:?}",
        with_extra.packages.keys()
    );
}

#[test]
fn resolver_v1_shares_build_features_but_v2_does_not() {
    let mut snapshot = Snapshot::new();
    // `app` has a normal dep on `lib`, plus a build-dep on `lib` requesting `extra`.
    snapshot.add(
        "app",
        vec![version(
            "app",
            "0.1.0",
            vec![
                dep("lib", "1"),
                IndexDependency {
                    name: "lib".to_owned(),
                    req: "1".to_owned(),
                    kind: Some("build".to_owned()),
                    features: vec!["extra".to_owned()],
                    ..Default::default()
                },
            ],
        )],
    );
    let mut lib = version("lib", "1.0.0", vec![]);
    let mut features = std::collections::BTreeMap::new();
    features.insert("extra".to_owned(), vec![]);
    lib.features = features;
    snapshot.add("lib", vec![lib]);

    let v1 = resolve(&snapshot, &[root("app", "0.1.0")], ResolverKind::V1).expect("v1");
    let v2 = resolve(&snapshot, &[root("app", "0.1.0")], ResolverKind::V2).expect("v2");
    assert!(
        v1.packages["lib"].features.contains("extra"),
        "v1 shares build features: {:?}",
        v1.packages["lib"].features
    );
    assert!(
        !v2.packages["lib"].features.contains("extra"),
        "v2 does not leak build features: {:?}",
        v2.packages["lib"].features
    );
}

#[test]
fn target_cfg_filtering_2c() {
    let mut snapshot = Snapshot::new();
    snapshot.add(
        "app",
        vec![version(
            "app",
            "0.1.0",
            vec![
                dep("common", "1"),
                IndexDependency {
                    name: "winonly".to_owned(),
                    req: "1".to_owned(),
                    target: Some("cfg(windows)".to_owned()),
                    ..Default::default()
                },
                IndexDependency {
                    name: "unixonly".to_owned(),
                    req: "1".to_owned(),
                    target: Some("cfg(unix)".to_owned()),
                    ..Default::default()
                },
                IndexDependency {
                    name: "msvc".to_owned(),
                    req: "1".to_owned(),
                    target: Some("cfg(target_env=\"msvc\")".to_owned()),
                    ..Default::default()
                },
            ],
        )],
    );
    for name in ["common", "winonly", "unixonly", "msvc"] {
        snapshot.add(name, vec![version(name, "1.0.0", vec![])]);
    }

    let target = wolfrs_core::TargetTriple::new("x86_64-pc-windows-msvc").expect("triple");
    let r = wolfrs_resolver::resolve_with_target(
        &snapshot,
        &[root("app", "0.1.0")],
        ResolverKind::V2,
        &target,
    )
    .expect("resolve");
    assert!(r.packages.contains_key("common"));
    assert!(
        r.packages.contains_key("winonly"),
        "cfg(windows) on windows target"
    );
    assert!(
        !r.packages.contains_key("unixonly"),
        "cfg(unix) excluded on windows"
    );
    assert!(r.packages.contains_key("msvc"), "cfg(target_env=msvc)");

    let linux = wolfrs_core::TargetTriple::new("x86_64-unknown-linux-gnu").expect("triple");
    let r = wolfrs_resolver::resolve_with_target(
        &snapshot,
        &[root("app", "0.1.0")],
        ResolverKind::V2,
        &linux,
    )
    .expect("resolve");
    assert!(r.packages.contains_key("unixonly"));
    assert!(!r.packages.contains_key("winonly"));
}
