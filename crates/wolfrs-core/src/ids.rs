//! Strongly typed package, source, and target identifiers.

use std::fmt;
use std::str::FromStr;

use semver::Version;
use thiserror::Error;

const MAX_PACKAGE_NAME_BYTES: usize = 64;
const MAX_SOURCE_ID_BYTES: usize = 4_096;
const MAX_TARGET_TRIPLE_BYTES: usize = 128;

/// Error returned when an identifier is malformed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IdError {
    /// A package name was empty.
    #[error("package name cannot be empty")]
    EmptyPackageName,
    /// A package name exceeded the crates.io length limit.
    #[error("package name `{name}` is longer than {MAX_PACKAGE_NAME_BYTES} bytes")]
    PackageNameTooLong {
        /// Offending package name.
        name: String,
    },
    /// A package name did not begin with an ASCII letter.
    #[error("package name `{name}` must start with an ASCII letter")]
    PackageNameMustStartWithLetter {
        /// Offending package name.
        name: String,
    },
    /// A package name contained a character crates.io does not allow.
    #[error("package name `{name}` contains invalid character `{character}`")]
    InvalidPackageNameCharacter {
        /// Offending package name.
        name: String,
        /// The invalid character.
        character: char,
    },
    /// A source identifier was empty.
    #[error("source identifier cannot be empty")]
    EmptySourceId,
    /// A source identifier exceeded the safety limit.
    #[error("source identifier is longer than {MAX_SOURCE_ID_BYTES} bytes")]
    SourceIdTooLong,
    /// A source identifier contained whitespace or control characters.
    #[error("source identifier contains whitespace or control characters")]
    InvalidSourceId,
    /// A source identifier did not use a recognized Cargo source prefix.
    #[error(
        "source identifier `{value}` is not recognized; expected a `registry+`, `sparse+`, `git+`, `path+`, or `file://` prefix"
    )]
    UnrecognizedSourceId {
        /// Offending source identifier.
        value: String,
    },
    /// A source identifier was missing its location component.
    #[error("source identifier `{value}` is missing its location")]
    MissingSourceLocation {
        /// Offending source identifier.
        value: String,
    },
    /// A target triple was empty.
    #[error("target triple cannot be empty")]
    EmptyTargetTriple,
    /// A target triple exceeded the safety limit.
    #[error("target triple `{triple}` is longer than {MAX_TARGET_TRIPLE_BYTES} bytes")]
    TargetTripleTooLong {
        /// Offending target triple.
        triple: String,
    },
    /// A target triple contained non-ASCII characters.
    #[error("target triple `{triple}` contains non-ASCII characters")]
    NonAsciiTargetTriple {
        /// Offending target triple.
        triple: String,
    },
    /// A target triple had an invalid shape.
    #[error("target triple `{triple}` is malformed: {reason}")]
    MalformedTargetTriple {
        /// Offending target triple.
        triple: String,
        /// Why the triple was rejected.
        reason: &'static str,
    },
}

/// A validated crates.io-compatible package name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageName(String);

impl PackageName {
    /// Validates and creates a package name.
    pub fn new(name: impl Into<String>) -> Result<Self, IdError> {
        let name = name.into();
        validate_package_name(&name)?;
        Ok(Self(name))
    }

    /// Returns the package name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackageName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for PackageName {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

/// Canonical identity of a package: name, version, and source.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageId {
    name: String,
    version: Version,
    source: SourceId,
}

impl PackageId {
    /// Creates a package identity after validating the package name.
    pub fn new(
        name: impl Into<String>,
        version: Version,
        source: SourceId,
    ) -> Result<Self, IdError> {
        let name = name.into();
        validate_package_name(&name)?;
        Ok(Self {
            name,
            version,
            source,
        })
    }

    /// Creates a package identity sourced from crates.io.
    pub fn crates_io(name: impl Into<String>, version: Version) -> Result<Self, IdError> {
        Self::new(name, version, SourceId::crates_io())
    }

    /// Returns the package name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the package version.
    #[must_use]
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Returns the package source.
    #[must_use]
    pub fn source(&self) -> &SourceId {
        &self.source
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {} ({})",
            self.name, self.version, self.source
        )
    }
}

fn validate_package_name(name: &str) -> Result<(), IdError> {
    if name.is_empty() {
        return Err(IdError::EmptyPackageName);
    }
    if name.len() > MAX_PACKAGE_NAME_BYTES {
        return Err(IdError::PackageNameTooLong {
            name: name.to_owned(),
        });
    }
    let mut characters = name.chars();
    match characters.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => {
            return Err(IdError::PackageNameMustStartWithLetter {
                name: name.to_owned(),
            });
        }
    }
    for character in characters {
        if !(character.is_ascii_alphanumeric() || character == '-' || character == '_') {
            return Err(IdError::InvalidPackageNameCharacter {
                name: name.to_owned(),
                character,
            });
        }
    }
    Ok(())
}

/// Cargo source kind encoded in a [`SourceId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceKind {
    /// The public crates.io registry.
    CratesIo,
    /// A registry served over Cargo's sparse HTTP protocol.
    SparseRegistry,
    /// A registry served over the legacy Git index protocol.
    Registry,
    /// A Git repository source.
    Git,
    /// A local path source.
    Path,
    /// A local file registry or vendor directory.
    Local,
}

