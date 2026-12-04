//! Typed Cargo manifest model.

use std::collections::BTreeMap;
use std::path::PathBuf;

use semver::{Version, VersionReq};
use wolfrs_core::PackageName;

use crate::error::ManifestError;

/// A value that may be inherited from `[workspace.package]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inheritable<T> {
    /// A literal value declared on the package.
    Value(T),
    /// The value comes from `[workspace.package]`.
    Workspace,
}

impl<T> Inheritable<T> {
    /// Returns the literal value, or `None` when inherited.
    #[must_use]
    pub const fn value(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Workspace => None,
        }
    }

    /// Returns whether the value is inherited from the workspace.
    #[must_use]
    pub const fn is_workspace(&self) -> bool {
        matches!(self, Self::Workspace)
    }
}

/// Rust edition declared by a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Edition {
    /// Rust 2015 edition.
    E2015,
    /// Rust 2018 edition.
    E2018,
    /// Rust 2021 edition.
    E2021,
    /// Rust 2024 edition.
    E2024,
}

impl Edition {
    /// Parses Cargo's edition spelling.
    pub fn parse(value: &str) -> Result<Self, ManifestError> {
        match value.trim() {
            "2015" => Ok(Self::E2015),
            "2018" => Ok(Self::E2018),
            "2021" => Ok(Self::E2021),
            "2024" => Ok(Self::E2024),
            _ => Err(ManifestError::InvalidEdition {
                value: value.to_owned(),
            }),
        }
    }

    /// Returns Cargo's edition spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::E2015 => "2015",
            Self::E2018 => "2018",
            Self::E2021 => "2021",
            Self::E2024 => "2024",
        }
    }

    /// Returns Cargo's default resolver for this edition.
    #[must_use]
    pub const fn default_resolver(self) -> Resolver {
        match self {
            Self::E2015 | Self::E2018 => Resolver::V1,
            Self::E2021 => Resolver::V2,
            Self::E2024 => Resolver::V3,
        }
    }
}

/// Cargo feature resolver generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Resolver {
    /// Resolver v1.
    V1,
    /// Resolver v2.
    V2,
    /// Resolver v3 (MSRV-aware).
    V3,
}

impl Resolver {
    /// Parses Cargo's resolver spelling.
    pub fn parse(value: &str) -> Result<Self, ManifestError> {
        match value.trim() {
            "1" => Ok(Self::V1),
            "2" => Ok(Self::V2),
            "3" => Ok(Self::V3),
            _ => Err(ManifestError::InvalidResolver {
                value: value.to_owned(),
            }),
        }
    }

    /// Returns Cargo's resolver spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V1 => "1",
            Self::V2 => "2",
            Self::V3 => "3",
        }
    }
}

/// Cargo `publish` policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Publish {
    /// Publishing to the default registry is allowed.
    Enabled,
    /// Publishing is disabled.
    Disabled,
    /// Publishing is restricted to the listed registries.
    Registries(Vec<String>),
}

/// Cargo `readme` setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Readme {
    /// Path to a README file (or `true` for the default file).
    Path(String),
    /// Documentation generation should not look for a README.
    Disabled,
}

