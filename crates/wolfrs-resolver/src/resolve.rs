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

    /// Iterates over every crate name present in the snapshot.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.packages.keys().map(String::as_str)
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

/// Solver-level package identity: a crate name plus one requirement.
///
/// Cargo can lock several versions of one crate name; `pubgrub` needs a static
/// key per dependency declaration. Keying by the requirement keeps identical
/// requirements unified while letting conflicting ranges (`>=1.1,<1.9` next to
/// `>=1.9`) resolve independently, exactly like Cargo. Selections that end up
/// at the same version are merged afterwards.
fn package_id(name: &str, class: &str) -> String {
    format!("{name}@{class}")
}

/// Splits a solver package id back into `(crate name, class)`.
fn split_package_id(id: &str) -> (&str, &str) {
    id.rsplit_once('@').unwrap_or((id, ""))
}

/// Resolves the solver id a dependency edge points at.
///
/// Unknown crates keep their plain name so the solver reports them clearly.
fn dependency_package_id(snapshot: &Snapshot, name: &str, req: &VersionReq) -> String {
    if snapshot.versions(name).is_empty() {
        return name.to_owned();
    }
    package_id(name, &req.to_string())
}

/// Whether an index dependency should contribute a version constraint.
fn include_dependency(
    dependency: &wolfrs_registry::IndexDependency,
    package: &str,
    optional_enabled: &BTreeMap<String, std::collections::BTreeSet<String>>,
    target: &wolfrs_core::TargetTriple,
) -> bool {
    let kind_ok = matches!(
        DependencyKind::from_index(dependency.kind.as_deref()),
        DependencyKind::Normal | DependencyKind::Build
    );
    let target_ok = match &dependency.target {
        None => true,
        Some(constraint) => target_matches_with_features(
            constraint,
            target,
            &optional_enabled.get(package).cloned().unwrap_or_default(),
        ),
    };
    if !kind_ok || !target_ok {
        return false;
    }
    if !dependency.optional {
        return true;
    }
    // Optional re-feed: only include an optional dependency when a feature
    // (`dep:name`, `name`, `name/feature`, `name?/feature`) enabled it.
    optional_enabled
        .get(package)
        .is_some_and(|enabled| enabled.contains(&dependency.name))
}

/// Resolves a dependency graph.
pub fn resolve(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    kind: ResolverKind,
) -> Result<Resolution, ResolveError> {
    resolve_with_target(snapshot, roots, kind, &wolfrs_core::TargetTriple::host())
}

/// Resolves with an explicit target triple for `cfg(...)` filtering (slice 2c).
pub fn resolve_with_target(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    kind: ResolverKind,
    target: &wolfrs_core::TargetTriple,
) -> Result<Resolution, ResolveError> {
    resolve_with_msrv(snapshot, roots, kind, target, None)
}

