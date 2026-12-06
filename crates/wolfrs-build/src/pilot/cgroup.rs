//! Container memory and CPU limit discovery.
//!
//! Container builds must obey the container's limits rather than the host's
//! totals, otherwise `WolfPilot` oversubscribes a 4 GiB cgroup on a 64 GiB
//! machine. This module reads cgroup v2 (`/sys/fs/cgroup/memory.max`,
//! `memory.current`, `cpu.max`) and falls back to the cgroup v1 layout.
//!
//! Every read is best-effort: a missing file, an unreadable file, or a
//! platform without cgroups simply yields `None` for that limit. Values of
//! `max` (and the v1 "unlimited" sentinel) mean "no limit".

use std::path::{Path, PathBuf};

/// Sentinel used by cgroup v1 for an unlimited memory limit (PAGE_COUNTER_MAX).
const V1_UNLIMITED: u64 = u64::MAX / 4096;

/// Effective container limits discovered from the cgroup hierarchy.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CgroupLimits {
    /// Hard memory limit in bytes (`memory.max`).
    pub memory_max: Option<u64>,
    /// Memory currently charged to the cgroup in bytes (`memory.current`).
    pub memory_current: Option<u64>,
    /// CPU allowance expressed in whole cores (`cpu.max` quota / period).
    pub cpu_max: Option<f64>,
}

impl CgroupLimits {
    /// Returns limits with every field unset.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            memory_max: None,
            memory_current: None,
            cpu_max: None,
        }
    }

    /// Reads the container limits from the platform cgroup hierarchy.
    #[must_use]
    pub fn read() -> Self {
        let root = default_root();
        let v2 = Self::read_v2(&root);
        if v2.memory_max.is_some() && v2.memory_current.is_some() && v2.cpu_max.is_some() {
            return v2;
        }
        v2.merge(Self::read_v1(&root))
    }

    /// Reads cgroup v2 limits from `root`.
    ///
    /// The root is a parameter so the parser can be tested against a temporary
    /// directory tree.
    #[must_use]
    pub fn read_v2(root: &Path) -> Self {
        Self {
            memory_max: read_trimmed(&root.join("memory.max"))
                .and_then(|raw| parse_memory_max(&raw)),
            memory_current: read_trimmed(&root.join("memory.current"))
                .and_then(|raw| parse_bytes(&raw)),
            cpu_max: read_trimmed(&root.join("cpu.max")).and_then(|raw| parse_cpu_max(&raw)),
        }
    }

    /// Reads the cgroup v1 layout from `root`.
    #[must_use]
    pub fn read_v1(root: &Path) -> Self {
        Self {
            memory_max: read_trimmed(&root.join("memory").join("memory.limit_in_bytes"))
                .and_then(|raw| parse_v1_memory(&raw)),
            memory_current: read_trimmed(&root.join("memory").join("memory.usage_in_bytes"))
                .and_then(|raw| parse_bytes(&raw)),
            cpu_max: read_trimmed(&root.join("cpu").join("cpu.cfs_quota_us"))
                .and_then(|quota| v1_cpu_cores(&quota, root)),
        }
    }

    /// Fills unset fields from `other`.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        Self {
            memory_max: self.memory_max.or(other.memory_max),
            memory_current: self.memory_current.or(other.memory_current),
            cpu_max: self.cpu_max.or(other.cpu_max),
        }
    }

    /// Returns whether any limit was discovered.
    #[must_use]
    pub const fn is_limited(&self) -> bool {
        self.memory_max.is_some() || self.cpu_max.is_some()
    }
}

/// Parses a cgroup v2 `memory.max` value.
///
/// Returns `None` for `max` (unlimited) and for values that are not numbers.
#[must_use]
pub fn parse_memory_max(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed == "max" {
        return None;
    }
    parse_bytes(trimmed).filter(|bytes| *bytes > 0)
}

/// Parses a cgroup v1 `memory.limit_in_bytes` value.
#[must_use]
pub fn parse_v1_memory(raw: &str) -> Option<u64> {
    parse_bytes(raw.trim()).filter(|bytes| *bytes > 0 && *bytes < V1_UNLIMITED)
}

/// Parses a decimal byte count, tolerating surrounding whitespace.
#[must_use]
pub fn parse_bytes(raw: &str) -> Option<u64> {
    raw.trim().parse::<u64>().ok().filter(|value| *value > 0)
}

