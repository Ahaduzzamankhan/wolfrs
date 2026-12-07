//! Deterministic, Cargo-compatible dependency resolution.
//!
//! This crate establishes the replaceable resolver boundary
//! and a [`semver::VersionReq`] → canonical `SemverRange` adapter. `pubgrub`
//! (MPL-2.0) is isolated behind `wolfrs-resolver`; no `pubgrub` type appears in
//! any public API; `SemverRange` is the `wolfrs-resolver` boundary type.
//!
//! Resolution core, feature unification (Cargo v2/v3), `links` uniqueness,
//! `petgraph` DAG, `wolfrs tree`, and `wolfrs metadata` build on this boundary.

pub mod error;
pub mod feature;
pub mod graph;
pub mod metadata;
pub mod model;
pub mod range;
pub mod resolve;

pub use error::{
    DUPLICATE_LINKS, INVALID_REQUIREMENT, NO_SOLUTION, RESOLVER_LIMIT, ResolveError,
    UNKNOWN_PACKAGE,
};
pub use feature::{ComputedFeatures, FeatureRequest, compute_features};
pub use graph::DependencyGraph;
pub use metadata::CargoMetadata;
pub use model::{DependencyKind, Resolution, ResolvedPackage, ResolverKind};
pub use range::{SemverRange, parse_req, ranges_from_req};
pub use resolve::{
    RootDependency, Snapshot, SnapshotProvider, feature_kind_allowed, pubgrub_select,
    pubgrub_select_with_msrv, resolve, resolve_with_msrv, resolve_with_target, target_matches,
    target_matches_with_features,
};