/// Resolver v3 MSRV-aware selection; msrv orders compatible versions first.
pub fn resolve_with_msrv(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    kind: ResolverKind,
    target: &wolfrs_core::TargetTriple,
    msrv: Option<&Version>,
) -> Result<Resolution, ResolveError> {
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
        let request = feature_requests.entry(name).or_default();
        request.features.extend(root.features.iter().cloned());
        request.default_features = request.default_features || root.default_features;
    }

    // `pubgrub`'s CDCL solver replaces the naive backtracker. On real-world
    // graphs the backtracker explores an exponential number of version
    // choices and appears to hang; `pubgrub` is near-linear in practice and
    // performs the optional-dependency re-feed internally.
    let selected = pubgrub_selection(snapshot, roots, target, msrv, kind, &feature_requests)?;

    // A crate name with several selected versions needs version-qualified keys;
    // a name with exactly one keeps the plain crate name so existing callers
    // (and Cargo.lock dependency strings) stay unchanged.
    // Count distinct selected versions, not solver ids: two requirements that
    // land on the same version are one package, not a duplicate.
    let mut selected_versions: BTreeMap<&str, std::collections::BTreeSet<&Version>> =
        BTreeMap::new();
    for (id, version) in &selected {
        selected_versions
            .entry(split_package_id(id).0)
            .or_default()
            .insert(version);
    }

    // `links` uniqueness.
    let mut links_owner: BTreeMap<String, String> = BTreeMap::new();
    let mut packages: BTreeMap<String, ResolvedPackage> = BTreeMap::new();
    for (id, version) in &selected {
        let (name, _class) = split_package_id(id);
        let entry = snapshot
            .find(name, version)
            .ok_or_else(|| ResolveError::UnknownPackage {
                name: name.to_owned(),
            })?;
        if let Some(links) = &entry.links {
            if let Some(first) = links_owner.get(links) {
                return Err(ResolveError::DuplicateLinks {
                    links: links.clone(),
                    first: first.clone(),
                    second: name.to_owned(),
                });
            }
            links_owner.insert(links.clone(), name.to_owned());
        }
        let duplicated = selected_versions.get(name).is_some_and(|set| set.len() > 1);
        let key = if duplicated {
            format!("{name}@{version}")
        } else {
            name.to_owned()
        };

        // Gather accumulated feature requests from incoming edges.
        let mut request = feature_requests.get(name).cloned().unwrap_or_default();
        for (other_id, other_version) in &selected {
            if other_id == id {
                continue;
            }
            let (other_name, _) = split_package_id(other_id);
            if let Some(other) = snapshot.find(other_name, other_version) {
                for dependency in &other.deps {
                    if dep_name(dependency) == name
                        && feature_kind_allowed(
                            DependencyKind::from_index(dependency.kind.as_deref()),
                            kind,
                        )
                    {
                        request.features.extend(dependency.features.iter().cloned());
                        request.default_features =
                            request.default_features || dependency.default_features;
                    }
                }
            }
        }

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
            let actual = dep_name(dependency).to_owned();
            let req = VersionReq::parse(&dependency.req).map_err(|source| {
                ResolveError::InvalidRequirement {
                    package: name.to_owned(),
                    value: dependency.req.clone(),
                    reason: source.to_string(),
                }
            })?;
            // Requirements that identify different solver packages may still
            // resolve to one version; look the edge up by name and range so a
            // collapsed selection stays linked.
            let chosen = selected.iter().find(|(id, version)| {
                split_package_id(id).0 == actual.as_str() && req.matches(version)
            });
            if let Some((_id, dependency_version)) = chosen {
                // Target-specific edges are kept when another path selected
                // them: Cargo.lock records them regardless of the host target.
                let dependency_duplicated = selected_versions
                    .get(actual.as_str())
                    .is_some_and(|set| set.len() > 1);
                dependencies.insert(if dependency_duplicated {
                    format!("{actual}@{dependency_version}")
                } else {
                    actual
                });
            }
        }

        // Two requirements can select the same version; merge them into one
        // package entry instead of overwriting the first one's features.
        match packages.entry(key) {
            std::collections::btree_map::Entry::Occupied(mut occupied) => {
                let existing = occupied.get_mut();
                existing.features.extend(computed.enabled);
                existing.dependencies.extend(dependencies);
            }
            std::collections::btree_map::Entry::Vacant(vacant) => {
                vacant.insert(ResolvedPackage {
                    name: name.to_owned(),
                    version: version.clone(),
                    features: computed.enabled,
                    links: entry.links.clone(),
                    yanked: entry.yanked,
                    dependencies,
                });
            }
        }
    }

    Ok(Resolution {
        packages,
        roots: root_names,
        root_version: None,
    })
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

/// A `pubgrub::DependencyProvider` over a fetched [`Snapshot`].
#[derive(Clone, Debug)]
pub struct SnapshotProvider<'a> {
    snapshot: &'a Snapshot,
    roots: &'a [RootDependency],
    /// Optional dependencies enabled by feature re-feed (slice 3e).
    optional_enabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    /// Preferred maximum `rust-version` for version selection.
    msrv: Option<&'a Version>,
    /// Target whose `cfg(...)` predicates decide which edges exist.
    target: &'a wolfrs_core::TargetTriple,
}

const ROOT_PACKAGE: &str = "__wolfrs_root__";

impl<'a> SnapshotProvider<'a> {
    /// Creates a provider; `roots` supply the synthetic root's constraints.
    #[must_use]
    pub fn new(
        snapshot: &'a Snapshot,
        roots: &'a [RootDependency],
        target: &'a wolfrs_core::TargetTriple,
    ) -> Self {
        Self {
            snapshot,
            roots,
            optional_enabled: std::collections::BTreeMap::new(),
            msrv: None,
            target,
        }
    }