impl SourceKind {
    /// Returns the canonical Cargo prefix for this source kind.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::CratesIo | Self::Registry => "registry+",
            Self::SparseRegistry => "sparse+",
            Self::Git => "git+",
            Self::Path => "path+",
            Self::Local => "file://",
        }
    }
}

/// Canonical Cargo source identifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId {
    kind: SourceKind,
    canonical: String,
}

impl SourceId {
    /// Canonical source identifier for crates.io.
    pub const CRATES_IO: &'static str = "registry+https://github.com/rust-lang/crates.io-index";

    /// Sparse crates.io identifier accepted during parsing and normalized to
    /// [`SourceId::CRATES_IO`] per `TD-006`.
    pub const CRATES_IO_SPARSE: &'static str = "sparse+https://index.crates.io/";

    /// Returns the canonical crates.io source identifier.
    #[must_use]
    pub fn crates_io() -> Self {
        Self {
            kind: SourceKind::CratesIo,
            canonical: Self::CRATES_IO.to_owned(),
        }
    }

    /// Parses a canonical Cargo source identifier.
    ///
    /// The crates.io sparse URL is normalized to the canonical registry URL so
    /// lockfiles produced by WOLFRS match Cargo's text format.
    pub fn parse(value: &str) -> Result<Self, IdError> {
        if value.is_empty() {
            return Err(IdError::EmptySourceId);
        }
        if value.len() > MAX_SOURCE_ID_BYTES {
            return Err(IdError::SourceIdTooLong);
        }
        if value.chars().any(|character| {
            character.is_whitespace() || character.is_control() || !character.is_ascii()
        }) {
            return Err(IdError::InvalidSourceId);
        }

        let without_trailing_slash = value.strip_suffix('/').unwrap_or(value);
        if value == Self::CRATES_IO
            || without_trailing_slash == Self::CRATES_IO_SPARSE.trim_end_matches('/')
        {
            return Ok(Self::crates_io());
        }

        let kind = if value.starts_with("sparse+") {
            SourceKind::SparseRegistry
        } else if value.starts_with("registry+") {
            SourceKind::Registry
        } else if value.starts_with("git+") {
            SourceKind::Git
        } else if value.starts_with("path+") {
            SourceKind::Path
        } else if value.starts_with("file://") {
            SourceKind::Local
        } else {
            return Err(IdError::UnrecognizedSourceId {
                value: value.to_owned(),
            });
        };

        let prefix = kind.prefix();
        if value.len() == prefix.len() {
            return Err(IdError::MissingSourceLocation {
                value: value.to_owned(),
            });
        }

        Ok(Self {
            kind,
            canonical: value.to_owned(),
        })
    }

    /// Returns the source kind.
    #[must_use]
    pub const fn kind(&self) -> SourceKind {
        self.kind
    }

    /// Returns the canonical source string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.canonical
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.canonical.fmt(formatter)
    }
}

impl FromStr for SourceId {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

/// A validated Rust target triple such as `x86_64-pc-windows-msvc`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TargetTriple(String);

impl TargetTriple {
    /// Validates and creates a target triple.
    pub fn new(triple: impl Into<String>) -> Result<Self, IdError> {
        let triple = triple.into();
        validate_target_triple(&triple)?;
        Ok(Self(triple))
    }

    /// Returns the target triple of the host that compiled WOLFRS.
    ///
    /// The mapping covers all five Tier-1 targets; other hosts receive a
    /// conservative `<arch>-unknown-<os>` fallback.
    #[must_use]
    pub fn host() -> Self {
        let triple = match (std::env::consts::ARCH, std::env::consts::OS) {
            ("x86_64", "windows") => "x86_64-pc-windows-msvc".to_owned(),
            ("x86_64", "linux") => "x86_64-unknown-linux-gnu".to_owned(),
            ("aarch64", "linux") => "aarch64-unknown-linux-gnu".to_owned(),
            ("aarch64", "macos") => "aarch64-apple-darwin".to_owned(),
            ("x86_64", "macos") => "x86_64-apple-darwin".to_owned(),
            (architecture, operating_system) => {
                format!("{architecture}-unknown-{operating_system}")
            }
        };
        Self(triple)
    }

