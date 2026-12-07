//! Adaptive token-budget state machine.
//!
//! Cargo's `-j N` is static: it never reacts when memory runs out mid-build.
//! `WolfPilot` computes a concurrency budget from CPU count, container CPU
//! quota, and the selected resource profile, then modulates it as memory
//! pressure changes. Tokens are withheld gradually — a critical reading halves
//! the budget but never cancels in-flight compilations, and the budget ramps
//! back one token at a time once pressure clears.
//!
//! The state machine is pure and deterministic so it can be exercised with
//! synthetic snapshots instead of an actually memory-starved machine.

use wolfrs_config::ResourceProfile;

use crate::pilot::cgroup::CgroupLimits;
use crate::pilot::monitor::HostSnapshot;

/// Memory-pressure band derived from free RAM and swap activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    /// Enough headroom for the full budget.
    Calm,
    /// Shrink concurrency gradually.
    Elevated,
    /// Halve concurrency and keep draining.
    Critical,
}

impl Pressure {
    /// Stable lowercase spelling used in diagnostics and telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Elevated => "elevated",
            Self::Critical => "critical",
        }
    }
}

/// One scheduling decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// Compiler slots currently granted.
    pub jobs: usize,
    /// Slots the profile could grant with unlimited memory headroom.
    pub cap: usize,
    /// Slots deliberately withheld from the build.
    pub withheld: usize,
    /// Pressure band that produced this decision.
    pub pressure: Pressure,
}

/// Concurrency budget controller for one build invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenController {
    profile: ResourceProfile,
    cap: usize,
    current: usize,
}

impl TokenController {
    /// Creates a controller for `profile`.
    ///
    /// `cores` is the logical CPU count, `cpu_quota` is the container CPU
    /// allowance in whole cores (if any), and `explicit_jobs` is the user's
    /// `--jobs` override, which wins over the profile ceiling.
    #[must_use]
    pub fn new(
        profile: ResourceProfile,
        cores: usize,
        cpu_quota: Option<f64>,
        explicit_jobs: Option<u32>,
    ) -> Self {
        let cores = cores.max(1);
        let by_cpu = match cpu_quota {
            Some(quota) if quota >= 1.0 => (quota.floor() as usize).max(1),
            Some(quota) if quota > 0.0 => 1,
            _ => cores,
        };
        let profile_cap = match profile {
            ResourceProfile::Fast => cores,
            // Leave headroom for an editor, browser, and language server.
            ResourceProfile::Balanced => (cores.saturating_mul(7)).div_ceil(8).max(1),
            ResourceProfile::LowResource => (cores / 2).clamp(1, 4),
        };
        let cap = match explicit_jobs {
            Some(jobs) => (jobs as usize).max(1),
            None => profile_cap.min(by_cpu).max(1),
        };
        Self {
            profile,
            cap,
            current: cap,
        }
    }

    /// Restores a controller at a known budget.
    ///
    /// The live telemetry loop uses this to continue from the plan the build
    /// driver already applied instead of recomputing a fresh ceiling.
    #[must_use]
    pub fn resume(profile: ResourceProfile, cap: usize, current: usize) -> Self {
        let cap = cap.max(1);
        Self {
            profile,
            cap,
            current: current.clamp(1, cap),
        }
    }

    /// Returns the profile this controller was created for.
    #[must_use]
    pub const fn profile(&self) -> ResourceProfile {
        self.profile
    }

    /// Returns the profile ceiling.
    #[must_use]
    pub const fn cap(&self) -> usize {
        self.cap
    }

    /// Returns the currently granted slots.
    #[must_use]
    pub const fn current(&self) -> usize {
        self.current
    }

    /// Folds one pressure reading into the budget.
    pub fn observe(&mut self, pressure: Pressure) -> Schedule {
        match pressure {
            Pressure::Critical => self.current = (self.current / 2).max(1),
            Pressure::Elevated => self.current = self.current.saturating_sub(1).max(1),
            Pressure::Calm => self.current = self.current.saturating_add(1).min(self.cap),
        }
        Schedule {
            jobs: self.current,
            cap: self.cap,
            withheld: self.cap.saturating_sub(self.current),
            pressure,
        }
    }
}