    /// Creates a provider with optional dependencies re-fed (`FEAT-RES-001`).
    #[must_use]
    pub fn with_optional(
        snapshot: &'a Snapshot,
        roots: &'a [RootDependency],
        optional_enabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
        target: &'a wolfrs_core::TargetTriple,
    ) -> Self {
        Self {
            snapshot,
            roots,
            optional_enabled,
            msrv: None,
            target,
        }
    }

    /// Creates a provider that prefers versions compatible with `msrv`.
    #[must_use]
    pub fn with_optional_msrv(
        snapshot: &'a Snapshot,
        roots: &'a [RootDependency],
        optional_enabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
        msrv: Option<&'a Version>,
        target: &'a wolfrs_core::TargetTriple,
    ) -> Self {
        Self {
            snapshot,
            roots,
            optional_enabled,
            msrv,
            target,
        }
    }
}

impl pubgrub::DependencyProvider for SnapshotProvider<'_> {
    type P = String;
    type V = Version;
    type VS = crate::range::SemverRange;
    type M = String;
    type Err = ResolveError;
    type Priority = usize;

    fn choose_version(
        &self,
        package: &String,
        range: &Self::VS,
    ) -> Result<Option<Version>, ResolveError> {
        if package == ROOT_PACKAGE {
            return Ok(Some(Version::new(0, 0, 0)));
        }
        let (name, _class) = split_package_id(package);
        let versions = self.snapshot.versions(name);
        let msrv_ok = |entry: &wolfrs_registry::IndexVersion| {
            self.msrv.is_none_or(|msrv| {
                entry
                    .rust_version
                    .as_deref()
                    .and_then(|text| Version::parse(text).ok())
                    .is_none_or(|required| required <= *msrv)
            })
        };
        let pick = |allow_prerelease: bool| {
            versions.iter().rev().find(|entry| {
                Version::parse(&entry.vers).is_ok_and(|version| {
                    (allow_prerelease || version.pre.is_empty())
                        && range.contains(&version)
                        && msrv_ok(entry)
                })
            })
        };
        // Cargo only takes a pre-release when a requirement names one, so
        // `0.13.0-rc.1` never satisfies `^0.12`. Workspace members are the
        // exception: their own `0.1.0-alpha` versions are required via `*`.
        let entry = pick(false).or_else(|| pick(true));
        Ok(entry.and_then(|entry| Version::parse(&entry.vers).ok()))
    }

    fn prioritize(
        &self,
        package: &String,
        range: &Self::VS,
        _statistics: &pubgrub::PackageResolutionStatistics,
    ) -> usize {
        if package == ROOT_PACKAGE {
            return 0;
        }
        let (name, _class) = split_package_id(package);
        self.snapshot
            .versions(name)
            .iter()
            .filter(|entry| {
                Version::parse(&entry.vers)
                    .is_ok_and(|version| version.pre.is_empty() && range.contains(&version))
            })
            .count()
    }

    fn get_dependencies(
        &self,
        package: &String,
        version: &Version,
    ) -> Result<pubgrub::Dependencies<String, Self::VS, String>, ResolveError> {
        let mut constraints = pubgrub::DependencyConstraints::default();
        if package == ROOT_PACKAGE {
            for root in self.roots {
                if root.optional {
                    continue;
                }
                let name = root.package_name();
                let id = dependency_package_id(self.snapshot, name, &root.req);
                constraints.insert(id, crate::range::ranges_from_req(&root.req));
            }
            return Ok(pubgrub::Dependencies::Available(constraints));
        }

        let (name, _class) = split_package_id(package);
        let entry =
            self.snapshot
                .find(name, version)
                .ok_or_else(|| ResolveError::UnknownPackage {
                    name: name.to_owned(),
                })?;
        for dependency in &entry.deps {
            if !include_dependency(dependency, name, &self.optional_enabled, self.target) {
                continue;
            }
            let req_text = dependency.req.clone();
            let req = VersionReq::parse(&req_text).map_err(|source| {
                ResolveError::InvalidRequirement {
                    package: name.to_owned(),
                    value: req_text,
                    reason: source.to_string(),
                }
            })?;
            let dependency_name = dep_name(dependency);
            let id = dependency_package_id(self.snapshot, dependency_name, &req);
            let range = crate::range::ranges_from_req(&req);
            constraints
                .entry(id)
                .and_modify(|existing| *existing = existing.intersection(&range))
                .or_insert(range);
        }
        Ok(pubgrub::Dependencies::Available(constraints))
    }
}

