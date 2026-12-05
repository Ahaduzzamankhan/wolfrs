//! Workspace discovery and `[workspace]` inheritance resolution.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use crate::error::ManifestError;
use crate::model::{
    Dependency, Edition, Inheritable, Manifest, TargetDependencies, WorkspacePackage,
    WorkspaceSection,
};

/// Options controlling workspace discovery.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkspaceOptions {
    /// Reject members whose canonical path escapes the workspace root.
    pub strict_member_paths: bool,
}

/// Effective package metadata after workspace inheritance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPackage {
    /// Package name.
    pub name: wolfrs_core::PackageName,
    /// Effective version.
    pub version: semver::Version,
    /// Effective edition.
    pub edition: Edition,
    /// Effective MSRV.
    pub rust_version: Option<String>,
    /// Effective license.
    pub license: Option<String>,
    /// Effective description.
    pub description: Option<String>,
    /// Effective repository.
    pub repository: Option<String>,
}

/// One workspace member with inheritance already applied.
#[derive(Clone, Debug)]
pub struct ResolvedMember {
    /// Member directory.
    pub path: PathBuf,
    /// Member manifest path.
    pub manifest_path: PathBuf,
    /// Parsed member manifest.
    pub manifest: Manifest,
    /// Effective package metadata.
    pub package: ResolvedPackage,
    /// Effective normal dependencies.
    pub dependencies: BTreeMap<String, Dependency>,
    /// Effective development dependencies.
    pub dev_dependencies: BTreeMap<String, Dependency>,
    /// Effective build dependencies.
    pub build_dependencies: BTreeMap<String, Dependency>,
    /// Effective target-conditional dependencies.
    pub target: BTreeMap<String, TargetDependencies>,
    /// Effective lint configuration.
    pub lints: toml::Table,
}

/// Discovered workspace with resolved members.
#[derive(Clone, Debug)]
pub struct Workspace {
    /// Absolute, lexically normalized workspace root.
    pub root: PathBuf,
    /// Root `Cargo.toml`.
    pub manifest_path: PathBuf,
    /// Parsed root manifest.
    pub manifest: Manifest,
    /// Members sorted by path.
    pub members: Vec<ResolvedMember>,
    /// Default member names.
    pub default_members: Vec<String>,
}

impl Workspace {
    /// Discovers the workspace containing `start`.
    ///
    /// `start` may be a directory or a `Cargo.toml` path.
    pub fn discover(
        start: impl AsRef<Path>,
        options: WorkspaceOptions,
    ) -> Result<Self, ManifestError> {
        let start = absolute_dir(start.as_ref());
        let mut current = Some(start.clone());
        let mut nearest_package: Option<(PathBuf, Manifest)> = None;
        let mut root: Option<(PathBuf, Manifest)> = None;

        while let Some(directory) = current {
            let manifest_path = directory.join("Cargo.toml");
            if manifest_path.is_file() {
                let manifest = Manifest::load(&manifest_path)?;
                if let Some(package) = &manifest.package
                    && let Some(pointer) = &package.workspace_pointer
                {
                    root = Some(resolve_workspace_pointer(&directory, pointer)?);
                    break;
                }
                if manifest.workspace.is_some() {
                    root = Some((directory.clone(), manifest));
                    break;
                }
                if nearest_package.is_none() && manifest.package.is_some() {
                    nearest_package = Some((directory.clone(), manifest));
                }
            }
            current = directory.parent().map(Path::to_path_buf);
        }

        let (root, root_manifest) = match root {
            Some(root) => root,
            None => nearest_package.ok_or_else(|| ManifestError::MissingManifest {
                path: start.join("Cargo.toml"),
            })?,
        };
        let root = normalize_path(&root);
        let manifest_path = root.join("Cargo.toml");
        let workspace_section = root_manifest.workspace.clone();
        let mut members = Vec::new();

        if let Some(section) = &workspace_section {
            let member_paths = collect_member_paths(&root, &root_manifest, section, options)?;
            let mut names = BTreeSet::new();
            for member_path in member_paths {
                let member_manifest_path = member_path.join("Cargo.toml");
                let member_manifest = if member_manifest_path == manifest_path {
                    root_manifest.clone()
                } else {
                    Manifest::load(&member_manifest_path)?
                };
                if member_manifest.package.is_none() {
                    return Err(ManifestError::Workspace {
                        reason: format!(
                            "workspace member `{}` has no [package] table",
                            member_manifest_path.display()
                        ),
                    });
                }
                let resolved = resolve_member(
                    &member_path,
                    &member_manifest_path,
                    member_manifest,
                    Some(section),
                )?;
                if !names.insert(resolved.package.name.clone()) {
                    return Err(ManifestError::Workspace {
                        reason: format!(
                            "workspace package name `{}` is declared by more than one member",
                            resolved.package.name
                        ),
                    });
                }
                members.push(resolved);
            }
        } else {
            if root_manifest.package.is_none() {
                return Err(ManifestError::Workspace {
                    reason: format!(
                        "`{}` has neither a [package] nor a [workspace] table",
                        manifest_path.display()
                    ),
                });
            }
            let resolved = resolve_member(&root, &manifest_path, root_manifest.clone(), None)?;
            members.push(resolved);
        }

        members.sort_by(|left, right| left.path.cmp(&right.path));
        let default_members = resolve_default_members(&root, &root_manifest, &members)?;

        Ok(Self {
            root,
            manifest_path,
            manifest: root_manifest,
            members,
            default_members,
        })
    }

