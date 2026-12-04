//! Cargo-style local feature closure over a resolved version.
//!
//! Supported specs in `[features]`: local feature names, `dep:name`, `name/feature`,
//! `name?/feature`, `default`, and implicit optional-dependency features.
//! Cross-package feature propagation is handled by the resolver caller; this
//! function computes local enabled features + optional-dependency enabling.

use std::collections::{BTreeMap, BTreeSet};

use wolfrs_registry::IndexVersion;

/// Requested features accumulated for one package across all edges.
#[derive(Clone, Debug, Default)]
pub struct FeatureRequest {
    /// Explicitly requested local feature names.
    pub features: BTreeSet<String>,
    /// Whether `default` is requested.
    pub default_features: bool,
    /// Optional dependencies explicitly enabled.
    pub optional_deps: BTreeSet<String>,
}

/// Result of computing features for one version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputedFeatures {
    /// Enabled local features.
    pub enabled: BTreeSet<String>,
    /// Optional dependencies enabled.
    pub optional_deps: BTreeSet<String>,
    /// Cross-package `name -> features` requests discovered in specs.
    pub cross_package: BTreeMap<String, BTreeSet<String>>,
}

/// Computes local features, optional-dependency enabling, and cross-package
/// feature requests for `version`.
#[must_use]
pub fn compute_features(version: &IndexVersion, request: &FeatureRequest) -> ComputedFeatures {
    let local = version.effective_features();
    let mut enabled = BTreeSet::new();
    let mut optional_deps = request.optional_deps.clone();
    let mut cross_package: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    let mut worklist: Vec<String> = request.features.iter().cloned().collect();
    if request.default_features {
        worklist.push("default".to_owned());
    }

    let mut visited = BTreeSet::new();
    while let Some(feature) = worklist.pop() {
        if !visited.insert(feature.clone()) {
            continue;
        }
        if feature == "default" && !request.default_features {
            continue;
        }
        if let Some(stripped) = feature.strip_prefix("dep:") {
            optional_deps.insert(stripped.to_owned());
            continue;
        }
        if let Some((dependency, feature_name)) = feature.split_once('/') {
            let (dependency, weak) = match dependency.strip_suffix('?') {
                Some(dependency) => (dependency, true),
                None => (dependency, false),
            };
            if !weak {
                optional_deps.insert(dependency.to_owned());
            }
            let dependency_enabled = optional_deps.contains(dependency)
                || visited.contains(&format!("dep:{dependency}"))
                || visited.contains(dependency);
            if !weak || dependency_enabled {
                cross_package
                    .entry(dependency.to_owned())
                    .or_default()
                    .insert(feature_name.to_owned());
            }
            if let Some(specs) = local.get(&feature) {
                worklist.extend(specs.iter().cloned());
                enabled.insert(feature.clone());
            }
            continue;
        }

        enabled.insert(feature.clone());
        if let Some(specs) = local.get(&feature) {
            worklist.extend(specs.iter().cloned());
        }
        if version
            .deps
            .iter()
            .any(|dependency| dependency.optional && dependency.name == feature)
        {
            optional_deps.insert(feature.clone());
        }
    }

    ComputedFeatures {
        enabled,
        optional_deps,
        cross_package,
    }
}
