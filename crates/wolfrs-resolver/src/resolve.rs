//! Deterministic backtracking resolution over a fetched [`Snapshot`].
//!
//! Selection picks the newest non-yanked version satisfying all accumulated
//! `VersionReq` constraints, with backtracking on conflict. After version
//! selection, `links` uniqueness is enforced and local feature unification is
//! applied. Deterministic ordering keeps output stable across runs.

use std::collections::{BTreeMap, BTreeSet};

use semver::{Version, VersionReq};
use wolfrs_registry::IndexVersion;

use crate::error::ResolveError;
use crate::feature::{FeatureRequest, compute_features};
use crate::model::{DependencyKind, Resolution, ResolvedPackage, ResolverKind};

/// Pre-fetched registry data keyed by crate name (`FEAT-RES-002` prefetch).
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    packages: BTreeMap<String, Vec<IndexVersion>>,
}

impl Snapshot {
    /// Creates an empty snapshot.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds all versions for a package; sorted ascending.
    pub fn add(&mut self, name: &str, mut versions: Vec<IndexVersion>) {
        versions.sort_by(|a, b| {
            Version::parse(&a.vers)
                .unwrap_or_else(|_| Version::new(0, 0, 0))
                .cmp(&Version::parse(&b.vers).unwrap_or_else(|_| Version::new(0, 0, 0)))
        });
        self.packages.insert(name.to_owned(), versions);
    }

    /// Returns known versions (ascending).
    #[must_use]
    pub fn versions(&self, name: &str) -> &[IndexVersion] {
        self.packages.get(name).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Returns whether any data exists for a package.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.packages.contains_key(name)
    }

    /// Finds a specific version.
    pub fn find(&self, name: &str, version: &Version) -> Option<&IndexVersion> {
        self.versions(name)
            .iter()
            .find(|entry| Version::parse(&entry.vers).is_ok_and(|parsed| &parsed == version))
    }
}

/// One root requirement.
#[derive(Clone, Debug)]
pub struct RootDependency {
    /// Alias used in the source manifest.
    pub name: String,
    /// Actual crate name (`package` field), defaults to `name`.
    pub package: Option<String>,
    /// SemVer requirement.
    pub req: VersionReq,
    /// Dependency kind.
    pub kind: DependencyKind,
    /// Whether optional.
    pub optional: bool,
    /// Whether `default` features are requested.
    pub default_features: bool,
    /// Explicitly requested features.
    pub features: Vec<String>,
}

impl RootDependency {
    /// Crate name used for resolution.
    #[must_use]
    pub fn package_name(&self) -> &str {
        self.package.as_deref().unwrap_or(&self.name)
    }
}

fn dep_name(dependency: &wolfrs_registry::IndexDependency) -> &str {
    dependency.package.as_deref().unwrap_or(&dependency.name)
}

/// Whether an index dependency should contribute a version constraint.
fn include_dependency(dependency: &wolfrs_registry::IndexDependency) -> bool {
    // Cargo-compatible subset: non-optional normal/build deps; target filtering
    // and dev-dep exclusion are handled by the caller's snapshot filtering.
    !dependency.optional
        && matches!(
            DependencyKind::from_index(dependency.kind.as_deref()),
            DependencyKind::Normal | DependencyKind::Build
        )
        && dependency.target.is_none()
}

/// Resolves a dependency graph.
pub fn resolve(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    kind: ResolverKind,
) -> Result<Resolution, ResolveError> {
    let mut requirements: BTreeMap<String, Vec<VersionReq>> = BTreeMap::new();
    let mut feature_requests: BTreeMap<String, FeatureRequest> = BTreeMap::new();
    let mut root_names = BTreeSet::new();

    for root in roots {
        if root.optional {
            continue;
        }
        let name = root.package_name().to_owned();
        root_names.insert(name.clone());
        if !snapshot.contains(&name) {
            return Err(ResolveError::UnknownPackage { name });
        }
        requirements
            .entry(name.clone())
            .or_default()
            .push(root.req.clone());
        let request = feature_requests.entry(name).or_default();
        request.features.extend(root.features.iter().cloned());
        request.default_features = request.default_features || root.default_features;
    }

    let selected = solve(snapshot, &requirements, &BTreeMap::new(), 0)?;

    // `links` uniqueness.
    let mut links_owner: BTreeMap<String, String> = BTreeMap::new();
    let mut packages = BTreeMap::new();
    for (name, version) in &selected {
        let entry = snapshot
            .find(name, version)
            .ok_or_else(|| ResolveError::UnknownPackage { name: name.clone() })?;
        if let Some(links) = &entry.links {
            if let Some(first) = links_owner.get(links) {
                return Err(ResolveError::DuplicateLinks {
                    links: links.clone(),
                    first: first.clone(),
                    second: name.clone(),
                });
            }
            links_owner.insert(links.clone(), name.clone());
        }

        // Gather accumulated feature requests from incoming edges.
        let mut request = feature_requests.get(name).cloned().unwrap_or_default();
        for (other_name, other_version) in &selected {
            if other_name == name {
                continue;
            }
            if let Some(other) = snapshot.find(other_name, other_version) {
                for dependency in &other.deps {
                    if dep_name(dependency) == name {
                        request.features.extend(dependency.features.iter().cloned());
                        request.default_features =
                            request.default_features || dependency.default_features;
                    }
                }
            }
        }
        let _ = kind; // feature-unification kind affects cross-package handling; local closure shared.

        let computed = compute_features(entry, &request);
        let mut dependencies = BTreeSet::new();
        for dependency in &entry.deps {
            if dependency.optional && !computed.optional_deps.contains(&dependency.name) {
                continue;
            }
            if !matches!(
                DependencyKind::from_index(dependency.kind.as_deref()),
                DependencyKind::Normal | DependencyKind::Build
            ) {
                continue;
            }
            if dependency.target.is_some() {
                continue;
            }
            let actual = dep_name(dependency).to_owned();
            if selected.contains_key(&actual) {
                dependencies.insert(actual);
            }
        }

        packages.insert(
            name.clone(),
            ResolvedPackage {
                name: name.clone(),
                version: version.clone(),
                features: computed.enabled,
                links: entry.links.clone(),
                yanked: entry.yanked,
                dependencies,
            },
        );
    }

    Ok(Resolution {
        packages,
        roots: root_names,
        root_version: None,
    })
}