/// Parsed `[package]` table.
#[derive(Clone, Debug)]
pub struct Package {
    /// Package name.
    pub name: PackageName,
    /// Package version, or workspace inheritance.
    pub version: Option<Inheritable<Version>>,
    /// Rust edition, or workspace inheritance.
    pub edition: Option<Inheritable<Edition>>,
    /// MSRV declared by the package.
    pub rust_version: Option<Inheritable<String>>,
    /// Package description.
    pub description: Option<Inheritable<String>>,
    /// SPDX license expression.
    pub license: Option<Inheritable<String>>,
    /// Path to a license file.
    pub license_file: Option<Inheritable<String>>,
    /// Package authors.
    pub authors: Option<Inheritable<Vec<String>>>,
    /// crates.io categories.
    pub categories: Option<Inheritable<Vec<String>>>,
    /// crates.io keywords.
    pub keywords: Option<Inheritable<Vec<String>>>,
    /// Project homepage.
    pub homepage: Option<Inheritable<String>>,
    /// Source repository.
    pub repository: Option<Inheritable<String>>,
    /// Documentation URL.
    pub documentation: Option<Inheritable<String>>,
    /// README setting.
    pub readme: Option<Inheritable<Readme>>,
    /// Files excluded from a package archive.
    pub exclude: Option<Inheritable<Vec<String>>>,
    /// Files included in a package archive.
    pub include: Option<Inheritable<Vec<String>>>,
    /// Publishing policy.
    pub publish: Option<Inheritable<Publish>>,
    /// Custom build script path.
    pub build: Option<String>,
    /// Native link name used by `-sys` crates.
    pub links: Option<String>,
    /// Default binary for `cargo run`.
    pub default_run: Option<String>,
    /// Arbitrary package metadata, including `package.metadata.wolfrs`.
    pub metadata: toml::Table,
    /// Explicit path to a workspace root selected by `package.workspace`.
    pub workspace_pointer: Option<PathBuf>,
}

impl Package {
    /// Returns the literal package version when it is not inherited.
    #[must_use]
    pub fn version_value(&self) -> Option<&Version> {
        self.version.as_ref().and_then(Inheritable::value)
    }

    /// Returns the literal package edition when it is not inherited.
    #[must_use]
    pub fn edition_value(&self) -> Option<Edition> {
        self.edition.as_ref().and_then(Inheritable::value).copied()
    }
}

/// One dependency declaration, including renamed and inherited dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    /// Key used in the dependency table (the rename alias, when present).
    pub name: String,
    /// Real package name when the dependency is renamed.
    pub package: Option<PackageName>,
    /// SemVer requirement.
    pub version: Option<VersionReq>,
    /// Local path dependency.
    pub path: Option<PathBuf>,
    /// Git repository URL.
    pub git: Option<String>,
    /// Git branch.
    pub branch: Option<String>,
    /// Git tag.
    pub tag: Option<String>,
    /// Git revision.
    pub rev: Option<String>,
    /// Named registry.
    pub registry: Option<String>,
    /// Inherit the declaration from `[workspace.dependencies]`.
    pub workspace: bool,
    /// Whether the dependency is optional.
    pub optional: bool,
    /// Whether default features are enabled.
    pub default_features: bool,
    /// Explicitly requested features.
    pub features: Vec<String>,
    /// Cargo `public = true` dependency.
    pub public: bool,
}

impl Dependency {
    /// Returns the package name after applying a rename.
    #[must_use]
    pub fn package_name(&self) -> &str {
        self.package
            .as_ref()
            .map_or(self.name.as_str(), PackageName::as_str)
    }

    /// Returns whether the dependency has a version, path, git, or workspace source.
    #[must_use]
    pub fn has_source(&self) -> bool {
        self.version.is_some() || self.path.is_some() || self.git.is_some() || self.workspace
    }
}

/// Dependency tables nested under a target condition.
#[derive(Clone, Debug, Default)]
pub struct TargetDependencies {
    /// Normal dependencies.
    pub dependencies: BTreeMap<String, Dependency>,
    /// Development dependencies.
    pub dev_dependencies: BTreeMap<String, Dependency>,
    /// Build dependencies.
    pub build_dependencies: BTreeMap<String, Dependency>,
}

/// One `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]`, or `[[bench]]` target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// Explicit target name.
    pub name: Option<String>,
    /// Explicit source path.
    pub path: Option<PathBuf>,
    /// Features required to build the target.
    pub required_features: Vec<String>,
    /// Rust crate types.
    pub crate_types: Vec<String>,
    /// Whether this is a procedural macro target.
    pub proc_macro: bool,
}

/// Typed `[lints]` table and its workspace-inheritance flag.
#[derive(Clone, Debug, Default)]
pub struct Lints {
    /// Whether lints are inherited from `[workspace.lints]`.
    pub workspace: bool,
    /// Local lint configuration.
    pub table: toml::Table,
}

