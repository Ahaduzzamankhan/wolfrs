//! Translate Cargo [`semver::VersionReq`] into canonical `pubgrub::Ranges`.
//!
//! `pubgrub` operates on sets of versions; Cargo expresses requirements with
//! `*`, `=`, `<`, `<=`, `>`, `>=`, `~`, and `^`. This module maps every
//! comparator to a half-open interval union over `semver::Version` and ANDs
//! comparators, producing a canonical [`Ranges`] set.
//!
//! **Boundary:** `pubgrub` types remain private to `wolfrs-resolver`.

use pubgrub::Ranges;
use semver::{BuildMetadata, Comparator, Op, Prerelease, Version, VersionReq};

/// Builds a canonical version set from a Cargo requirement.
///
/// An empty requirement list (`*`) yields [`SemverRange::full`]. Parsing must
/// happen before calling this; see [`parse_req`].
#[must_use]
pub fn ranges_from_req(req: &VersionReq) -> SemverRange {
    if req.comparators.is_empty() {
        return SemverRange::full();
    }
    let mut result = Ranges::full();
    for comparator in &req.comparators {
        result = result.intersection(&comparator_ranges(comparator));
    }
    SemverRange::from_inner(result)
}

/// Parses a Cargo requirement and returns the canonical set, or a typed error.
pub fn parse_req(text: &str) -> Result<SemverRange, semver::Error> {
    Ok(ranges_from_req(&VersionReq::parse(text)?))
}

/// A canonical version-set newtype.
///
/// `pubgrub`'s `Ranges` is an implementation detail kept private inside
/// `wolfrs-resolver`; this newtype implements [`pubgrub::VersionSet`] without
/// exposing any `pubgrub` type across the public boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemverRange {
    inner: Ranges<Version>,
}

impl SemverRange {
    /// Wraps a canonical `Ranges`.
    #[must_use]
    pub fn from_inner(inner: Ranges<Version>) -> Self {
        Self { inner }
    }

    /// Empty set.
    #[must_use]
    pub fn empty() -> Self {
        Self::from_inner(Ranges::empty())
    }

    /// Full set.
    #[must_use]
    pub fn full() -> Self {
        Self::from_inner(Ranges::full())
    }

    /// Singleton.
    #[must_use]
    pub fn singleton(version: Version) -> Self {
        Self::from_inner(Ranges::singleton(version))
    }

    /// Whether `version` is in the set.
    #[must_use]
    pub fn contains(&self, version: &Version) -> bool {
        self.inner.contains(version)
    }

    /// Intersection.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        Self::from_inner(self.inner.intersection(&other.inner))
    }

    /// Union.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        Self::from_inner(self.inner.union(&other.inner))
    }

    /// Complement.
    #[must_use]
    pub fn complement(&self) -> Self {
        Self::from_inner(self.inner.complement())
    }
}

impl std::fmt::Display for SemverRange {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(formatter)
    }
}

impl pubgrub::VersionSet for SemverRange {
    type V = Version;

    fn empty() -> Self {
        Self::empty()
    }

    fn singleton(version: Version) -> Self {
        Self::singleton(version)
    }

    fn complement(&self) -> Self {
        Self::complement(self)
    }

    fn intersection(&self, other: &Self) -> Self {
        Self::intersection(self, other)
    }

    fn contains(&self, version: &Version) -> bool {
        Self::contains(self, version)
    }

    fn full() -> Self {
        Self::full()
    }

    fn union(&self, other: &Self) -> Self {
        Self::union(self, other)
    }
}

fn comparator_ranges(comparator: &Comparator) -> Ranges<Version> {
    let pre = comparator.pre.clone();
    let major = comparator.major;
    let minor = comparator.minor;
    let patch = comparator.patch;

    match comparator.op {
        Op::Wildcard => match (minor, patch) {
            (None, None) => Ranges::between(
                version(major, 0, 0, &pre),
                version(major + 1, 0, 0, &Prerelease::EMPTY),
            ),
            (Some(minor), None) => Ranges::between(
                version(major, minor, 0, &pre),
                version(major, minor + 1, 0, &Prerelease::EMPTY),
            ),
            (Some(minor), Some(patch)) => {
                // `1.2.3.*` is not valid Cargo; treat it as exact `1.2.3`.
                Ranges::singleton(version(major, minor, patch, &pre))
            }
            (None, Some(_)) => Ranges::between(
                version(major, 0, 0, &pre),
                version(major + 1, 0, 0, &Prerelease::EMPTY),
            ),
        },
        Op::Exact => match (minor, patch) {
            (Some(minor), Some(patch)) => Ranges::singleton(version(major, minor, patch, &pre)),
            (Some(minor), None) => Ranges::between(
                version(major, minor, 0, &pre),
                version(major, minor + 1, 0, &Prerelease::EMPTY),
            ),
            (None, _) => Ranges::between(
                version(major, 0, 0, &pre),
                version(major + 1, 0, 0, &Prerelease::EMPTY),
            ),
        },
        Op::GreaterEq => Ranges::higher_than(lower_bound(major, minor, patch, &pre)),
        Op::Greater => Ranges::strictly_higher_than(lower_bound(major, minor, patch, &pre)),
        Op::Less => Ranges::strictly_lower_than(lower_bound(major, minor, patch, &pre)),
        Op::LessEq => match (minor, patch) {
            (Some(minor), Some(patch)) => Ranges::lower_than(version(major, minor, patch, &pre)),
            // `<=1.2` in Cargo means `<1.3.0`, not `<=1.2.0`.
            (Some(minor), None) => {
                Ranges::strictly_lower_than(version(major, minor + 1, 0, &Prerelease::EMPTY))
            }
            (None, _) => Ranges::strictly_lower_than(version(major + 1, 0, 0, &Prerelease::EMPTY)),
        },
        Op::Tilde => {
            let lower = lower_bound(major, minor, patch, &pre);
            let upper = match minor {
                Some(minor) => version(major, minor + 1, 0, &Prerelease::EMPTY),
                None => version(major + 1, 0, 0, &Prerelease::EMPTY),
            };
            Ranges::between(lower, upper)
        }
        Op::Caret => {
            let lower = lower_bound(major, minor, patch, &pre);
            Ranges::between(lower, caret_upper(major, minor, patch))
        }
        // `semver::Op` is `#[non_exhaustive]`; unknown future operators must not
        // silently narrow the set.
        _ => Ranges::full(),
    }
}