/// Version selection using the real `pubgrub::resolve`.
///
/// Returns selected `(name -> version)`, excluding the synthetic root. `links`
/// and feature unification are applied by callers / [`resolve`].
pub fn pubgrub_select(
    snapshot: &Snapshot,
    roots: &[RootDependency],
) -> Result<std::collections::BTreeMap<String, Version>, ResolveError> {
    pubgrub_select_with_msrv(snapshot, roots, None)
}

/// Version selection using `pubgrub`, preferring versions compatible with `msrv`.
///
/// Returns selected `(name -> version)`, excluding the synthetic root.
pub fn pubgrub_select_with_msrv(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    msrv: Option<&Version>,
) -> Result<std::collections::BTreeMap<String, Version>, ResolveError> {
    pubgrub_select_with_target(
        snapshot,
        roots,
        &wolfrs_core::TargetTriple::host(),
        msrv,
        crate::model::ResolverKind::V3,
        &std::collections::BTreeMap::new(),
    )
}

/// Version selection for one target, resolver kind, and root feature request set.
///
/// Keys are solver package ids (`name@class`); callers that only need crate
/// names should use [`pubgrub_select_with_target`].
fn pubgrub_selection(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    target: &wolfrs_core::TargetTriple,
    msrv: Option<&Version>,
    kind: crate::model::ResolverKind,
    feature_requests: &BTreeMap<String, FeatureRequest>,
) -> Result<std::collections::BTreeMap<String, Version>, ResolveError> {
    let solve = |optional_enabled: &BTreeMap<String, std::collections::BTreeSet<String>>| {
        let provider = SnapshotProvider::with_optional_msrv(
            snapshot,
            roots,
            optional_enabled.clone(),
            msrv,
            target,
        );
        let selected = pubgrub::resolve(&provider, ROOT_PACKAGE.to_owned(), Version::new(0, 0, 0))
            .map_err(translate_pubgrub_error)?;
        Ok::<_, ResolveError>(
            selected
                .into_iter()
                .filter(|(id, _)| id != ROOT_PACKAGE)
                .collect::<std::collections::BTreeMap<_, _>>(),
        )
    };

    // Optional re-feed (slice 3e), iterated to a fixed point: enabling an
    // optional dependency can pull in crates that request further optionals
    // (`reqwest` -> `rustls` -> `ring`), and a single re-solve would stop at
    // the first level. The root's own feature requests participate, or a root
    // asking for an implicit optional-dependency feature would never pull it
    // in. Enabling is monotonic, so the loop terminates.
    let mut optional_enabled: BTreeMap<String, std::collections::BTreeSet<String>> =
        BTreeMap::new();
    let mut selected = solve(&optional_enabled)?;
    for _ in 0..8 {
        let next = collect_optionals(snapshot, &selected, feature_requests, kind);
        let mut merged = optional_enabled.clone();
        let mut changed = false;
        for (name, deps) in next {
            let entry = merged.entry(name).or_default();
            for dep in deps {
                changed |= entry.insert(dep);
            }
        }
        if !changed {
            break;
        }
        optional_enabled = merged;
        selected = solve(&optional_enabled)?;
    }
    collapse_selection(snapshot, &mut selected);
    Ok(selected)
}

/// Version selection collapsed to `(crate name -> version)`.
fn pubgrub_select_with_target(
    snapshot: &Snapshot,
    roots: &[RootDependency],
    target: &wolfrs_core::TargetTriple,
    msrv: Option<&Version>,
    kind: crate::model::ResolverKind,
    feature_requests: &BTreeMap<String, FeatureRequest>,
) -> Result<std::collections::BTreeMap<String, Version>, ResolveError> {
    let selection = pubgrub_selection(snapshot, roots, target, msrv, kind, feature_requests)?;
    let mut output = std::collections::BTreeMap::new();
    for (id, version) in selection {
        let (name, _class) = split_package_id(&id);
        output.entry(name.to_owned()).or_insert(version);
    }
    Ok(output)
}

