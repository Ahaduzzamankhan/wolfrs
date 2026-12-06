//! Host memory and CPU telemetry.
//!
//! `WolfPilot` samples host memory through `sysinfo` and lets tests (and
//! constrained CI jobs) substitute a synthetic snapshot with
//! [`MEMORY_OVERRIDE_ENV`]. Sampling never fails: an unsupported platform
//! reports zeroes, and the controller treats zero totals as "no pressure".

/// Environment variable used to simulate memory pressure in tests.
///
/// The value is `<available-bytes>:<total-bytes>`.
pub const MEMORY_OVERRIDE_ENV: &str = "WOLFRS_PILOT_MEMORY_OVERRIDE";

/// One point-in-time view of host memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostSnapshot {
    /// Installed RAM in bytes.
    pub total_memory: u64,
    /// RAM the operating system reports as available for new work.
    pub available_memory: u64,
    /// Swap space in bytes.
    pub total_swap: u64,
    /// Swap space currently in use.
    pub used_swap: u64,
}

impl HostSnapshot {
    /// Returns the available fraction of total RAM in whole percent.
    ///
    /// Returns `None` when the total is unknown.
    #[must_use]
    pub fn available_percent(&self) -> Option<u64> {
        if self.total_memory == 0 {
            return None;
        }
        Some(
            self.available_memory
                .min(self.total_memory)
                .saturating_mul(100)
                / self.total_memory,
        )
    }

    /// Returns the percentage of swap currently in use.
    #[must_use]
    pub fn swap_percent(&self) -> u64 {
        if self.total_swap == 0 {
            return 0;
        }
        self.used_swap.min(self.total_swap).saturating_mul(100) / self.total_swap
    }
}

/// Samples the host, honoring the test override when it is set.
#[must_use]
pub fn sample() -> HostSnapshot {
    memory_override().unwrap_or_else(sample_host)
}

/// Samples the real host with `sysinfo`.
#[must_use]
pub fn sample_host() -> HostSnapshot {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    HostSnapshot {
        total_memory: system.total_memory(),
        available_memory: system.available_memory(),
        total_swap: system.total_swap(),
        used_swap: system.used_swap(),
    }
}

/// Returns the synthetic snapshot from [`MEMORY_OVERRIDE_ENV`], if valid.
#[must_use]
pub fn memory_override() -> Option<HostSnapshot> {
    let raw = std::env::var_os(MEMORY_OVERRIDE_ENV)?;
    parse_override(raw.to_str()?)
}

/// Parses an `<available>:<total>` memory override.
///
/// A total of zero is rejected so the controller cannot divide by it.
#[must_use]
pub fn parse_override(raw: &str) -> Option<HostSnapshot> {
    let (available, total) = raw.trim().split_once(':')?;
    let available = available.trim().parse::<u64>().ok()?;
    let total = total.trim().parse::<u64>().ok()?;
    if total == 0 || available > total {
        return None;
    }
    Some(HostSnapshot {
        total_memory: total,
        available_memory: available,
        total_swap: 0,
        used_swap: 0,
    })
}

/// Returns the number of logical CPUs available to this process.
#[must_use]
pub fn detected_cores() -> usize {
    std::thread::available_parallelism().map_or(1, |count| count.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_parsing_requires_a_nonzero_total() {
        let parsed = parse_override("1073741824:4294967296").expect("valid override");
        assert_eq!(parsed.total_memory, 4_294_967_296);
        assert_eq!(parsed.available_memory, 1_073_741_824);
        assert_eq!(parsed.available_percent(), Some(25));
        assert_eq!(parse_override("4294967296:1073741824"), None);
        assert_eq!(parse_override("0:0"), None);
        assert_eq!(parse_override("garbage"), None);
    }

    #[test]
    fn available_percent_is_unknown_without_a_total() {
        let unknown = HostSnapshot::default();
        assert_eq!(unknown.available_percent(), None);
        assert_eq!(unknown.swap_percent(), 0);
    }

    #[test]
    fn swap_percent_is_clamped_to_one_hundred() {
        let snapshot = HostSnapshot {
            total_memory: 1024,
            available_memory: 512,
            total_swap: 100,
            used_swap: 250,
        };
        assert_eq!(snapshot.swap_percent(), 100);
    }
}