    /// Returns the triple as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TargetTriple {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for TargetTriple {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

fn validate_target_triple(triple: &str) -> Result<(), IdError> {
    if triple.is_empty() {
        return Err(IdError::EmptyTargetTriple);
    }
    if triple.len() > MAX_TARGET_TRIPLE_BYTES {
        return Err(IdError::TargetTripleTooLong {
            triple: triple.to_owned(),
        });
    }
    if !triple.is_ascii() {
        return Err(IdError::NonAsciiTargetTriple {
            triple: triple.to_owned(),
        });
    }

    let mut components = 1_usize;
    let mut current_component_length = 0_usize;
    for character in triple.chars() {
        if character == '-' {
            if current_component_length == 0 {
                return Err(IdError::MalformedTargetTriple {
                    triple: triple.to_owned(),
                    reason: "components cannot be empty",
                });
            }
            components += 1;
            current_component_length = 0;
        } else if character.is_ascii_alphanumeric() || character == '_' || character == '.' {
            current_component_length += 1;
        } else {
            return Err(IdError::MalformedTargetTriple {
                triple: triple.to_owned(),
                reason: "only ASCII alphanumerics, `-`, `_`, and `.` are allowed",
            });
        }
    }

    if current_component_length == 0 {
        return Err(IdError::MalformedTargetTriple {
            triple: triple.to_owned(),
            reason: "the final component cannot be empty",
        });
    }
    if components < 2 {
        return Err(IdError::MalformedTargetTriple {
            triple: triple.to_owned(),
            reason: "at least an architecture and an operating system are required",
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(value: &str) -> Version {
        Version::parse(value).expect("test version must be valid")
    }

    #[test]
    fn package_names_are_validated() {
        assert!(PackageId::crates_io("serde", version("1.0.0")).is_ok());
        assert!(PackageId::crates_io("my_crate-2", version("1.0.0")).is_ok());
        assert_eq!(
            PackageId::crates_io("", version("1.0.0")),
            Err(IdError::EmptyPackageName)
        );
        assert!(matches!(
            PackageId::crates_io("2fast", version("1.0.0")),
            Err(IdError::PackageNameMustStartWithLetter { .. })
        ));
        assert!(matches!(
            PackageId::crates_io("bad name", version("1.0.0")),
            Err(IdError::InvalidPackageNameCharacter { .. })
        ));
        assert!(matches!(
            PackageId::crates_io("a".repeat(65), version("1.0.0")),
            Err(IdError::PackageNameTooLong { .. })
        ));
    }

    #[test]
    fn package_name_newtype_shares_validation() {
        let name = PackageName::new("serde-json").expect("valid package name");
        assert_eq!(name.as_str(), "serde-json");
        assert_eq!(name.to_string(), "serde-json");
        assert!(PackageName::new("bad name").is_err());
    }

    #[test]
    fn package_id_displays_like_cargo() {
        let package = PackageId::crates_io("serde", version("1.0.219")).expect("valid package id");
        assert_eq!(
            package.to_string(),
            "serde 1.0.219 (registry+https://github.com/rust-lang/crates.io-index)"
        );
        assert_eq!(package.name(), "serde");
        assert_eq!(package.version(), &version("1.0.219"));
        assert_eq!(package.source().kind(), SourceKind::CratesIo);
    }

    #[test]
    fn crates_io_sparse_sources_are_normalized() {
        assert_eq!(
            SourceId::parse("sparse+https://index.crates.io/").expect("valid source"),
            SourceId::crates_io()
        );
        assert_eq!(
            SourceId::parse("sparse+https://index.crates.io").expect("valid source"),
            SourceId::crates_io()
        );
    }

    #[test]
    fn source_kinds_are_classified() {
        let sparse = SourceId::parse("sparse+https://example.com/index/").expect("valid source");
        assert_eq!(sparse.kind(), SourceKind::SparseRegistry);
        let git = SourceId::parse("git+https://github.com/rust-lang/cargo").expect("valid source");
        assert_eq!(git.kind(), SourceKind::Git);
        let path = SourceId::parse("path+file:///workspace/crate").expect("valid source");
        assert_eq!(path.kind(), SourceKind::Path);
        let local = SourceId::parse("file:///workspace/vendor").expect("valid source");
        assert_eq!(local.kind(), SourceKind::Local);
    }

    #[test]
    fn malformed_sources_are_rejected() {
        assert_eq!(SourceId::parse(""), Err(IdError::EmptySourceId));
        assert!(matches!(
            SourceId::parse("https://example.com"),
            Err(IdError::UnrecognizedSourceId { .. })
        ));
        assert!(matches!(
            SourceId::parse("git+"),
            Err(IdError::MissingSourceLocation { .. })
        ));
        assert_eq!(
            SourceId::parse("git+https://example.com/a b"),
            Err(IdError::InvalidSourceId)
        );
    }

    #[test]
    fn target_triples_are_validated() {
        assert_eq!(
            TargetTriple::new("x86_64-pc-windows-msvc")
                .expect("valid triple")
                .as_str(),
            "x86_64-pc-windows-msvc"
        );
        assert!(matches!(
            TargetTriple::new(""),
            Err(IdError::EmptyTargetTriple)
        ));
        assert!(matches!(
            TargetTriple::new("x86_64"),
            Err(IdError::MalformedTargetTriple { .. })
        ));
        assert!(matches!(
            TargetTriple::new("x86_64--linux"),
            Err(IdError::MalformedTargetTriple { .. })
        ));
        assert!(matches!(
            TargetTriple::new("x86_64-unknown-linux-gnu extra"),
            Err(IdError::MalformedTargetTriple { .. })
        ));
    }

    #[test]
    fn host_triple_is_well_formed() {
        let host = TargetTriple::host();
        assert!(TargetTriple::new(host.as_str()).is_ok());
        assert!(host.as_str().contains('-'));
    }
}
