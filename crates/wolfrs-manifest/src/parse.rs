//! Cargo manifest parsing and feature validation.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use semver::{Version, VersionReq};
use serde::Deserialize;
use wolfrs_core::PackageName;

use crate::error::ManifestError;
use crate::model::{
    Dependency, Edition, Inheritable, Lints, Manifest, Package, Publish, Readme, Resolver, Target,
    TargetDependencies, WorkspacePackage, WorkspaceSection,
};

/// Maximum accepted manifest size (10 MiB), matching the design specification.
pub const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;

/// Maximum feature-reference traversal depth before rejecting a pathological graph.
const MAX_FEATURE_DEPTH: usize = 128;

impl Manifest {
    /// Loads and validates a `Cargo.toml` file using the 10 MiB safety limit.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ManifestError> {
        Self::load_with_limit(path, MAX_MANIFEST_BYTES)
    }

    /// Loads a manifest with a caller-supplied size limit.
    pub fn load_with_limit(path: impl AsRef<Path>, limit: u64) -> Result<Self, ManifestError> {
        let path = path.as_ref();
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Err(ManifestError::MissingManifest {
                    path: path.to_path_buf(),
                });
            }
            Err(source) => {
                return Err(ManifestError::Read {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        if metadata.len() > limit {
            return Err(ManifestError::TooLarge {
                path: path.to_path_buf(),
                size: metadata.len(),
                limit,
            });
        }

        let file = fs::File::open(path).map_err(|source| ManifestError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut buffer = String::new();
        file.take(limit.saturating_add(1))
            .read_to_string(&mut buffer)
            .map_err(|source| ManifestError::Read {
                path: path.to_path_buf(),
                source,
            })?;
        if buffer.len() as u64 > limit {
            return Err(ManifestError::TooLarge {
                path: path.to_path_buf(),
                size: buffer.len() as u64,
                limit,
            });
        }
        Self::parse(&buffer, path)
    }

    /// Parses and validates manifest text.
    pub fn parse(source: &str, path: impl Into<PathBuf>) -> Result<Self, ManifestError> {
        let path = path.into();
        if source.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                path,
                size: source.len() as u64,
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let raw_manifest: RawManifest =
            toml::from_str(source).map_err(|source| ManifestError::Parse {
                path: path.clone(),
                source: Box::new(source),
            })?;
        let raw: toml::Table = toml::from_str(source).map_err(|source| ManifestError::Parse {
            path: path.clone(),
            source: Box::new(source),
        })?;
        let manifest = convert_manifest(raw_manifest, raw, &path)?;
        manifest.validate_features()?;
        Ok(manifest)
    }

    /// Validates `[features]` syntax and local feature cycles.
    pub fn validate_features(&self) -> Result<(), ManifestError> {
        for (feature, entries) in &self.features {
            for entry in entries {
                self.validate_feature_entry(feature, entry)?;
            }
        }

        let mut states: BTreeMap<String, VisitState> = BTreeMap::new();
        let mut stack = Vec::new();
        for feature in self.features.keys() {
            self.visit_feature(feature, &mut states, &mut stack, 0)?;
        }
        Ok(())
    }

    fn validate_feature_entry(&self, feature: &str, entry: &str) -> Result<(), ManifestError> {
        if entry.is_empty() {
            return Err(feature_error(feature, entry, "entries cannot be empty"));
        }
        if let Some(dependency) = entry.strip_prefix("dep:") {
            if dependency.is_empty() {
                return Err(feature_error(
                    feature,
                    entry,
                    "`dep:` must name a dependency",
                ));
            }
            if !self.has_optional_dependency(dependency) {
                return Err(feature_error(
                    feature,
                    entry,
                    "`dep:` requires an existing optional dependency",
                ));
            }
            return Ok(());
        }
        if let Some((dependency, requested)) = entry.split_once("?/") {
            if dependency.is_empty() || requested.is_empty() {
                return Err(feature_error(
                    feature,
                    entry,
                    "weak feature syntax must be `dependency?/feature`",
                ));
            }
            if !self.has_optional_dependency(dependency) {
                return Err(feature_error(
                    feature,
                    entry,
                    "weak dependency features require an optional dependency",
                ));
            }
            return Ok(());
        }
        if let Some((dependency, requested)) = entry.split_once('/') {
            if dependency.is_empty() || requested.is_empty() {
                return Err(feature_error(
                    feature,
                    entry,
                    "dependency feature syntax must be `dependency/feature`",
                ));
            }
            if !self.has_dependency(dependency) {
                return Err(feature_error(
                    feature,
                    entry,
                    "`dependency/feature` names an unknown dependency",
                ));
            }
            return Ok(());
        }
        if self.features.contains_key(entry) || self.has_optional_dependency(entry) {
            return Ok(());
        }
        Err(feature_error(
            feature,
            entry,
            "entry names neither a local feature nor an optional dependency",
        ))
    }

    fn visit_feature(
        &self,
        feature: &str,
        states: &mut BTreeMap<String, VisitState>,
        stack: &mut Vec<String>,
        depth: usize,
    ) -> Result<(), ManifestError> {
        if depth > MAX_FEATURE_DEPTH {
            return Err(ManifestError::FeatureCycle {
                path: format!("feature graph exceeds {MAX_FEATURE_DEPTH} levels"),
            });
        }
        match states
            .get(feature)
            .copied()
            .unwrap_or(VisitState::Unvisited)
        {
            VisitState::Visited => return Ok(()),
            VisitState::Visiting => {
                let mut path = stack.clone();
                path.push(feature.to_owned());
                return Err(ManifestError::FeatureCycle {
                    path: path.join(" -> "),
                });
            }
            VisitState::Unvisited => {}
        }

        states.insert(feature.to_owned(), VisitState::Visiting);
        stack.push(feature.to_owned());
        if let Some(entries) = self.features.get(feature) {
            for entry in entries {
                if entry.contains(':') || entry.contains('/') {
                    continue;
                }
                if self.features.contains_key(entry) {
                    self.visit_feature(entry, states, stack, depth + 1)?;
                }
            }
        }
        stack.pop();
        states.insert(feature.to_owned(), VisitState::Visited);
        Ok(())
    }

    fn has_dependency(&self, name: &str) -> bool {
        self.all_dependencies()
            .any(|dependency| dependency.name == name)
    }

    fn has_optional_dependency(&self, name: &str) -> bool {
        self.all_dependencies()
            .any(|dependency| dependency.name == name && dependency.optional)
    }

    fn all_dependencies(&self) -> impl Iterator<Item = &Dependency> {
        self.dependencies
            .values()
            .chain(self.dev_dependencies.values())
            .chain(self.build_dependencies.values())
            .chain(
                self.target
                    .values()
                    .flat_map(|target| target.dependencies.values()),
            )
            .chain(
                self.target
                    .values()
                    .flat_map(|target| target.dev_dependencies.values()),
            )
            .chain(
                self.target
                    .values()
                    .flat_map(|target| target.build_dependencies.values()),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    Visiting,
    Visited,
}

fn feature_error(feature: &str, spec: &str, reason: &str) -> ManifestError {
    ManifestError::InvalidFeature {
        feature: feature.to_owned(),
        spec: spec.to_owned(),
        reason: reason.to_owned(),
    }
}

#[derive(Deserialize)]
struct RawManifest {
    package: Option<RawPackage>,
    workspace: Option<RawWorkspace>,
    #[serde(default)]
    dependencies: BTreeMap<String, RawDependency>,
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: BTreeMap<String, RawDependency>,
    #[serde(default, rename = "build-dependencies")]
    build_dependencies: BTreeMap<String, RawDependency>,
    #[serde(default)]
    target: BTreeMap<String, RawTargetDependencies>,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    lib: Option<RawTarget>,
    #[serde(default, rename = "bin")]
    bins: Vec<RawTarget>,
    #[serde(default)]
    example: Vec<RawTarget>,
    #[serde(default)]
    test: Vec<RawTarget>,
    #[serde(default)]
    bench: Vec<RawTarget>,
    #[serde(default)]
    profile: toml::Table,
    #[serde(default)]
    patch: toml::Table,
    #[serde(default)]
    replace: toml::Table,
    #[serde(default)]
    lints: RawLints,
}

#[derive(Deserialize, Default)]
struct RawPackage {
    name: Option<String>,
    version: Option<RawInheritable<RawVersion>>,
    edition: Option<RawInheritable<String>>,
    #[serde(rename = "rust-version")]
    rust_version: Option<RawInheritable<String>>,
    description: Option<RawInheritable<String>>,
    license: Option<RawInheritable<String>>,
    #[serde(rename = "license-file")]
    license_file: Option<RawInheritable<String>>,
    authors: Option<RawInheritable<Vec<String>>>,
    categories: Option<RawInheritable<Vec<String>>>,
    keywords: Option<RawInheritable<Vec<String>>>,
    homepage: Option<RawInheritable<String>>,
    repository: Option<RawInheritable<String>>,
    documentation: Option<RawInheritable<String>>,
    readme: Option<RawInheritable<RawReadme>>,
    exclude: Option<RawInheritable<Vec<String>>>,
    include: Option<RawInheritable<Vec<String>>>,
    publish: Option<RawInheritable<RawPublish>>,
    build: Option<String>,
    links: Option<String>,
    #[serde(rename = "default-run")]
    default_run: Option<String>,
    #[serde(default)]
    metadata: toml::Table,
    workspace: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawWorkspace {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default, rename = "default-members")]
    default_members: Vec<String>,
    resolver: Option<String>,
    #[serde(default)]
    dependencies: BTreeMap<String, RawDependency>,
    #[serde(default)]
    package: RawWorkspacePackage,
    #[serde(default)]
    lints: toml::Table,
    #[serde(default)]
    metadata: toml::Table,
}

#[derive(Deserialize, Default)]
struct RawWorkspacePackage {
    version: Option<String>,
    edition: Option<String>,
    #[serde(rename = "rust-version")]
    rust_version: Option<String>,
    description: Option<String>,
    license: Option<String>,
    #[serde(rename = "license-file")]
    license_file: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    homepage: Option<String>,
    repository: Option<String>,
    documentation: Option<String>,
    readme: Option<RawReadme>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    include: Vec<String>,
    publish: Option<RawPublish>,
}

#[derive(Deserialize, Default)]
struct RawLints {
    #[serde(default)]
    workspace: bool,
    #[serde(flatten)]
    table: toml::Table,
}

#[derive(Deserialize, Default)]
struct RawTargetDependencies {
    #[serde(default)]
    dependencies: BTreeMap<String, RawDependency>,
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: BTreeMap<String, RawDependency>,
    #[serde(default, rename = "build-dependencies")]
    build_dependencies: BTreeMap<String, RawDependency>,
}

#[derive(Deserialize, Default)]
struct RawTarget {
    name: Option<String>,
    path: Option<String>,
    #[serde(default, rename = "required-features")]
    required_features: Vec<String>,
    #[serde(default, rename = "crate-type")]
    crate_types: Vec<String>,
    #[serde(default)]
    proc_macro: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawDependency {
    Simple(RawVersion),
    Detailed(RawDetailedDependency),
}

#[derive(Deserialize, Default)]
struct RawDetailedDependency {
    version: Option<RawVersion>,
    path: Option<String>,
    git: Option<String>,
    branch: Option<String>,
    tag: Option<String>,
    rev: Option<String>,
    registry: Option<String>,
    package: Option<String>,
    #[serde(default)]
    workspace: bool,
    #[serde(default)]
    optional: bool,
    #[serde(default = "default_true", rename = "default-features")]
    default_features: bool,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    public: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawInheritable<T> {
    Value(T),
    Workspace(RawWorkspaceInherit),
}

#[derive(Deserialize)]
struct RawWorkspaceInherit {
    #[serde(default)]
    workspace: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawPublish {
    Allowed(bool),
    Registries(Vec<String>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawReadme {
    Enabled(bool),
    Path(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawVersion {
    Text(String),
    Number(f64),
}

impl RawVersion {
    fn into_text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Number(number) => number.to_string(),
        }
    }

    fn parse(self) -> Result<Version, ManifestError> {
        let value = self.into_text();
        Version::parse(&value).map_err(|source| ManifestError::InvalidVersion { value, source })
    }
}

fn default_true() -> bool {
    true
}

fn convert_manifest(
    raw: RawManifest,
    raw_table: toml::Table,
    path: &Path,
) -> Result<Manifest, ManifestError> {
    let package = raw
        .package
        .map(|package| convert_package(package, path))
        .transpose()?;
    let workspace = raw
        .workspace
        .map(|workspace| convert_workspace(workspace, path))
        .transpose()?;
    let dependencies = convert_dependencies(raw.dependencies)?;
    let dev_dependencies = convert_dependencies(raw.dev_dependencies)?;
    let build_dependencies = convert_dependencies(raw.build_dependencies)?;
    let target = raw
        .target
        .into_iter()
        .map(|(condition, dependencies)| {
            Ok((
                condition,
                TargetDependencies {
                    dependencies: convert_dependencies(dependencies.dependencies)?,
                    dev_dependencies: convert_dependencies(dependencies.dev_dependencies)?,
                    build_dependencies: convert_dependencies(dependencies.build_dependencies)?,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, ManifestError>>()?;

    Ok(Manifest {
        package,
        workspace,
        dependencies,
        dev_dependencies,
        build_dependencies,
        target,
        features: raw.features,
        lib: raw.lib.map(convert_target),
        bins: raw.bins.into_iter().map(convert_target).collect(),
        examples: raw.example.into_iter().map(convert_target).collect(),
        tests: raw.test.into_iter().map(convert_target).collect(),
        benches: raw.bench.into_iter().map(convert_target).collect(),
        profile: raw.profile,
        patch: raw.patch,
        replace: raw.replace,
        lints: Lints {
            workspace: raw.lints.workspace,
            table: raw.lints.table,
        },
        raw: raw_table,
    })
}

fn convert_package(raw: RawPackage, path: &Path) -> Result<Package, ManifestError> {
    let name = raw.name.ok_or_else(|| ManifestError::MissingPackageName {
        path: path.to_path_buf(),
    })?;
    let name = PackageName::new(name.clone())
        .map_err(|source| ManifestError::InvalidPackageName { name, source })?;

    Ok(Package {
        name,
        version: convert_optional_inheritable(raw.version, RawVersion::parse)?,
        edition: convert_optional_inheritable(raw.edition, |value| Edition::parse(&value))?,
        rust_version: convert_optional_inheritable(raw.rust_version, Ok)?,
        description: convert_optional_inheritable(raw.description, Ok)?,
        license: convert_optional_inheritable(raw.license, Ok)?,
        license_file: convert_optional_inheritable(raw.license_file, Ok)?,
        authors: convert_optional_inheritable(raw.authors, Ok)?,
        categories: convert_optional_inheritable(raw.categories, Ok)?,
        keywords: convert_optional_inheritable(raw.keywords, Ok)?,
        homepage: convert_optional_inheritable(raw.homepage, Ok)?,
        repository: convert_optional_inheritable(raw.repository, Ok)?,
        documentation: convert_optional_inheritable(raw.documentation, Ok)?,
        readme: convert_optional_inheritable(raw.readme, convert_readme)?,
        exclude: convert_optional_inheritable(raw.exclude, Ok)?,
        include: convert_optional_inheritable(raw.include, Ok)?,
        publish: convert_optional_inheritable(raw.publish, convert_publish)?,
        build: raw.build,
        links: raw.links,
        default_run: raw.default_run,
        metadata: raw.metadata,
        workspace_pointer: raw.workspace.map(PathBuf::from),
    })
}

fn convert_workspace(raw: RawWorkspace, _path: &Path) -> Result<WorkspaceSection, ManifestError> {
    let dependencies = convert_dependencies(raw.dependencies)?;
    if let Some((name, _)) = dependencies
        .iter()
        .find(|(_, dependency)| dependency.workspace)
    {
        return Err(ManifestError::InvalidDependency {
            dependency: name.clone(),
            reason: "`[workspace.dependencies]` entries cannot set `workspace = true`".to_owned(),
        });
    }
    let resolver = raw.resolver.as_deref().map(Resolver::parse).transpose()?;
    Ok(WorkspaceSection {
        members: raw.members,
        exclude: raw.exclude,
        default_members: raw.default_members,
        resolver,
        dependencies,
        package: WorkspacePackage {
            version: raw
                .package
                .version
                .map(|value| {
                    Version::parse(&value)
                        .map_err(|source| ManifestError::InvalidVersion { value, source })
                })
                .transpose()?,
            edition: raw
                .package
                .edition
                .as_deref()
                .map(Edition::parse)
                .transpose()?,
            rust_version: raw.package.rust_version,
            description: raw.package.description,
            license: raw.package.license,
            license_file: raw.package.license_file,
            authors: raw.package.authors,
            categories: raw.package.categories,
            keywords: raw.package.keywords,
            homepage: raw.package.homepage,
            repository: raw.package.repository,
            documentation: raw.package.documentation,
            readme: raw.package.readme.map(convert_readme).transpose()?,
            exclude: raw.package.exclude,
            include: raw.package.include,
            publish: raw.package.publish.map(convert_publish).transpose()?,
        },
        lints: raw.lints,
        metadata: raw.metadata,
    })
}

fn convert_dependencies(
    raw: BTreeMap<String, RawDependency>,
) -> Result<BTreeMap<String, Dependency>, ManifestError> {
    raw.into_iter()
        .map(|(name, raw)| Ok((name.clone(), convert_dependency(name, raw)?)))
        .collect()
}

fn convert_dependency(name: String, raw: RawDependency) -> Result<Dependency, ManifestError> {
    let detailed = match raw {
        RawDependency::Simple(version) => RawDetailedDependency {
            version: Some(version),
            default_features: true,
            ..RawDetailedDependency::default()
        },
        RawDependency::Detailed(detailed) => detailed,
    };

    let version = detailed
        .version
        .map(|value| {
            let text = value.into_text();
            VersionReq::parse(&text).map_err(|source| ManifestError::InvalidVersionRequirement {
                dependency: name.clone(),
                value: text,
                source,
            })
        })
        .transpose()?;
    let package = detailed
        .package
        .map(|package| {
            PackageName::new(package.clone()).map_err(|source| ManifestError::InvalidPackageName {
                name: package,
                source,
            })
        })
        .transpose()?;

    if detailed.workspace
        && (version.is_some()
            || detailed.path.is_some()
            || detailed.git.is_some()
            || detailed.branch.is_some()
            || detailed.tag.is_some()
            || detailed.rev.is_some()
            || detailed.registry.is_some())
    {
        return invalid_dependency(
            &name,
            "`workspace = true` cannot be combined with a local version, path, git, or registry source",
        );
    }
    if !detailed.workspace && version.is_none() && detailed.path.is_none() && detailed.git.is_none()
    {
        return invalid_dependency(
            &name,
            "expected a `version`, `path`, `git`, or `workspace = true` source",
        );
    }
    let git_selectors = [
        detailed.branch.is_some(),
        detailed.tag.is_some(),
        detailed.rev.is_some(),
    ]
    .into_iter()
    .filter(|selected| *selected)
    .count();
    if git_selectors > 1 {
        return invalid_dependency(&name, "`branch`, `tag`, and `rev` are mutually exclusive");
    }

    Ok(Dependency {
        name,
        package,
        version,
        path: detailed.path.map(PathBuf::from),
        git: detailed.git,
        branch: detailed.branch,
        tag: detailed.tag,
        rev: detailed.rev,
        registry: detailed.registry,
        workspace: detailed.workspace,
        optional: detailed.optional,
        default_features: detailed.default_features,
        features: detailed.features,
        public: detailed.public,
    })
}

fn invalid_dependency<T>(name: &str, reason: &str) -> Result<T, ManifestError> {
    Err(ManifestError::InvalidDependency {
        dependency: name.to_owned(),
        reason: reason.to_owned(),
    })
}

fn convert_target(raw: RawTarget) -> Target {
    Target {
        name: raw.name,
        path: raw.path.map(PathBuf::from),
        required_features: raw.required_features,
        crate_types: raw.crate_types,
        proc_macro: raw.proc_macro,
    }
}

fn convert_readme(raw: RawReadme) -> Result<Readme, ManifestError> {
    match raw {
        RawReadme::Enabled(true) => Ok(Readme::Path("README.md".to_owned())),
        RawReadme::Enabled(false) => Ok(Readme::Disabled),
        RawReadme::Path(path) => Ok(Readme::Path(path)),
    }
}

fn convert_publish(raw: RawPublish) -> Result<Publish, ManifestError> {
    match raw {
        RawPublish::Allowed(true) => Ok(Publish::Enabled),
        RawPublish::Allowed(false) => Ok(Publish::Disabled),
        RawPublish::Registries(registries) => Ok(Publish::Registries(registries)),
    }
}

fn convert_optional_inheritable<T, U>(
    raw: Option<RawInheritable<T>>,
    convert: impl FnOnce(T) -> Result<U, ManifestError>,
) -> Result<Option<Inheritable<U>>, ManifestError> {
    raw.map(|raw| match raw {
        RawInheritable::Value(value) => Ok(Inheritable::Value(convert(value)?)),
        RawInheritable::Workspace(workspace) => {
            if workspace.workspace {
                Ok(Inheritable::Workspace)
            } else {
                Err(ManifestError::Workspace {
                    reason: "workspace inheritance must use `workspace = true`".to_owned(),
                })
            }
        }
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> Manifest {
        Manifest::parse(source, "Cargo.toml").expect("valid manifest")
    }

    #[test]
    fn parses_package_dependencies_features_and_targets() {
        let manifest = parsed(
            r#"
[package]
name = "demo"
version = "0.3.1"
edition = "2024"
rust-version = "1.89"
description = "demo package"
publish = ["crates-io"]
readme = false

[dependencies]
serde = "1.0"
renamed = { package = "regex", version = "1.10", optional = true, default-features = false, features = ["std"] }

[dev-dependencies]
tempfile = { version = "3" }

[build-dependencies]
cc = "1"

[target.'cfg(windows)'.dependencies]
windows-sys = "0.59"

[features]
default = ["std"]
std = []
json = ["serde/derive", "dep:renamed"]
weak = ["renamed?/std"]

[lib]
name = "demo_lib"
path = "src/lib.rs"
proc-macro = false

[[bin]]
name = "demo"
required-features = ["std"]

[lints]
workspace = true
"#,
        );

        let resolver = manifest.resolver();
        let package = manifest.package.clone().expect("package");
        assert_eq!(package.name.as_str(), "demo");
        assert_eq!(
            package.version_value().map(ToString::to_string),
            Some("0.3.1".to_owned())
        );
        assert_eq!(package.edition_value(), Some(Edition::E2024));
        assert_eq!(resolver, Resolver::V3);
        assert_eq!(manifest.dependencies.len(), 2);
        assert_eq!(manifest.dependencies["renamed"].package_name(), "regex");
        assert!(!manifest.dependencies["renamed"].default_features);
        assert_eq!(manifest.dependencies["renamed"].features, ["std"]);
        assert_eq!(manifest.target.len(), 1);
        assert_eq!(manifest.bins.len(), 1);
        assert!(manifest.lints.workspace);
    }

    #[test]
    fn parses_workspace_inheritance_markers() {
        let manifest = parsed(
            r#"
[package]
name = "member"
version.workspace = true
edition.workspace = true
rust-version.workspace = true

[workspace]
members = ["crates/*"]
resolver = "3"

[workspace.package]
version = "1.2.3"
edition = "2021"
rust-version = "1.89"
license = "LicenseRef-FPSCL-1.0"

[workspace.dependencies]
serde = "1.0"
"#,
        );
        let package = manifest.package.expect("package");
        assert!(package.version.as_ref().expect("version").is_workspace());
        assert!(package.edition.as_ref().expect("edition").is_workspace());
        let workspace = manifest.workspace.expect("workspace");
        assert_eq!(workspace.members, ["crates/*"]);
        assert_eq!(workspace.resolver, Some(Resolver::V3));
        assert_eq!(
            workspace.package.version.map(|version| version.to_string()),
            Some("1.2.3".to_owned())
        );
        assert!(workspace.dependencies.contains_key("serde"));
    }

    #[test]
    fn resolver_defaults_follow_edition() {
        assert_eq!(
            parsed("[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = \"2021\"\n").resolver(),
            Resolver::V2
        );
        assert_eq!(
            parsed("[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = \"2018\"\n").resolver(),
            Resolver::V1
        );
    }

    #[test]
    fn invalid_fields_are_rejected() {
        let error = Manifest::parse(
            "[package]\nname = \"2bad\"\nversion = \"1.0.0\"\n",
            "Cargo.toml",
        )
        .expect_err("invalid name");
        assert!(matches!(error, ManifestError::InvalidPackageName { .. }));

        let error = Manifest::parse(
            "[package]\nname = \"demo\"\nversion = \"nope\"\n",
            "Cargo.toml",
        )
        .expect_err("invalid version");
        assert!(matches!(error, ManifestError::InvalidVersion { .. }));

        let error = Manifest::parse(
            "[package]\nname = \"demo\"\nversion = \"1.0.0\"\nedition = \"2030\"\n",
            "Cargo.toml",
        )
        .expect_err("invalid edition");
        assert!(matches!(error, ManifestError::InvalidEdition { .. }));

        let error = Manifest::parse(
            "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n[dependencies]\na = { workspace = true, version = \"1\" }\n",
            "Cargo.toml",
        )
        .expect_err("conflicting dependency");
        assert!(matches!(error, ManifestError::InvalidDependency { .. }));
    }

    #[test]
    fn invalid_feature_references_are_rejected() {
        let error = Manifest::parse(
            r#"
[package]
name = "demo"
version = "1.0.0"
[features]
bad = ["dep:missing"]
"#,
            "Cargo.toml",
        )
        .expect_err("invalid feature");
        assert!(matches!(error, ManifestError::InvalidFeature { .. }));

        let error = Manifest::parse(
            r#"
[package]
name = "demo"
version = "1.0.0"
[features]
a = ["b"]
b = ["a"]
"#,
            "Cargo.toml",
        )
        .expect_err("cycle");
        assert!(matches!(error, ManifestError::FeatureCycle { .. }));
    }

    #[test]
    fn weak_features_require_optional_dependencies() {
        let error = Manifest::parse(
            r#"
[package]
name = "demo"
version = "1.0.0"
[dependencies]
serde = "1"
[features]
weak = ["serde?/derive"]
"#,
            "Cargo.toml",
        )
        .expect_err("weak non-optional");
        assert!(matches!(error, ManifestError::InvalidFeature { .. }));
    }

    #[test]
    fn size_limits_are_enforced() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("Cargo.toml");
        let source = "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n";
        fs::write(&path, source).expect("write manifest");
        let error = Manifest::load_with_limit(&path, 16).expect_err("too large");
        assert!(matches!(error, ManifestError::TooLarge { .. }));

        let loaded = Manifest::load(&path).expect("manifest loads");
        assert!(loaded.package.is_some());
    }
}