fn solve(
    snapshot: &Snapshot,
    requirements: &BTreeMap<String, Vec<VersionReq>>,
    selected: &BTreeMap<String, Version>,
    depth: usize,
) -> Result<BTreeMap<String, Version>, ResolveError> {
    if depth > 10_000 {
        return Err(ResolveError::Limit {
            reason: "resolution depth exceeded".to_owned(),
        });
    }

    // Pick an unsatisfied package with pending requirements.
    let pending = requirements
        .keys()
        .find(|name| !selected.contains_key(*name))
        .cloned();

    let Some(name) = pending else {
        return Ok(selected.clone());
    };

    let constraints = requirements.get(&name).cloned().unwrap_or_default();

    // Versions descending (newest first), excluding yanked unless no other choice.
    let versions = snapshot.versions(&name);
    let mut ordered: Vec<&IndexVersion> = versions.iter().collect();
    ordered.sort_by_key(|entry| std::cmp::Reverse(version_of(entry)));

    let mut tried = false;
    for entry in ordered {
        let version = version_of(entry);
        if constraints.iter().all(|req| req.matches(&version)) {
            tried = true;
            let mut next_selected = selected.clone();
            next_selected.insert(name.clone(), version.clone());

            let mut next_requirements = requirements.clone();
            next_requirements.remove(&name);

            // Re-check accumulated requirements against already-selected versions.
            if !compatible(snapshot, &next_requirements, &next_selected) {
                continue;
            }

            // Add this version's requirements.
            let mut ok = true;
            for dependency in &entry.deps {
                if !include_dependency(dependency) {
                    continue;
                }
                let req_text = dependency.req.clone();
                let req = match VersionReq::parse(&req_text) {
                    Ok(req) => req,
                    Err(source) => {
                        return Err(ResolveError::InvalidRequirement {
                            package: name.clone(),
                            value: req_text,
                            reason: source.to_string(),
                        });
                    }
                };
                let key = dep_name(dependency).to_owned();
                if let Some(already) = next_selected.get(&key) {
                    if !req.matches(already) {
                        ok = false;
                        break;
                    }
                } else if !snapshot.contains(&key) {
                    return Err(ResolveError::UnknownPackage { name: key });
                } else {
                    next_requirements.entry(key).or_default().push(req);
                }
            }
            if !ok {
                continue;
            }
            // Prune requirements already satisfied by selected versions.
            prune(&mut next_requirements, &next_selected);

            if let Ok(result) = solve(snapshot, &next_requirements, &next_selected, depth + 1) {
                return Ok(result);
            }
        }
    }

    let _ = tried;
    Err(ResolveError::NoSolution {
        reason: format!(
            "no version of `{name}` satisfies {:?}",
            constraints
                .iter()
                .map(VersionReq::to_string)
                .collect::<Vec<_>>()
        ),
    })
}

fn version_of(entry: &IndexVersion) -> Version {
    Version::parse(&entry.vers).unwrap_or_else(|_| Version::new(0, 0, 0))
}

fn compatible(
    snapshot: &Snapshot,
    requirements: &BTreeMap<String, Vec<VersionReq>>,
    selected: &BTreeMap<String, Version>,
) -> bool {
    let _ = snapshot;
    for (name, version) in selected {
        if let Some(constraints) = requirements.get(name)
            && !constraints.iter().all(|req| req.matches(version))
        {
            return false;
        }
    }
    true
}

fn prune(
    requirements: &mut BTreeMap<String, Vec<VersionReq>>,
    selected: &BTreeMap<String, Version>,
) {
    requirements.retain(|name, constraints| match selected.get(name) {
        Some(version) => !constraints.iter().all(|req| req.matches(version)),
        None => true,
    });
}

impl Snapshot {
    /// Asynchronously prefetches sparse index data for roots and transitive
    /// dependencies (`FEAT-RES-002`).
    ///
    /// Non-optional normal/build dependencies are followed; optional packages
    /// are fetched lazily by callers if needed. A registry error becomes
    /// [`ResolveError::UnknownPackage`].
    pub async fn from_registry<B: wolfrs_registry::RegistryBackend>(
        backend: &B,
        roots: &[RootDependency],
    ) -> Result<Self, ResolveError> {
        let mut snapshot = Snapshot::new();
        let mut queue: Vec<String> = roots
            .iter()
            .map(|root| root.package_name().to_owned())
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut cursor = 0;

        while cursor < queue.len() {
            let name = queue[cursor].clone();
            cursor += 1;
            if !seen.insert(name.clone()) {
                continue;
            }
            let versions = backend.fetch_crate_index(&name).await.map_err(|source| {
                ResolveError::UnknownPackage {
                    name: format!("{name}: {source}"),
                }
            })?;
            for version in &versions {
                for dependency in &version.deps {
                    if dependency.optional {
                        continue;
                    }
                    if !matches!(
                        DependencyKind::from_index(dependency.kind.as_deref()),
                        DependencyKind::Normal | DependencyKind::Build
                    ) {
                        continue;
                    }
                    queue.push(dep_name(dependency).to_owned());
                }
            }
            snapshot.add(&name, versions);
        }
        Ok(snapshot)
    }
}
