//! Typed manifest, workspace, editor, and scaffolding errors.

use std::io;
use std::path::PathBuf;

use thiserror::Error;
use wolfrs_core::{ErrorCode, ErrorDomain, IdError, WolfError};

/// Error code for manifest I/O, parsing, and size-limit failures.
pub const MANIFEST_IO: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 1);
/// Error code for an invalid manifest field or dependency declaration.
pub const INVALID_MANIFEST: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 2);
/// Error code for invalid feature declarations or cycles.
pub const INVALID_FEATURE: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 3);
/// Error code for workspace discovery and inheritance failures.
pub const WORKSPACE_ERROR: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 4);
/// Error code for project scaffolding conflicts and filesystem failures.
pub const SCAFFOLD_ERROR: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 5);
/// Error code for lossless manifest mutation failures.
pub const MANIFEST_EDIT: ErrorCode = ErrorCode::new(ErrorDomain::Manifest, 6);

/// Failure raised while parsing, discovering, editing, or scaffolding manifests.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// A manifest or workspace member file could not be read.
    #[error("could not read manifest `{path}`")]
    Read {
        /// Path that failed to read.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// A manifest is not valid TOML.
    #[error("could not parse manifest `{path}`")]
    Parse {
        /// Path that failed to parse.
        path: PathBuf,
        /// Underlying TOML failure.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// A manifest exceeded the 10 MiB safety limit.
    #[error("manifest `{path}` is {size} bytes, exceeding the {limit}-byte limit")]
    TooLarge {
        /// Path whose size was rejected.
        path: PathBuf,
        /// Observed size in bytes.
        size: u64,
        /// Configured limit in bytes.
        limit: u64,
    },
    /// A package table omitted its required name.
    #[error("manifest `{path}` has a [package] table without a name")]
    MissingPackageName {
        /// Manifest path or logical label.
        path: PathBuf,
    },
    /// A package name violates crates.io naming rules.
    #[error("invalid package name `{name}`")]
    InvalidPackageName {
        /// Rejected name.
        name: String,
        /// Validation failure.
        #[source]
        source: IdError,
    },
    /// A package version is not valid SemVer.
    #[error("invalid package version `{value}`")]
    InvalidVersion {
        /// Rejected version text.
        value: String,
        /// SemVer parser failure.
        #[source]
        source: semver::Error,
    },
    /// A dependency version requirement is not valid SemVer syntax.
    #[error("dependency `{dependency}` has an invalid version requirement `{value}`")]
    InvalidVersionRequirement {
        /// Dependency key.
        dependency: String,
        /// Rejected requirement text.
        value: String,
        /// SemVer parser failure.
        #[source]
        source: semver::Error,
    },
    /// A dependency declaration is contradictory or incomplete.
    #[error("dependency `{dependency}` is invalid: {reason}")]
    InvalidDependency {
        /// Dependency key.
        dependency: String,
        /// Why the declaration was rejected.
        reason: String,
    },
    /// A package edition is not one of Cargo's supported editions.
    #[error("invalid edition `{value}`; expected 2015, 2018, 2021, or 2024")]
    InvalidEdition {
        /// Rejected edition text.
        value: String,
    },
    /// A workspace resolver is not one of Cargo's supported resolvers.
    #[error("invalid resolver `{value}`; expected 1, 2, or 3")]
    InvalidResolver {
        /// Rejected resolver text.
        value: String,
    },
    /// A `[features]` entry references an unknown dependency or feature.
    #[error("feature `{feature}` entry `{spec}` is invalid: {reason}")]
    InvalidFeature {
        /// Feature being declared.
        feature: String,
        /// Offending entry.
        spec: String,
        /// Why the entry was rejected.
        reason: String,
    },
    /// Feature declarations contain a cycle.
    #[error("feature cycle detected: {path}")]
    FeatureCycle {
        /// Human-readable cycle path.
        path: String,
    },
    /// Workspace discovery or inheritance failed.
    #[error("workspace error: {reason}")]
    Workspace {
        /// Explanation of the failure.
        reason: String,
    },
    /// A workspace member resolves outside the workspace root under strict
    /// trust policy.
    #[error("workspace member `{member}` escapes workspace root `{root}`")]
    MemberOutsideRoot {
        /// Member path.
        member: PathBuf,
        /// Workspace root.
        root: PathBuf,
    },
    /// A requested manifest does not exist.
    #[error("manifest `{path}` does not exist")]
    MissingManifest {
        /// Missing path.
        path: PathBuf,
    },
    /// Project scaffolding would overwrite an existing manifest or source file.
    #[error("cannot scaffold into `{path}`: {reason}")]
    ScaffoldConflict {
        /// Conflicting path.
        path: PathBuf,
        /// Explanation of the conflict.
        reason: String,
    },
    /// Project scaffolding could not write a file.
    #[error("could not create `{path}`")]
    ScaffoldIo {
        /// Path that failed.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// An edited manifest could not be written atomically.
    #[error("could not write manifest `{path}`")]
    Write {
        /// Manifest path.
        path: PathBuf,
        /// Underlying I/O failure.
        #[source]
        source: io::Error,
    },
    /// Git initialization failed.
    #[error("could not initialize a Git repository in `{path}`")]
    Vcs {
        /// Directory where `git init` ran.
        path: PathBuf,
        /// Underlying process or I/O failure.
        #[source]
        source: io::Error,
    },
    /// A lossless `toml_edit` mutation failed.
    #[error("could not edit manifest `{path}`: {reason}")]
    Edit {
        /// Manifest path.
        path: PathBuf,
        /// Parser or shape failure.
        reason: String,
    },
}

impl ManifestError {
    /// Returns the stable machine-readable code for this failure.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Read { .. } | Self::Parse { .. } | Self::TooLarge { .. } | Self::Write { .. } => {
                MANIFEST_IO
            }
            Self::MissingPackageName { .. }
            | Self::InvalidPackageName { .. }
            | Self::InvalidVersion { .. }
            | Self::InvalidVersionRequirement { .. }
            | Self::InvalidDependency { .. }
            | Self::InvalidEdition { .. }
            | Self::InvalidResolver { .. }
            | Self::MissingManifest { .. } => INVALID_MANIFEST,
            Self::InvalidFeature { .. } | Self::FeatureCycle { .. } => INVALID_FEATURE,
            Self::Workspace { .. } | Self::MemberOutsideRoot { .. } => WORKSPACE_ERROR,
            Self::ScaffoldConflict { .. } | Self::ScaffoldIo { .. } | Self::Vcs { .. } => {
                SCAFFOLD_ERROR
            }
            Self::Edit { .. } => MANIFEST_EDIT,
        }
    }

    /// Returns an actionable remediation hint where one is known.
    #[must_use]
    pub const fn remediation(&self) -> Option<&'static str> {
        match self {
            Self::Read { .. } | Self::Parse { .. } => {
                Some("Check the manifest path and TOML syntax, then retry.")
            }
            Self::Write { .. } => {
                Some("Check file permissions and available disk space, then retry.")
            }
            Self::TooLarge { .. } => Some(
                "Cargo manifests must stay below 10 MiB; split the workspace or remove generated data.",
            ),
            Self::MissingPackageName { .. } => Some("Add `name = \"my-package\"` under [package]."),
            Self::InvalidPackageName { .. } => Some(
                "Package names must start with an ASCII letter and contain only letters, digits, `-`, and `_`.",
            ),
            Self::InvalidVersion { .. } | Self::InvalidVersionRequirement { .. } => {
                Some("Use Cargo-compatible SemVer such as `1.2.3` or `^1.2`.")
            }
            Self::InvalidDependency { .. } => {
                Some("Specify exactly one of `version`, `path`, `git`, or `workspace = true`.")
            }
            Self::InvalidEdition { .. } => Some("Use edition `2015`, `2018`, `2021`, or `2024`."),
            Self::InvalidResolver { .. } => Some("Use resolver `1`, `2`, or `3`."),
            Self::InvalidFeature { .. } | Self::FeatureCycle { .. } => Some(
                "Check `dep:name`, `name?/feature`, and local feature references in [features].",
            ),
            Self::Workspace { .. } | Self::MemberOutsideRoot { .. } => {
                Some("Check `workspace.members`, `workspace.exclude`, and member Cargo.toml paths.")
            }
            Self::MissingManifest { .. } => {
                Some("Run `wolfrs init` or `wolfrs new` to create a manifest.")
            }
            Self::ScaffoldConflict { .. } => {
                Some("Choose an empty destination or remove the conflicting files.")
            }
            Self::ScaffoldIo { .. } | Self::Vcs { .. } => {
                Some("Check directory permissions and available disk space, then retry.")
            }
            Self::Edit { .. } => Some("Check the manifest TOML syntax before editing it."),
        }
    }
}

impl From<ManifestError> for WolfError {
    fn from(error: ManifestError) -> Self {
        let code = error.code();
        let message = error.to_string();
        let remediation = error.remediation();
        let mut wolf = WolfError::for_domain(code, message).with_source(error);
        if let Some(remediation) = remediation {
            wolf = wolf.with_remediation(remediation);
        }
        wolf
    }
}