/// Classifies memory pressure for `profile`.
///
/// The effective total is the smaller of host RAM and the cgroup memory limit.
/// When the cgroup's current usage is known it further bounds available
/// memory, so a busy container is never treated as having the host's headroom.
#[must_use]
pub fn classify(
    snapshot: &HostSnapshot,
    profile: ResourceProfile,
    cgroup: &CgroupLimits,
) -> Pressure {
    let total = match (cgroup.memory_max, snapshot.total_memory) {
        (Some(limit), 0) => limit,
        (Some(limit), host) => limit.min(host),
        (None, host) => host,
    };
    if total == 0 {
        return Pressure::Calm;
    }
    let mut available = snapshot.available_memory;
    if let (Some(limit), Some(current)) = (cgroup.memory_max, cgroup.memory_current) {
        available = available.min(limit.saturating_sub(current));
    }
    let percent = available.min(total).saturating_mul(100) / total;
    let (critical, elevated) = match profile {
        ResourceProfile::Fast => (8, 15),
        ResourceProfile::Balanced => (12, 25),
        ResourceProfile::LowResource => (20, 35),
    };
    let pressure = if percent < critical {
        Pressure::Critical
    } else if percent < elevated {
        Pressure::Elevated
    } else {
        Pressure::Calm
    };
    // Any meaningful swap-in activity means the machine is already thrashing;
    // the throughput profiles must back off even when free RAM still looks
    // healthy. `fast` is deliberately exempt: it trades thrash risk for speed.
    if pressure == Pressure::Calm
        && profile != ResourceProfile::Fast
        && snapshot.swap_percent() >= 5
    {
        return Pressure::Elevated;
    }
    pressure
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(available: u64, total: u64) -> HostSnapshot {
        HostSnapshot {
            total_memory: total,
            available_memory: available,
            total_swap: 0,
            used_swap: 0,
        }
    }

    #[test]
    fn profiles_choose_distinct_ceilings() {
        let fast = TokenController::new(ResourceProfile::Fast, 16, None, None);
        let balanced = TokenController::new(ResourceProfile::Balanced, 16, None, None);
        let low = TokenController::new(ResourceProfile::LowResource, 16, None, None);
        assert_eq!(fast.cap(), 16);
        assert_eq!(balanced.cap(), 14);
        assert_eq!(low.cap(), 4);
        assert!(low.cap() <= balanced.cap());
        assert!(balanced.cap() <= fast.cap());
    }

    #[test]
    fn low_resource_profile_never_exceeds_four_slots() {
        let controller = TokenController::new(ResourceProfile::LowResource, 64, None, None);
        assert_eq!(controller.cap(), 4);
        let single = TokenController::new(ResourceProfile::LowResource, 1, None, None);
        assert_eq!(single.cap(), 1);
    }

    #[test]
    fn container_cpu_quota_caps_the_budget() {
        let controller = TokenController::new(ResourceProfile::Fast, 32, Some(3.0), None);
        assert_eq!(controller.cap(), 3);
        let fractional = TokenController::new(ResourceProfile::Fast, 32, Some(0.5), None);
        assert_eq!(fractional.cap(), 1);
    }

    #[test]
    fn explicit_jobs_override_the_profile_ceiling() {
        let controller = TokenController::new(ResourceProfile::LowResource, 16, None, Some(7));
        assert_eq!(controller.cap(), 7);
    }

    #[test]
    fn critical_pressure_halves_and_recovers_one_slot_at_a_time() {
        let mut controller = TokenController::new(ResourceProfile::Balanced, 16, None, None);
        assert_eq!(controller.current(), 14);
        let critical = controller.observe(Pressure::Critical);
        assert_eq!(critical.jobs, 7);
        assert_eq!(critical.withheld, 7);
        let critical_again = controller.observe(Pressure::Critical);
        assert_eq!(critical_again.jobs, 3);
        let elevated = controller.observe(Pressure::Elevated);
        assert_eq!(elevated.jobs, 2);
        let calm = controller.observe(Pressure::Calm);
        assert_eq!(calm.jobs, 3);
        assert_eq!(controller.observe(Pressure::Calm).jobs, 4);
    }

    #[test]
    fn budget_never_falls_below_one_slot() {
        let mut controller = TokenController::new(ResourceProfile::LowResource, 2, None, None);
        for _ in 0..10 {
            assert_eq!(controller.observe(Pressure::Critical).jobs, 1);
        }
    }

    #[test]
    fn classify_uses_profile_thresholds() {
        let five_percent = snapshot(5, 100);
        assert_eq!(
            classify(&five_percent, ResourceProfile::Fast, &CgroupLimits::none()),
            Pressure::Critical
        );
        let twenty_percent = snapshot(20, 100);
        assert_eq!(
            classify(
                &twenty_percent,
                ResourceProfile::Fast,
                &CgroupLimits::none()
            ),
            Pressure::Calm
        );
        assert_eq!(
            classify(
                &twenty_percent,
                ResourceProfile::Balanced,
                &CgroupLimits::none()
            ),
            Pressure::Elevated
        );
        assert_eq!(
            classify(
                &twenty_percent,
                ResourceProfile::LowResource,
                &CgroupLimits::none()
            ),
            Pressure::Elevated
        );
    }

    #[test]
    fn cgroup_limit_bounds_the_host_total() {
        let host = snapshot(4, 16);
        let cgroup = CgroupLimits {
            memory_max: Some(8),
            memory_current: Some(7_000_000),
            cpu_max: None,
        };
        assert_eq!(
            classify(&host, ResourceProfile::Balanced, &cgroup),
            Pressure::Critical
        );
        let unlimited = CgroupLimits {
            memory_max: Some(8),
            memory_current: Some(0),
            cpu_max: None,
        };
        assert_eq!(
            classify(&host, ResourceProfile::Balanced, &unlimited),
            Pressure::Calm
        );
    }

    #[test]
    fn swap_activity_raises_balanced_pressure() {
        let mut host = snapshot(50, 100);
        host.total_swap = 100;
        host.used_swap = 10;
        assert_eq!(
            classify(&host, ResourceProfile::Balanced, &CgroupLimits::none()),
            Pressure::Elevated
        );
        assert_eq!(
            classify(&host, ResourceProfile::Fast, &CgroupLimits::none()),
            Pressure::Calm
        );
        host.used_swap = 1;
        assert_eq!(
            classify(&host, ResourceProfile::Balanced, &CgroupLimits::none()),
            Pressure::Calm
        );
    }

    #[test]
    fn unknown_memory_is_treated_as_calm() {
        assert_eq!(
            classify(
                &HostSnapshot::default(),
                ResourceProfile::Balanced,
                &CgroupLimits::none()
            ),
            Pressure::Calm
        );
    }
}