    /// Returns a member by package name.
    #[must_use]
    pub fn member(&self, name: &str) -> Option<&ResolvedMember> {
        self.members
            .iter()
            .find(|member| member.package.name.as_str() == name)
    }
}

/// Returns the nearest project root containing a workspace, falling back to the
/// nearest standalone package directory.
///
/// This is used by configuration commands that need to decide where
/// `.wolfrs/config.toml` belongs.
pub fn find_project_root(start: impl AsRef<Path>) -> Result<Option<PathBuf>, ManifestError> {
    let start = absolute_dir(start.as_ref());
    let mut current = Some(start);
    let mut nearest_package = None;
    while let Some(directory) = current {
        let manifest_path = directory.join("Cargo.toml");
        if manifest_path.is_file() {
            let manifest = Manifest::load(&manifest_path)?;
            if manifest.workspace.is_some() {
                return Ok(Some(normalize_path(&directory)));
            }
            if nearest_package.is_none() && manifest.package.is_some() {
                nearest_package = Some(normalize_path(&directory));
            }
        }
        current = directory.parent().map(Path::to_path_buf);
    }
    Ok(nearest_package)
}

fn collect_member_paths(
    root: &Path,
    root_manifest: &Manifest,
    section: &WorkspaceSection,
    options: WorkspaceOptions,
) -> Result<Vec<PathBuf>, ManifestError> {
    let excluded = collect_excluded(root, &section.exclude)?;
    let mut paths = BTreeSet::new();

    if root_manifest.package.is_some() {
        paths.insert(root.to_path_buf());
    }

    for pattern in &section.members {
        let expanded = expand_pattern(root, pattern)?;
        if expanded.is_empty() {
            return Err(ManifestError::Workspace {
                reason: format!("workspace member pattern `{pattern}` matched no directories"),
            });
        }
        for path in expanded {
            let member_dir = normalize_path(&path);
            if excluded
                .iter()
                .any(|excluded| member_dir == *excluded || member_dir.starts_with(excluded))
            {
                continue;
            }
            let manifest_path = member_dir.join("Cargo.toml");
            if !manifest_path.is_file() {
                return Err(ManifestError::Workspace {
                    reason: format!(
                        "workspace member `{}` does not contain a Cargo.toml",
                        member_dir.display()
                    ),
                });
            }
            if options.strict_member_paths {
                ensure_inside_root(&member_dir, root)?;
            }
            paths.insert(member_dir);
        }
    }

    Ok(paths.into_iter().collect())
}

fn collect_excluded(root: &Path, patterns: &[String]) -> Result<Vec<PathBuf>, ManifestError> {
    let mut excluded = Vec::new();
    for pattern in patterns {
        for path in expand_pattern(root, pattern)? {
            excluded.push(normalize_path(&path));
        }
    }
    Ok(excluded)
}

