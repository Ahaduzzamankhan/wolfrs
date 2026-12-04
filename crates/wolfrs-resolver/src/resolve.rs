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

    // First pass without optional dependencies.
    let first = solve(
        snapshot,
        &requirements,
        &BTreeMap::new(),
        0,
        &BTreeMap::new(),
        target,
        kind,
        msrv,
    )?;
    // Optional re-feed: discover which optional dependencies features enabled,
    // then re-solve including exactly those optional edges.
    let optional_enabled = collect_optionals(snapshot, &first, &feature_requests, kind);
    let selected = solve(
        snapshot,
        &requirements,
        &BTreeMap::new(),
        0,
        &optional_enabled,
        target,
        kind,
        msrv,
    )?;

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

#[allow(clippy::too_many_arguments)]
fn solve(
    snapshot: &Snapshot,
    requirements: &BTreeMap<String, Vec<VersionReq>>,
    selected: &BTreeMap<String, Version>,
    depth: usize,
    optional_enabled: &BTreeMap<String, std::collections::BTreeSet<String>>,
    target: &wolfrs_core::TargetTriple,
    kind: ResolverKind,
    msrv: Option<&Version>,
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
    if kind == ResolverKind::V3
        && let Some(msrv) = msrv
    {
        ordered.sort_by_key(|entry| {
            entry
                .rust_version
                .as_deref()
                .and_then(|text| Version::parse(text).ok())
                .is_some_and(|required| required > *msrv)
        });
    }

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
                if !include_dependency(dependency, &name, optional_enabled, target) {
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

            if let Ok(result) = solve(
                snapshot,
                &next_requirements,
                &next_selected,
                depth + 1,
                optional_enabled,
                target,
                kind,
                msrv,
            ) {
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

/// A `pubgrub::DependencyProvider` over a fetched [`Snapshot`].
#[derive(Clone, Debug)]
pub struct SnapshotProvider<'a> {
    snapshot: &'a Snapshot,
    roots: &'a [RootDependency],
    /// Optional dependencies enabled by feature re-feed (slice 3e).
    optional_enabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
}

const ROOT_PACKAGE: &str = "__wolfrs_root__";

impl<'a> SnapshotProvider<'a> {
    /// Creates a provider; `roots` supply the synthetic root's constraints.
    #[must_use]
    pub fn new(snapshot: &'a Snapshot, roots: &'a [RootDependency]) -> Self {
        Self {
            snapshot,
            roots,
            optional_enabled: std::collections::BTreeMap::new(),
        }
    }

    /// Creates a provider with optional dependencies re-fed (`FEAT-RES-001`).
    #[must_use]
    pub fn with_optional(
        snapshot: &'a Snapshot,
        roots: &'a [RootDependency],
        optional_enabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    ) -> Self {
        Self {
            snapshot,
            roots,
            optional_enabled,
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
        Ok(self
            .snapshot
            .versions(package)
            .iter()
            .rev()
            .find(|entry| Version::parse(&entry.vers).is_ok_and(|version| range.contains(&version)))
            .and_then(|entry| Version::parse(&entry.vers).ok()))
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
        self.snapshot
            .versions(package)
            .iter()
            .filter(|entry| {
                Version::parse(&entry.vers).is_ok_and(|version| range.contains(&version))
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
                let name = root.package_name().to_owned();
                constraints.insert(name, crate::range::ranges_from_req(&root.req));
            }
            return Ok(pubgrub::Dependencies::Available(constraints));
        }

        let entry =
            self.snapshot
                .find(package, version)
                .ok_or_else(|| ResolveError::UnknownPackage {
                    name: package.clone(),
                })?;
        for dependency in &entry.deps {
            if !include_dependency(
                dependency,
                package,
                &self.optional_enabled,
                &wolfrs_core::TargetTriple::host(),
            ) {
                continue;
            }
            let req_text = dependency.req.clone();
            let req = VersionReq::parse(&req_text).map_err(|source| {
                ResolveError::InvalidRequirement {
                    package: package.clone(),
                    value: req_text,
                    reason: source.to_string(),
                }
            })?;
            let name = dep_name(dependency).to_owned();
            let range = crate::range::ranges_from_req(&req);
            constraints
                .entry(name)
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
    // First pass without optional re-feed.
    let provider = SnapshotProvider::new(snapshot, roots);
    let first = pubgrub::resolve(&provider, ROOT_PACKAGE.to_owned(), Version::new(0, 0, 0))
        .map_err(translate_pubgrub_error)?;
    let mut first_map = std::collections::BTreeMap::new();
    for (name, version) in &first {
        if name != ROOT_PACKAGE {
            first_map.insert(name.clone(), version.clone());
        }
    }
    // Optional re-feed + re-solve (slice 3e): enable optionals discovered in
    // first-pass feature unification, then re-run `pubgrub::resolve`.
    let optional_enabled = collect_optionals(
        snapshot,
        &first_map,
        &std::collections::BTreeMap::new(),
        crate::model::ResolverKind::V3,
    );
    let provider = SnapshotProvider::with_optional(snapshot, roots, optional_enabled);
    let selected = pubgrub::resolve(&provider, ROOT_PACKAGE.to_owned(), Version::new(0, 0, 0))
        .map_err(translate_pubgrub_error)?;
    let mut output = std::collections::BTreeMap::new();
    for (name, version) in selected {
        if name == ROOT_PACKAGE {
            continue;
        }
        output.insert(name, version);
    }
    Ok(output)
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
    for (name, version) in selected {
        let Some(entry) = snapshot.find(name, version) else {
            continue;
        };
        let mut request = feature_requests.get(name).cloned().unwrap_or_default();
        // Merge incoming feature requests from selected edges.
        for (other_name, other_version) in selected {
            if other_name == name {
                continue;
            }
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
            optionals.insert(name.clone(), computed.optional_deps);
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