/// Parses a cgroup v2 `cpu.max` value (`"<quota> <period>"`, or `"max <period>"`).
///
/// The result is the quota expressed in whole cores.
#[must_use]
pub fn parse_cpu_max(raw: &str) -> Option<f64> {
    let mut fields = raw.split_whitespace();
    let quota = fields.next()?;
    let period = fields.next()?.parse::<f64>().ok()?;
    if quota == "max" || period <= 0.0 {
        return None;
    }
    let quota = quota.parse::<f64>().ok()?;
    let cores = quota / period;
    if cores > 0.0 { Some(cores) } else { None }
}

/// Converts a cgroup v1 quota to whole cores using the sibling `period` file.
fn v1_cpu_cores(quota: &str, root: &Path) -> Option<f64> {
    let quota = quota.trim().parse::<f64>().ok()?;
    if quota <= 0.0 {
        return None;
    }
    let period = read_trimmed(&root.join("cpu").join("cpu.cfs_period_us"))
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|period| *period > 0.0)?;
    let cores = quota / period;
    if cores > 0.0 { Some(cores) } else { None }
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|contents| contents.trim().to_owned())
        .filter(|contents| !contents.is_empty())
}

/// Returns the cgroup v2 root used by [`CgroupLimits::read`].
#[must_use]
pub fn default_root() -> PathBuf {
    PathBuf::from("/sys/fs/cgroup")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_max_parses_limits_and_unlimited_markers() {
        assert_eq!(parse_memory_max("4294967296"), Some(4_294_967_296));
        assert_eq!(parse_memory_max("4294967296\n"), Some(4_294_967_296));
        assert_eq!(parse_memory_max("max"), None);
        assert_eq!(parse_memory_max("0"), None);
        assert_eq!(parse_memory_max("not-a-number"), None);
    }

    #[test]
    fn v1_unlimited_sentinel_is_treated_as_unlimited() {
        assert_eq!(parse_v1_memory("1073741824"), Some(1_073_741_824));
        assert_eq!(parse_v1_memory("9223372036854771712"), None);
        assert_eq!(parse_v1_memory("-1"), None);
    }

    #[test]
    fn cpu_max_parses_quota_in_cores() {
        assert_eq!(parse_cpu_max("200000 100000"), Some(2.0));
        assert_eq!(parse_cpu_max("max 100000"), None);
        assert_eq!(parse_cpu_max("50000 100000"), Some(0.5));
        assert_eq!(parse_cpu_max("garbage"), None);
    }

    #[test]
    fn v2_tree_is_read_from_the_supplied_root() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        std::fs::write(root.join("memory.max"), "8589934592\n").expect("write memory.max");
        std::fs::write(root.join("memory.current"), "1073741824\n").expect("write memory.current");
        std::fs::write(root.join("cpu.max"), "400000 100000\n").expect("write cpu.max");
        let limits = CgroupLimits::read_v2(root);
        assert_eq!(limits.memory_max, Some(8_589_934_592));
        assert_eq!(limits.memory_current, Some(1_073_741_824));
        assert_eq!(limits.cpu_max, Some(4.0));
        assert!(limits.is_limited());
    }

    #[test]
    fn missing_cgroup_files_yield_no_limits() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let limits = CgroupLimits::read_v2(directory.path());
        assert_eq!(limits, CgroupLimits::none());
        assert!(!limits.is_limited());
    }

    #[test]
    fn v1_tree_is_parsed_with_the_sibling_period() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        std::fs::create_dir_all(root.join("memory")).expect("memory directory");
        std::fs::create_dir_all(root.join("cpu")).expect("cpu directory");
        std::fs::write(
            root.join("memory").join("memory.limit_in_bytes"),
            "2147483648",
        )
        .expect("write limit");
        std::fs::write(
            root.join("memory").join("memory.usage_in_bytes"),
            "536870912",
        )
        .expect("write usage");
        std::fs::write(root.join("cpu").join("cpu.cfs_quota_us"), "150000").expect("write quota");
        std::fs::write(root.join("cpu").join("cpu.cfs_period_us"), "100000").expect("write period");
        let limits = CgroupLimits::read_v1(root);
        assert_eq!(limits.memory_max, Some(2_147_483_648));
        assert_eq!(limits.memory_current, Some(536_870_912));
        assert_eq!(limits.cpu_max, Some(1.5));
    }

    #[test]
    fn merge_fills_only_unset_fields() {
        let primary = CgroupLimits {
            memory_max: Some(1024),
            memory_current: None,
            cpu_max: None,
        };
        let fallback = CgroupLimits {
            memory_max: Some(4096),
            memory_current: Some(512),
            cpu_max: Some(2.0),
        };
        let merged = primary.merge(fallback);
        assert_eq!(merged.memory_max, Some(1024));
        assert_eq!(merged.memory_current, Some(512));
        assert_eq!(merged.cpu_max, Some(2.0));
    }
}