fn expand_pattern(root: &Path, pattern: &str) -> Result<Vec<PathBuf>, ManifestError> {
    let joined = root.join(pattern);
    if !contains_glob_meta(pattern) {
        return Ok(vec![normalize_path(&joined)]);
    }
    let pattern_text = joined.to_string_lossy().replace('\\', "/");
    let entries = glob::glob(&pattern_text).map_err(|error| ManifestError::Workspace {
        reason: format!("invalid workspace pattern `{pattern}`: {error}"),
    })?;
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| ManifestError::Workspace {
            reason: format!("could not expand workspace pattern `{pattern}`: {error}"),
        })?;
        paths.push(normalize_path(&path));
    }
    paths.sort();
    Ok(paths)
}

fn contains_glob_meta(pattern: &str) -> bool {
    pattern.contains('*') || pattern.contains('?') || pattern.contains('[')
}

fn ensure_inside_root(member: &Path, root: &Path) -> Result<(), ManifestError> {
    let canonical_member = member
        .canonicalize()
        .map_err(|source| ManifestError::Read {
            path: member.to_path_buf(),
            source,
        })?;
    let canonical_root = root.canonicalize().map_err(|source| ManifestError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    if !canonical_member.starts_with(&canonical_root) {
        return Err(ManifestError::MemberOutsideRoot {
            member: member.to_path_buf(),
            root: root.to_path_buf(),
        });
    }
    Ok(())
}

fn resolve_workspace_pointer(
    package_directory: &Path,
    pointer: &Path,
) -> Result<(PathBuf, Manifest), ManifestError> {
    let path = if pointer.is_absolute() {
        pointer.to_path_buf()
    } else {
        package_directory.join(pointer)
    };
    let path = normalize_path(&path);
    let manifest_path = if path.is_dir() {
        path.join("Cargo.toml")
    } else {
        path.clone()
    };
    let manifest = Manifest::load(&manifest_path)?;
    if manifest.workspace.is_none() {
        return Err(ManifestError::Workspace {
            reason: format!(
                "`package.workspace` points to `{}`, which has no [workspace] table",
                manifest_path.display()
            ),
        });
    }
    let root = manifest_path
        .parent()
        .map_or_else(|| path.clone(), Path::to_path_buf);
    Ok((normalize_path(&root), manifest))
}

fn resolve_member(
    path: &Path,
    manifest_path: &Path,
    manifest: Manifest,
    workspace: Option<&WorkspaceSection>,
) -> Result<ResolvedMember, ManifestError> {
    let package = resolve_package(&manifest, workspace)?;
    let dependencies = resolve_dependencies(&manifest.dependencies, workspace)?;
    let dev_dependencies = resolve_dependencies(&manifest.dev_dependencies, workspace)?;
    let build_dependencies = resolve_dependencies(&manifest.build_dependencies, workspace)?;
    let target = manifest
        .target
        .iter()
        .map(|(condition, target_dependencies)| {
            Ok((
                condition.clone(),
                TargetDependencies {
                    dependencies: resolve_dependencies(
                        &target_dependencies.dependencies,
                        workspace,
                    )?,
                    dev_dependencies: resolve_dependencies(
                        &target_dependencies.dev_dependencies,
                        workspace,
                    )?,
                    build_dependencies: resolve_dependencies(
                        &target_dependencies.build_dependencies,
                        workspace,
                    )?,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, ManifestError>>()?;
    let lints = if manifest.lints.workspace {
        workspace
            .map(|workspace| workspace.lints.clone())
            .ok_or_else(|| ManifestError::Workspace {
                reason: format!(
                    "`{}` requests `[lints] workspace = true` but has no workspace",
                    manifest_path.display()
                ),
            })?
    } else {
        manifest.lints.table.clone()
    };

    Ok(ResolvedMember {
        path: normalize_path(path),
        manifest_path: manifest_path.to_path_buf(),
        manifest,
        package,
        dependencies,
        dev_dependencies,
        build_dependencies,
        target,
        lints,
    })
}

fn resolve_package(
    manifest: &Manifest,
    workspace: Option<&WorkspaceSection>,
) -> Result<ResolvedPackage, ManifestError> {
    let package = manifest
        .package
        .as_ref()
        .ok_or_else(|| ManifestError::Workspace {
            reason: "workspace member has no [package] table".to_owned(),
        })?;
    let version = resolve_required(package.version.as_ref(), workspace, "version", |package| {
        package.version.clone()
    })?;
    let edition = match package.edition.as_ref() {
        Some(Inheritable::Value(edition)) => *edition,
        Some(Inheritable::Workspace) => workspace
            .and_then(|workspace| workspace.package.edition)
            .ok_or_else(|| missing_inherited("edition"))?,
        None => workspace
            .and_then(|workspace| workspace.package.edition)
            .unwrap_or(Edition::E2015),
    };
    let rust_version = resolve_optional(package.rust_version.as_ref(), workspace, |package| {
        package.rust_version.clone()
    });
    let license = resolve_optional(package.license.as_ref(), workspace, |package| {
        package.license.clone()
    });
    let description = resolve_optional(package.description.as_ref(), workspace, |package| {
        package.description.clone()
    });
    let repository = resolve_optional(package.repository.as_ref(), workspace, |package| {
        package.repository.clone()
    });

    Ok(ResolvedPackage {
        name: package.name.clone(),
        version,
        edition,
        rust_version,
        license,
        description,
        repository,
    })
}

fn resolve_required<T: Clone>(
    value: Option<&Inheritable<T>>,
    workspace: Option<&WorkspaceSection>,
    field: &str,
    inherited: impl FnOnce(&WorkspacePackage) -> Option<T>,
) -> Result<T, ManifestError> {
    match value {
        Some(Inheritable::Value(value)) => Ok(value.clone()),
        Some(Inheritable::Workspace) => workspace
            .and_then(|workspace| inherited(&workspace.package))
            .ok_or_else(|| missing_inherited(field)),
        None => Err(ManifestError::Workspace {
            reason: format!("package is missing the required `{field}` field"),
        }),
    }
}

fn resolve_optional<T: Clone>(
    value: Option<&Inheritable<T>>,
    workspace: Option<&WorkspaceSection>,
    inherited: impl FnOnce(&WorkspacePackage) -> Option<T>,
) -> Option<T> {
    match value {
        Some(Inheritable::Value(value)) => Some(value.clone()),
        Some(Inheritable::Workspace) => {
            workspace.and_then(|workspace| inherited(&workspace.package))
        }
        None => None,
    }
}

fn missing_inherited(field: &str) -> ManifestError {
    ManifestError::Workspace {
        reason: format!("`[workspace.package]` does not define `{field}`"),
    }
}

fn resolve_dependencies(
    dependencies: &BTreeMap<String, Dependency>,
    workspace: Option<&WorkspaceSection>,
) -> Result<BTreeMap<String, Dependency>, ManifestError> {
    dependencies
        .iter()
        .map(|(name, dependency)| {
            let resolved =
                if dependency.workspace {
                    let workspace = workspace.ok_or_else(|| ManifestError::Workspace {
                        reason: format!(
                            "dependency `{name}` uses `workspace = true` outside a workspace"
                        ),
                    })?;
                    let base = workspace.dependencies.get(name).ok_or_else(|| {
                        ManifestError::Workspace {
                            reason: format!(
                                "dependency `{name}` is not declared in `[workspace.dependencies]`"
                            ),
                        }
                    })?;
                    merge_workspace_dependency(name, dependency, base)?
                } else {
                    dependency.clone()
                };
            Ok((name.clone(), resolved))
        })
        .collect()
}

fn merge_workspace_dependency(
    name: &str,
    member: &Dependency,
    workspace: &Dependency,
) -> Result<Dependency, ManifestError> {
    if workspace.workspace {
        return Err(ManifestError::Workspace {
            reason: format!(
                "`[workspace.dependencies]` entry `{name}` cannot itself use `workspace = true`"
            ),
        });
    }
    let mut merged = workspace.clone();
    merged.name = name.to_owned();
    if member.package.is_some() {
        merged.package = member.package.clone();
    }
    merged.optional = workspace.optional || member.optional;
    merged.default_features = if member.default_features {
        workspace.default_features
    } else {
        false
    };
    for feature in &member.features {
        if !merged.features.contains(feature) {
            merged.features.push(feature.clone());
        }
    }
    if !merged.has_source() {
        return Err(ManifestError::Workspace {
            reason: format!("`[workspace.dependencies]` entry `{name}` has no source"),
        });
    }
    Ok(merged)
}

fn resolve_default_members(
    root: &Path,
    root_manifest: &Manifest,
    members: &[ResolvedMember],
) -> Result<Vec<String>, ManifestError> {
    let workspace = root_manifest.workspace.as_ref();
    let configured = workspace
        .map(|workspace| workspace.default_members.as_slice())
        .unwrap_or_default();

    if configured.is_empty() {
        if let Some(package) = &root_manifest.package {
            return Ok(vec![package.name.to_string()]);
        }
        return Ok(members
            .iter()
            .map(|member| member.package.name.to_string())
            .collect());
    }

    let mut names = Vec::new();
    for pattern in configured {
        let expanded = expand_pattern(root, pattern)?;
        if expanded.is_empty() {
            return Err(ManifestError::Workspace {
                reason: format!("default member pattern `{pattern}` matched no directories"),
            });
        }
        for path in expanded {
            let path = normalize_path(&path);
            let member = members
                .iter()
                .find(|member| member.path == path)
                .ok_or_else(|| ManifestError::Workspace {
                    reason: format!(
                        "default member `{}` is not a member of the workspace",
                        path.display()
                    ),
                })?;
            if !names.contains(&member.package.name.to_string()) {
                names.push(member.package.name.to_string());
            }
        }
    }
    Ok(names)
}

fn absolute_dir(path: &Path) -> PathBuf {
    let candidate = if path.is_file() {
        path.parent().unwrap_or_else(|| Path::new("."))
    } else {
        path
    };
    let absolute = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        std::path::absolute(candidate).unwrap_or_else(|_| candidate.to_path_buf())
    };
    normalize_path(&absolute)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create directory");
        }
        fs::write(path, contents).expect("write file");
    }

    fn virtual_workspace() -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        write(
            &root.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*"]
exclude = ["crates/skipped"]
default-members = ["crates/a"]
resolver = "3"

[workspace.package]
version = "1.2.3"
edition = "2021"
rust-version = "1.89"
license = "LicenseRef-FPSCL-1.0"

[workspace.dependencies]
serde = { version = "1.0", default-features = false }

[workspace.lints.rust]
unsafe_code = "deny"
"#,
        );
        write(
            &root.join("crates/a/Cargo.toml"),
            r#"
[package]
name = "a"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
serde = { workspace = true, features = ["derive"], optional = true }

[lints]
workspace = true
"#,
        );
        write(
            &root.join("crates/b/Cargo.toml"),
            "[package]\nname = \"b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        write(
            &root.join("crates/skipped/Cargo.toml"),
            "[package]\nname = \"skipped\"\nversion = \"0.1.0\"\n",
        );
        directory
    }

    #[test]
    fn discovers_virtual_workspace_members_and_inheritance() {
        let workspace = virtual_workspace();
        let root = workspace.path();
        let discovered =
            Workspace::discover(root, WorkspaceOptions::default()).expect("discover workspace");
        assert_eq!(discovered.members.len(), 2);
        assert_eq!(discovered.default_members, ["a"]);

        let member = discovered.member("a").expect("member a");
        assert_eq!(member.package.version, semver::Version::new(1, 2, 3));
        assert_eq!(member.package.edition, Edition::E2021);
        assert_eq!(member.package.rust_version.as_deref(), Some("1.89"));
        assert_eq!(
            member.package.license.as_deref(),
            Some("LicenseRef-FPSCL-1.0")
        );
        let serde = member.dependencies.get("serde").expect("serde dependency");
        assert!(serde.optional);
        assert!(serde.features.contains(&"derive".to_owned()));
        assert!(!serde.default_features);
        assert_eq!(
            member.lints.get("rust"),
            Some(&toml::Value::Table({
                let mut table = toml::Table::new();
                table.insert(
                    "unsafe_code".to_owned(),
                    toml::Value::String("deny".to_owned()),
                );
                table
            }))
        );
        assert_eq!(discovered.manifest.resolver(), crate::model::Resolver::V3);
    }

    #[test]
    fn discovers_standalone_packages() {
        let directory = tempfile::tempdir().expect("temporary directory");
        write(
            &directory.path().join("Cargo.toml"),
            "[package]\nname = \"solo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        let discovered =
            Workspace::discover(directory.path(), WorkspaceOptions::default()).expect("discover");
        assert_eq!(discovered.members.len(), 1);
        assert_eq!(discovered.default_members, ["solo"]);
        assert_eq!(
            discovered.members[0].package.version,
            semver::Version::new(0, 1, 0)
        );
    }

    #[test]
    fn find_project_root_prefers_workspace_root() {
        let workspace = virtual_workspace();
        let member = workspace.path().join("crates/a");
        let root = find_project_root(&member).expect("find root");
        assert_eq!(
            root.map(|path| path.canonicalize().expect("canonical root")),
            Some(
                workspace
                    .path()
                    .canonicalize()
                    .expect("canonical workspace")
            )
        );
    }

    #[test]
    fn duplicate_package_names_are_rejected() {
        let directory = tempfile::tempdir().expect("temporary directory");
        write(
            &directory.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\"]\n",
        );
        write(
            &directory.path().join("a/Cargo.toml"),
            "[package]\nname = \"same\"\nversion = \"0.1.0\"\n",
        );
        write(
            &directory.path().join("b/Cargo.toml"),
            "[package]\nname = \"same\"\nversion = \"0.1.0\"\n",
        );
        let error = Workspace::discover(directory.path(), WorkspaceOptions::default())
            .expect_err("duplicate names");
        assert!(matches!(error, ManifestError::Workspace { .. }));
    }

    #[test]
    fn missing_member_manifests_are_rejected() {
        let directory = tempfile::tempdir().expect("temporary directory");
        write(
            &directory.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"missing\"]\n",
        );
        let error = Workspace::discover(directory.path(), WorkspaceOptions::default())
            .expect_err("missing member");
        assert!(matches!(error, ManifestError::Workspace { .. }));
    }

    #[test]
    fn strict_mode_rejects_members_outside_the_root() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path().join("workspace");
        let outside = directory.path().join("outside");
        write(
            &root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"../outside\"]\n",
        );
        write(
            &outside.join("Cargo.toml"),
            "[package]\nname = \"outside\"\nversion = \"0.1.0\"\n",
        );
        let error = Workspace::discover(
            &root,
            WorkspaceOptions {
                strict_member_paths: true,
            },
        )
        .expect_err("strict escape");
        assert!(matches!(error, ManifestError::MemberOutsideRoot { .. }));
    }

    #[test]
    fn package_workspace_pointer_selects_a_non_ancestor_root() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let workspace = directory.path().join("workspace");
        let package = directory.path().join("package");
        write(
            &workspace.join("Cargo.toml"),
            "[workspace]\nmembers = [\"../package\", \"member\"]\n",
        );
        write(
            &workspace.join("member/Cargo.toml"),
            "[package]\nname = \"member\"\nversion = \"0.1.0\"\n",
        );
        write(
            &package.join("Cargo.toml"),
            "[package]\nname = \"package\"\nversion = \"0.1.0\"\nworkspace = \"../workspace\"\n",
        );
        let discovered = Workspace::discover(&package, WorkspaceOptions::default())
            .expect("discover via pointer");
        assert_eq!(
            discovered.root.canonicalize().expect("root"),
            workspace.canonicalize().expect("workspace")
        );
        assert_eq!(discovered.members.len(), 2);
    }

    #[test]
    fn workspace_dependency_must_be_declared() {
        let directory = tempfile::tempdir().expect("temporary directory");
        write(
            &directory.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"member\"]\n",
        );
        write(
            &directory.path().join("member/Cargo.toml"),
            "[package]\nname = \"member\"\nversion = \"0.1.0\"\n[dependencies]\nserde = { workspace = true }\n",
        );
        let error = Workspace::discover(directory.path(), WorkspaceOptions::default())
            .expect_err("missing workspace dependency");
        assert!(matches!(error, ManifestError::Workspace { .. }));
    }
}