/// Merges solver ids of one crate when a single version satisfies all their
/// requirements (`1` next to `=1.0.0`). Requirements that genuinely disagree
/// (`^0.2` next to `^0.3`) keep their separate versions.
fn collapse_selection(snapshot: &Snapshot, selected: &mut BTreeMap<String, Version>) {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in selected.keys() {
        groups
            .entry(split_package_id(id).0.to_owned())
            .or_default()
            .push(id.clone());
    }
    for (name, ids) in groups {
        if ids.len() < 2 {
            continue;
        }
        let reqs: Vec<VersionReq> = ids
            .iter()
            .filter_map(|id| VersionReq::parse(split_package_id(id).1).ok())
            .collect();
        let shared = snapshot
            .versions(&name)
            .iter()
            .rev()
            .filter_map(|entry| Version::parse(&entry.vers).ok())
            .find(|version| version.pre.is_empty() && reqs.iter().all(|req| req.matches(version)));
        if let Some(version) = shared {
            for id in &ids {
                selected.remove(id);
            }
            selected.insert(package_id(&name, "merged"), version);
        }
    }
}

fn translate_pubgrub_error(error: pubgrub::PubGrubError<SnapshotProvider<'_>>) -> ResolveError {
    match error {
        pubgrub::PubGrubError::NoSolution(tree) => ResolveError::NoSolution {
            reason: <pubgrub::DefaultStringReporter as pubgrub::Reporter<
                String,
                crate::range::SemverRange,
                String,
            >>::report(&tree),
        },
        pubgrub::PubGrubError::ErrorRetrievingDependencies { source, .. } => source,
        pubgrub::PubGrubError::ErrorChoosingVersion { source, .. } => source,
        pubgrub::PubGrubError::ErrorInShouldCancel(source) => source,
    }
}

fn collect_optionals(
    snapshot: &Snapshot,
    selected: &BTreeMap<String, Version>,
    feature_requests: &BTreeMap<String, FeatureRequest>,
    kind: crate::model::ResolverKind,
) -> BTreeMap<String, std::collections::BTreeSet<String>> {
    let mut optionals: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for (id, version) in selected {
        let (name, _class) = split_package_id(id);
        let Some(entry) = snapshot.find(name, version) else {
            continue;
        };
        let mut request = feature_requests.get(name).cloned().unwrap_or_default();
        // Merge incoming feature requests from selected edges.
        for (other_id, other_version) in selected {
            if other_id == id {
                continue;
            }
            let (other_name, _) = split_package_id(other_id);
            if let Some(other) = snapshot.find(other_name, other_version) {
                for dependency in &other.deps {
                    if dep_name(dependency) == name
                        && feature_kind_allowed(
                            DependencyKind::from_index(dependency.kind.as_deref()),
                            kind,
                        )
                    {
                        request.features.extend(dependency.features.iter().cloned());
                        request.default_features =
                            request.default_features || dependency.default_features;
                    }
                }
            }
        }
        let computed = compute_features(entry, &request);
        if !computed.optional_deps.is_empty() {
            optionals
                .entry(name.to_owned())
                .or_default()
                .extend(computed.optional_deps);
        }
    }
    optionals
}

/// Whether a dependency edge kind contributes to feature unification.
///
/// Cargo v1 shares features across `build`/`dev`; v2/v3 do not leak `build`
/// dependency features into the normal dependency feature set.
#[must_use]
pub fn feature_kind_allowed(kind: DependencyKind, resolver: crate::model::ResolverKind) -> bool {
    match resolver {
        crate::model::ResolverKind::V1 => true,
        crate::model::ResolverKind::V2 | crate::model::ResolverKind::V3 => {
            // Cargo v2/v3: no `build`-dep feature leakage and no `dev` sharing.
            matches!(kind, DependencyKind::Normal)
        }
    }
}

