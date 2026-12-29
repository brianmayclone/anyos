//! Intel CPU frequency control backends.
//!
//! Handles Intel HWP and legacy PERF_CTL based P-state control.

use super::{
    msr, rdmsr, set_active_control, set_driver_kind, set_frequency_limits, wrmsr, PowerProfile,
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MSR_PLATFORM_INFO: u32 = 0xCE;
const MSR_PERF_STATUS: u32 = 0x198;
const MSR_PERF_CTL: u32 = 0x199;

const MSR_TURBO_RATIO_LIMIT: u32 = 0x1AD;

const MSR_PM_ENABLE: u32 = 0x770;
const MSR_HWP_CAPABILITIES: u32 = 0x771;
const MSR_HWP_REQUEST: u32 = 0x774;

const MSR_ENERGY_PERF_BIAS: u32 = 0x1B0;

const DRIVER_INTEL_HWP: u32 = 1;
const DRIVER_INTEL_LEGACY: u32 = 2;

static HWP_UNAVAILABLE: AtomicBool = AtomicBool::new(false);
static LEGACY_PSTATE_OK: AtomicBool = AtomicBool::new(false);
/// Highest multiplier, with turbo where the processor states it
static LEGACY_TOP_RATIO: AtomicU32 = AtomicU32::new(0);

/// Which of the multiplier registers exist: (base, turbo). Reading a missing
/// one is a fatal exception.
fn ratio_registers(signature: u32) -> (bool, bool) {
    let family = signature >> 8 & 15;
    let model = signature >> 4 & 15 | signature >> 12 & 0xf0;
    if family != 6 || model < 0x1A {
        return (false, false);
    }
    match model {
        // The first Atoms and the last Core 2
        0x1C | 0x1D | 0x26 | 0x27 | 0x35 | 0x36 => (false, false),
        // Later Atoms, Xeon Phi and large servers have a different layout.
        0x2E | 0x2F | 0x37 | 0x4A | 0x4C | 0x4D | 0x57 | 0x5A | 0x75 | 0x85 => (true, false),
        _ => (true, true),
    }
}

/// A fixed multiplier. Nothing raises it under load, so only saving energy
/// may choose one below the highest.
fn legacy_ratio(base: u32, top: u32, profile: PowerProfile) -> u32 {
    match profile {
        PowerProfile::PowerSaver => (base / 2).max(1),
        PowerProfile::Balanced | PowerProfile::Performance => top.max(base),
    }
}

/// Performance levels of the current processor. Cores of one computer differ.
#[derive(Clone, Copy)]
struct Levels {
    highest: u64,
    guaranteed: u64,
    efficient: u64,
    lowest: u64,
}
impl Levels {
    fn new(caps: u64) -> Self {
        let level = |at: u32| caps >> at & 0xff;
        let highest = level(0).max(1);
        let lowest = level(24).clamp(1, highest);
        Self {
            highest,
            guaranteed: level(8).clamp(lowest, highest),
            efficient: level(16).clamp(lowest, highest),
            lowest,
        }
    }
    /// Value of the request register: minimum, maximum and the preference
    /// between speed (0) and energy (255)
    fn request(&self, profile: PowerProfile, on_battery: bool) -> u64 {
        let (min, max) = match profile {
            PowerProfile::PowerSaver => (self.lowest, self.guaranteed.max(self.efficient)),
            PowerProfile::Balanced => (self.lowest, self.highest),
            PowerProfile::Performance => (self.efficient, self.highest),
        };
        min | max << 8 | super::preference(profile, on_battery) << 24
    }
}

/// The first processors with this control (Broadwell) have no field for the
/// preference in the request. They may take it in a register of its own, from
/// 0 (speed) to 15 (energy).
fn supported(request: u64, features: u32, more: u32) -> (u64, Option<u64>) {
    if features & 1 << 10 != 0 {
        return (request, None);
    }
    (request & 0x00ff_ffff, (more & 1 << 3 != 0).then_some(request >> 28 & 15))
}

pub(super) fn legacy_available() -> bool {
    LEGACY_PSTATE_OK.load(Ordering::Relaxed)
}

// A failed access must stay disabled across profile changes and early re-init.
fn hwp_unavailable() {
    HWP_UNAVAILABLE.store(true, Ordering::Relaxed);
    set_active_control(false);
    set_driver_kind(0);
    let mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
    set_frequency_limits(mhz, mhz);
}

fn hwp_levels() -> Option<(Levels, u32, u32)> {
    use crate::arch::x86::cpuid::cpuid;
    if HWP_UNAVAILABLE.load(Ordering::Relaxed) || cpuid(0, 0).0 < 6 {
        return None;
    }
    let (features, _, more, _) = cpuid(6, 0);
    if features & (1 << 7) == 0 || !unsafe { msr::write(MSR_PM_ENABLE, 1) } {
        return None;
    }
    let caps = unsafe { msr::read(MSR_HWP_CAPABILITIES)? };
    let highest = caps & 0xff;
    if highest == 0 || (caps >> 24 & 0xff) > highest {
        return None;
    }
    Some((Levels::new(caps), features, more))
}

pub(super) fn init_hwp(hypervisor: bool) {
    if hypervisor {
        return;
    }
    let Some((levels, _, _)) = hwp_levels() else { return hwp_unavailable() };
    let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
    set_frequency_limits(levels.highest as u32 * 100, tsc_mhz);
    set_driver_kind(DRIVER_INTEL_HWP);
    set_active_control(true);
    crate::serial_verbose_println!(
        "  HWP: lowest={} efficient={} guaranteed={} highest={}",
        levels.lowest, levels.efficient, levels.guaranteed, levels.highest
    );
}

pub(super) fn apply_hwp_profile(profile: PowerProfile, on_battery: bool) -> bool {
    let Some((levels, features, more)) = hwp_levels() else {
        hwp_unavailable();
        return false;
    };
    let (request, bias) = supported(levels.request(profile, on_battery), features, more);
    let applied = unsafe {
        msr::write(MSR_HWP_REQUEST, request)
            && bias.is_none_or(|value| msr::write(MSR_ENERGY_PERF_BIAS, value))
    };
    if !applied {
        hwp_unavailable();
    }
    applied
}

pub(super) fn init_legacy_pstate(hypervisor: bool) {
    unsafe {
        let (base, turbo) = ratio_registers(crate::arch::x86::cpuid::cpuid(1, 0).0);
        let platform_info = if base { rdmsr(MSR_PLATFORM_INFO) } else { 0 };
        let max_ratio = ((platform_info >> 8) & 0xFF) as u32;
        let top_ratio = if turbo && super::has_turbo() {
            (rdmsr(MSR_TURBO_RATIO_LIMIT) as u32 & 0xFF).max(max_ratio)
        } else {
            max_ratio
        };

        if max_ratio > 0 {
            LEGACY_TOP_RATIO.store(top_ratio, Ordering::Relaxed);
            set_frequency_limits(top_ratio * 100, max_ratio * 100);
            LEGACY_PSTATE_OK.store(true, Ordering::Relaxed);
            set_active_control(true);
            if !hypervisor {
                set_driver_kind(DRIVER_INTEL_LEGACY);
            }

            crate::serial_verbose_println!(
                "  Legacy P-state: ratio={} turbo={}",
                max_ratio,
                top_ratio
            );
        } else {
            let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
            set_frequency_limits(tsc_mhz, tsc_mhz);
            crate::serial_verbose_println!(
                "  Legacy P-state: using TSC={}MHz (no PLATFORM_INFO)",
                tsc_mhz
            );
        }
    }
}

pub(super) fn apply_legacy_profile(profile: PowerProfile, base_mhz: u32) {
    if !LEGACY_PSTATE_OK.load(Ordering::Relaxed) {
        return;
    }
    let ratio = legacy_ratio(base_mhz / 100, LEGACY_TOP_RATIO.load(Ordering::Relaxed), profile);
    unsafe {
        wrmsr(MSR_PERF_CTL, (ratio as u64) << 8);
    }
}

pub(super) fn current_legacy_frequency_mhz(base_mhz: u32) -> u32 {
    if LEGACY_PSTATE_OK.load(Ordering::Relaxed) {
        let status = unsafe { rdmsr(MSR_PERF_STATUS) };
        let ratio = ((status >> 8) & 0xFF) as u32;
        if ratio > 0 {
            return ratio * 100;
        }
    }
    base_mhz
}

#[cfg(feature = "kunit")]
pub(crate) fn test_ratios(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_eq(ratio_registers(0x000306A9), (true, true), "Ivy Bridge");
    ctx.expect_eq(ratio_registers(0x000506E3), (true, true), "Skylake");
    ctx.expect_eq(ratio_registers(0x00030678), (true, false), "Bay Trail");
    ctx.expect_eq(ratio_registers(0x0001067A), (false, false), "Core 2");
    ctx.expect_eq(ratio_registers(0x00000F41), (false, false), "Pentium 4");
    ctx.expect_eq(legacy_ratio(34, 39, PowerProfile::PowerSaver), 17, "saving");
    ctx.expect_eq(legacy_ratio(34, 39, PowerProfile::Balanced), 39, "balanced");
    ctx.expect_eq(legacy_ratio(34, 0, PowerProfile::Performance), 34, "no turbo");
}

#[cfg(feature = "kunit")]
pub(crate) fn test_levels(ctx: &mut crate::kunit::TestContext) {
    // Lowest 4, efficient 11, guaranteed 23, highest 49
    let levels = Levels::new(0x040b_1731);
    ctx.expect_eq(levels.request(PowerProfile::PowerSaver, false), 0xc000_1704, "saving");
    ctx.expect_eq(levels.request(PowerProfile::Balanced, false), 0x8000_3104, "balanced");
    ctx.expect_eq(levels.request(PowerProfile::Balanced, true), 0xc000_3104, "balanced on battery");
    ctx.expect_eq(levels.request(PowerProfile::Performance, true), 0x310b, "fast on battery");
    ctx.expect_eq(levels.request(PowerProfile::Performance, false), 0x310b, "fast");
    ctx.expect_eq(supported(0xc000_3104, 1 << 10, 1 << 3), (0xc000_3104, None), "preference in the request");
    ctx.expect_eq(supported(0xc000_3104, 0, 1 << 3), (0x3104, Some(12)), "register of its own");
    ctx.expect_eq(supported(0xc000_3104, 0, 0), (0x3104, None), "no preference");
    ctx.expect_eq(Levels::new(0).request(PowerProfile::Balanced, false), 0x8000_0101, "no levels");
    ctx.expect_eq(Levels::new(0x04ff_0031).request(PowerProfile::Performance, false),
        0x3131, "efficient level above maximum");
}