fn lower_bound(major: u64, minor: Option<u64>, patch: Option<u64>, pre: &Prerelease) -> Version {
    version(major, minor.unwrap_or(0), patch.unwrap_or(0), pre)
}

fn caret_upper(major: u64, minor: Option<u64>, patch: Option<u64>) -> Version {
    match (major, minor, patch) {
        (0, Some(0), Some(patch)) => version(0, 0, patch + 1, &Prerelease::EMPTY),
        (0, Some(minor), _) => version(0, minor + 1, 0, &Prerelease::EMPTY),
        (0, None, _) => version(1, 0, 0, &Prerelease::EMPTY),
        (major, _, _) if major > 0 => version(major + 1, 0, 0, &Prerelease::EMPTY),
        _ => version(major + 1, 0, 0, &Prerelease::EMPTY),
    }
}

fn version(major: u64, minor: u64, patch: u64, pre: &Prerelease) -> Version {
    Version {
        major,
        minor,
        patch,
        pre: pre.clone(),
        build: BuildMetadata::EMPTY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str) -> SemverRange {
        parse_req(text).expect("valid requirement")
    }

    fn v(text: &str) -> Version {
        Version::parse(text).expect("valid version")
    }

    fn matches(req: &str, version: &str) -> bool {
        set(req).contains(&v(version))
    }

    #[test]
    fn wildcard_matches_anything() {
        assert!(set("*").contains(&v("0.1.2")));
        assert!(set("*").contains(&v("99.0.0")));
        assert!(matches("1.*", "1.9.9"));
        assert!(!matches("1.*", "2.0.0"));
        assert!(matches("1.2.*", "1.2.9"));
        assert!(!matches("1.2.*", "1.3.0"));
    }

    #[test]
    fn caret_follows_cargo_semantics() {
        assert!(matches("^1.2.3", "1.9.9"));
        assert!(!matches("^1.2.3", "2.0.0"));
        assert!(!matches("^1.2.3", "1.2.2"));
        assert!(matches("1.2.3", "1.9.9")); // bare == caret
        assert!(matches("^0.2.3", "0.2.9"));
        assert!(!matches("^0.2.3", "0.3.0"));
        assert!(matches("^0.0.3", "0.0.3"));
        assert!(!matches("^0.0.3", "0.0.4"));
        assert!(matches("^0.2", "0.2.9"));
        assert!(!matches("^0.2", "0.3.0"));
        assert!(matches("^0.0", "0.0.9")); // `^0.0` allows 0.0.*
    }

    #[test]
    fn tilde_locks_minor_or_major() {
        assert!(matches("~1.2.3", "1.2.9"));
        assert!(!matches("~1.2.3", "1.3.0"));
        assert!(matches("~1.2", "1.2.9"));
        assert!(!matches("~1.2", "1.3.0"));
        assert!(matches("~1", "1.9.0"));
        assert!(!matches("~1", "2.0.0"));
    }

    #[test]
    fn exact_and_range_comparators() {
        assert!(matches("=1.2.3", "1.2.3"));
        assert!(!matches("=1.2.3", "1.2.4"));
        assert!(matches(">=1.2.3", "2.0.0"));
        assert!(!matches(">1.2.3", "1.2.3"));
        assert!(matches(">1.2.3", "1.2.4"));
        assert!(matches("<2.0.0", "1.9.9"));
        assert!(!matches("<2.0.0", "2.0.0"));
        assert!(matches("<=1.2.3", "1.2.3"));
        assert!(!matches("<=1.2.3", "1.2.4"));
        assert!(matches("<=1.2", "1.2.9")); // Cargo `<=1.2` => `<1.3.0`
    }

    #[test]
    fn comparators_are_intersected() {
        assert!(matches(">=1.2, <1.3", "1.2.9"));
        assert!(!matches(">=1.2, <1.3", "1.3.0"));
        assert!(matches("^1.2, <1.5", "1.4.9"));
        assert!(!matches("^1.2, <1.5", "1.5.0"));
    }

    #[test]
    fn canonical_equality_for_equivalent_sets() {
        assert_eq!(set("=1.2.3"), set("=1.2.3"));
        assert_eq!(set(">=1, <4, >=2, <5"), set(">=2, <4"));
    }
}