/// Typed `[workspace.package]` inheritance source.
#[derive(Clone, Debug, Default)]
pub struct WorkspacePackage {
    /// Inherited version.
    pub version: Option<Version>,
    /// Inherited edition.
    pub edition: Option<Edition>,
    /// Inherited MSRV.
    pub rust_version: Option<String>,
    /// Inherited description.
    pub description: Option<String>,
    /// Inherited license expression.
    pub license: Option<String>,
    /// Inherited license file.
    pub license_file: Option<String>,
    /// Inherited authors.
    pub authors: Vec<String>,
    /// Inherited categories.
    pub categories: Vec<String>,
    /// Inherited keywords.
    pub keywords: Vec<String>,
    /// Inherited homepage.
    pub homepage: Option<String>,
    /// Inherited repository.
    pub repository: Option<String>,
    /// Inherited documentation URL.
    pub documentation: Option<String>,
    /// Inherited README setting.
    pub readme: Option<Readme>,
    /// Inherited exclude list.
    pub exclude: Vec<String>,
    /// Inherited include list.
    pub include: Vec<String>,
    /// Inherited publish policy.
    pub publish: Option<Publish>,
}

/// Typed `[workspace]` table.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceSection {
    /// Member path patterns.
    pub members: Vec<String>,
    /// Excluded path patterns.
    pub exclude: Vec<String>,
    /// Default member path patterns.
    pub default_members: Vec<String>,
    /// Explicit resolver generation.
    pub resolver: Option<Resolver>,
    /// Workspace-level dependency declarations.
    pub dependencies: BTreeMap<String, Dependency>,
    /// Workspace package inheritance source.
    pub package: WorkspacePackage,
    /// Workspace lint configuration.
    pub lints: toml::Table,
    /// Arbitrary workspace metadata.
    pub metadata: toml::Table,
}

/// Parsed and validated `Cargo.toml` document.
#[derive(Clone, Debug)]
pub struct Manifest {
    /// `[package]` table, absent in a virtual manifest.
    pub package: Option<Package>,
    /// `[workspace]` table, absent in a standalone package.
    pub workspace: Option<WorkspaceSection>,
    /// Normal dependencies.
    pub dependencies: BTreeMap<String, Dependency>,
    /// Development dependencies.
    pub dev_dependencies: BTreeMap<String, Dependency>,
    /// Build dependencies.
    pub build_dependencies: BTreeMap<String, Dependency>,
    /// Dependencies conditional on a target `cfg(...)`.
    pub target: BTreeMap<String, TargetDependencies>,
    /// Feature declarations.
    pub features: BTreeMap<String, Vec<String>>,
    /// Library target.
    pub lib: Option<Target>,
    /// Binary targets.
    pub bins: Vec<Target>,
    /// Example targets.
    pub examples: Vec<Target>,
    /// Test targets.
    pub tests: Vec<Target>,
    /// Benchmark targets.
    pub benches: Vec<Target>,
    /// `[profile.*]` tables.
    pub profile: toml::Table,
    /// `[patch.*]` tables.
    pub patch: toml::Table,
    /// `[replace]` table.
    pub replace: toml::Table,
    /// `[lints]` table.
    pub lints: Lints,
    /// Complete original TOML table for forward-compatible inspection.
    pub raw: toml::Table,
}

impl Manifest {
    /// Returns whether this is a virtual workspace manifest without `[package]`.
    #[must_use]
    pub fn is_virtual(&self) -> bool {
        self.package.is_none() && self.workspace.is_some()
    }

    /// Returns the effective feature resolver generation.
    #[must_use]
    pub fn resolver(&self) -> Resolver {
        if let Some(workspace) = &self.workspace
            && let Some(resolver) = workspace.resolver
        {
            return resolver;
        }
        self.package
            .as_ref()
            .and_then(Package::edition_value)
            .map_or(Resolver::V1, Edition::default_resolver)
    }
}
