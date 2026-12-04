//! Resolved dependency graph model.

use std::collections::BTreeSet;

use semver::Version;

/// Whether an edge is a normal, dev, or build dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DependencyKind {
    /// Normal `[dependencies]`.
    Normal,
    /// `[dev-dependencies]`.
    Dev,
    /// `[build-dependencies]`.
    Build,
}

impl DependencyKind {
    /// Maps a registry index `kind` string.
    #[must_use]
    pub fn from_index(value: Option<&str>) -> Self {
        match value {
            Some("dev") => Self::Dev,
            Some("build") => Self::Build,
            _ => Self::Normal,
        }
    }

    /// Lowercase spelling used in metadata output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Dev => "dev",
            Self::Build => "build",
        }
    }
}

/// Cargo feature-unification mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverKind {
    /// Cargo resolver v1: unify features across host/target/dev.
    V1,
    /// Cargo resolver v2: no feature leakage between `build` and `dev` edges.
    V2,
    /// Cargo resolver v3: `V2` plus MSRV-aware preference.
    V3,
}

/// One selected package in the resolved graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPackage {
    /// Crate name.
    pub name: String,
    /// Selected version.
    pub version: Version,
    /// Effective enabled features.
    pub features: BTreeSet<String>,
    /// Native `links` name, when present.
    pub links: Option<String>,
    /// Whether the source version is yanked.
    pub yanked: bool,
    /// Names of selected dependencies (actual crate names).
    pub dependencies: BTreeSet<String>,
}

/// Final resolved dependency graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    /// Selected packages keyed by name.
    pub packages: std::collections::BTreeMap<String, ResolvedPackage>,
    /// Root package names.
    pub roots: BTreeSet<String>,
    /// Selected root version for a synthetic workspace root.
    pub root_version: Option<Version>,
}

impl Resolution {
    /// Returns a selected package.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&ResolvedPackage> {
        self.packages.get(name)
    }
}