/// Whether a registry `target` constraint applies to `target`.
///
/// Accepts `cfg(...)` expressions or a literal target triple. A `None` caller
/// means no constraint. See [`resolve_with_target`].
#[must_use]
pub fn target_matches(target_constraint: &str, target: &wolfrs_core::TargetTriple) -> bool {
    let constraint = target_constraint.trim();
    if constraint.is_empty() {
        return true;
    }
    if let Some(inner) = constraint
        .strip_prefix("cfg")
        .and_then(|rest| rest.trim().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return eval_cfg(inner, target, &std::collections::BTreeSet::new());
    }
    // Literal target triple.
    constraint == target.as_str()
}

fn eval_cfg(
    expr: &str,
    target: &wolfrs_core::TargetTriple,
    features: &std::collections::BTreeSet<String>,
) -> bool {
    let expr = expr.trim();
    if expr.is_empty() {
        return true;
    }
    if let Some(inner) = expr
        .strip_prefix("all")
        .and_then(|rest| rest.trim().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return split_top_level(inner, ',')
            .iter()
            .all(|part| eval_cfg(part, target, features));
    }
    if let Some(inner) = expr
        .strip_prefix("any")
        .and_then(|rest| rest.trim().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return split_top_level(inner, ',')
            .iter()
            .any(|part| eval_cfg(part, target, features));
    }
    if let Some(inner) = expr
        .strip_prefix("not")
        .and_then(|rest| rest.trim().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return !eval_cfg(inner, target, features);
    }
    atom_matches(expr, target, features)
}

fn atom_matches(
    atom: &str,
    target: &wolfrs_core::TargetTriple,
    features: &std::collections::BTreeSet<String>,
) -> bool {
    let atom = atom.trim();
    let (key, value) = match atom.split_once('=') {
        Some((key, value)) => (key.trim(), Some(value.trim().trim_matches('"'))),
        None => (atom, None),
    };
    let triple = target.as_str();
    let mut parts = triple.split('-');
    let arch = parts.next().unwrap_or_default();
    let vendor = parts.next().unwrap_or_default();
    let os = parts.next().unwrap_or_default();
    let env = parts.next().unwrap_or_default();
    let target_os = match os {
        "windows" => "windows",
        "macos" | "ios" => "macos",
        "" => "unknown",
        other => other,
    };
    let unix = target_os != "windows" && target_os != "unknown";
    match key {
        "unix" => value.is_none() && unix,
        "windows" => value.is_none() && target_os == "windows",
        "target_os" => value == Some(target_os),
        "target_family" => value == Some(if unix { "unix" } else { "windows" }),
        "target_arch" => value == Some(arch),
        "target_vendor" => value == Some(vendor),
        "target_env" => value == Some(env),
        "target_abi" => value == Some(env),
        "target_pointer_width" => value == Some(pointer_width(arch)),
        "target_endian" => value == Some("little"),
        "target_has_atomic" => {
            value.is_some_and(|width| matches!(width, "8" | "16" | "32" | "64" | "ptr"))
        }
        "debug_assertions" => value.is_none() || value == Some("true"),
        "feature" => value.is_some_and(|feature| features.contains(feature)), // `cfg(feature=...)` against enabled features
        _ => false,
    }
}

fn pointer_width(arch: &str) -> &str {
    match arch {
        "x86_64" | "aarch64" | "s390x" | "riscv64" | "powerpc64" | "loongarch64" | "sparc64" => {
            "64"
        }
        _ => "32",
    }
}

fn split_top_level(text: &str, sep: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for character in text.chars() {
        match character {
            '(' => {
                depth += 1;
                current.push(character);
            }
            ')' => {
                depth -= 1;
                current.push(character);
            }
            c if c == sep && depth == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
            }
            c => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

/// `cfg(...)` matching with `cfg(feature=...)` checked against `features`.
#[must_use]
pub fn target_matches_with_features(
    target_constraint: &str,
    target: &wolfrs_core::TargetTriple,
    features: &std::collections::BTreeSet<String>,
) -> bool {
    let constraint = target_constraint.trim();
    if constraint.is_empty() {
        return true;
    }
    if let Some(inner) = constraint
        .strip_prefix("cfg")
        .and_then(|rest| rest.trim().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return eval_cfg(inner, target, features);
    }
    constraint == target.as_str()
}
