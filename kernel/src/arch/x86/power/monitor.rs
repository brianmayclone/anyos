// SPDX-License-Identifier: MIT
//! Only the CPU monitor samples sensors. The scheduler consumes one atomic
//! snapshot and only needs to apply changes in the requested policy.
use super::{amd, policy, PowerProfile, MAX_CPUS};
use core::sync::atomic::{AtomicU64, Ordering::*};
use crate::{arch::x86::acpi_pm, task::scheduler};

// Source, load band, thermal limit, busiest CPU percent and signed temperature.
static INPUT: AtomicU64 = AtomicU64::new((1 << 63) | (255 << 8));
const SETTINGS: u64 = 0x1f;

pub(crate) struct Monitor {
    policy: policy::Policy,
    prev: [(u32, u32); MAX_CPUS],
    temp: Option<i32>,
    rounds: u8,
    desktop: bool,
}

impl Monitor {
    pub(crate) fn new() -> Self {
        let desktop = acpi_pm::get_fadt().is_some_and(|table| policy::desktop(table.preferred_pm_profile));
        Self { policy: policy::Policy::new(), prev: core::array::from_fn(ticks), temp: None, rounds: 0, desktop }
    }

    pub(crate) fn sample(&mut self, interval: u32) {
        let mut load = None;
        for (cpu, old) in self.prev.iter_mut().take(crate::arch::hal::cpu_count()).enumerate() {
            let now = ticks(cpu);
            load = load.max(policy::usage(*old, now, interval));
            *old = now;
        }
        if self.rounds == 0 {
            self.temp = if adaptive() {
                crate::drivers::thermal::read_cpu_temp()
            } else {
                None
            };
        }
        self.rounds = (self.rounds + 1) % 10;
        let supply = acpi_pm::power_sources()
            .or_else(|| acpi_pm::no_supply().then_some([0, 0, u32::MAX, u32::MAX, u32::MAX]));
        let source = policy::source(INPUT.load(Relaxed) as u32 & 3, supply, self.desktop);
        self.policy.update(load, self.temp);
        let value = source as u64 | (self.policy.band as u64) << 2
            | (self.policy.hot as u64) << 4 | (load.unwrap_or(255) as u64) << 8
            | (self.temp.unwrap_or(i32::MIN) as u64) << 32;
        let old = INPUT.swap(value, AcqRel);
        if adaptive() && old & SETTINGS != value & SETTINGS {
            super::PROFILE_GENERATION.fetch_add(1, Release);
        }
    }
}

fn ticks(cpu: usize) -> (u32, u32) {
    (scheduler::per_cpu_total_ticks(cpu), scheduler::per_cpu_idle_ticks(cpu))
}

fn adaptive() -> bool {
    super::has_active_control() && !super::has_hypervisor()
        && matches!(super::driver_kind(), 1..=3)
}

fn state(input: u64) -> (policy::Policy, u32) {
    let mut policy = policy::Policy::new();
    policy.band = (input as u32 >> 2) & 3;
    policy.hot = input & 16 != 0;
    (policy, input as u32 & 3)
}

fn decision(profile: PowerProfile, input: u64) -> (PowerProfile, bool) {
    let (policy, source) = state(input);
    (policy.effective(profile, source), source == 2)
}

pub(super) fn level(profile: PowerProfile) -> policy::Level {
    let (policy, source) = state(INPUT.load(Acquire));
    policy.level(profile, source)
}

pub(super) fn request(profile: PowerProfile) -> (PowerProfile, bool) {
    if adaptive() { decision(profile, INPUT.load(Acquire)) } else { (profile, false) }
}

pub(super) fn on_battery() -> bool {
    INPUT.load(Acquire) & 3 == 2
}

pub(crate) fn status() -> [u32; 10] {
    let input = INPUT.load(Acquire);
    let load = (input >> 8) as u8;
    let profile = PowerProfile::from_u32(super::active_profile()).unwrap_or(PowerProfile::Balanced);
    let driver = super::driver_kind();
    // A failed register access can switch the backend to passive. Use the
    // same driver for the request encoding, limit flag and driver label.
    let hypervisor = super::has_hypervisor();
    let cppc = amd::cppc();
    let aperf = super::has_aperf();
    let active = super::has_active_control() && !hypervisor && matches!(driver, 1..=3);
    // A fallback stops sampling before the next refresh clears the cached input.
    let temperature = if active { (input >> 32) as u32 } else { i32::MIN as u32 };
    let fixed = driver == 2 || (driver == 3 && !cppc);
    let (policy, source) = state(input);
    let requested = match (active, fixed) {
        (false, _) => u32::MAX,
        (_, true) => policy.level(profile, source) as u32,
        _ => decision(profile, input).0 as u32,
    };
    // Control can stop before the backend clears its driver number.
    // The hypervisor is a passive backend with its own public label.
    let reported_driver = match driver {
        1..=3 if !active => 0,
        3 if cppc => 5,
        _ => driver,
    };
    let capabilities = super::has_hwp() as u32 | (cppc as u32) << 1
        | (aperf as u32) << 2 | (hypervisor as u32) << 3;
    [
        profile as u32, reported_driver,
        requested, input as u32 & 3, if load > 100 { u32::MAX } else { load as u32 },
        temperature, (active && policy.limited(profile, source, fixed)) as u32, (input as u32 >> 2) & 3,
        if aperf { super::CPU0_INTERVAL_MHZ.load(Relaxed) } else { 0 },
        capabilities,
    ]
}
