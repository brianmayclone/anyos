//! AMD CPU frequency control backend.

use super::{
    msr, policy::Level, set_active_control, set_driver_kind, set_frequency_limits, PowerProfile,
};
use core::sync::atomic::{AtomicBool, Ordering};

/// Fastest state allowed now and slowest state there is
const MSR_AMD_PSTATE_LIMIT: u32 = 0xC001_0061;
const MSR_AMD_PSTATE_CTRL: u32 = 0xC001_0062;
const MSR_AMD_PSTATE_STATUS: u32 = 0xC001_0063;
const MSR_AMD_PSTATE_DEF_BASE: u32 = 0xC001_0064;

const MSR_CPPC_CAPABILITIES: u32 = 0xC001_02B0;
const MSR_CPPC_ENABLE: u32 = 0xC001_02B1;
const MSR_CPPC_REQUEST: u32 = 0xC001_02B3;

const DRIVER_AMD_PSTATE: u32 = 3;

/// The processor chooses its clock itself between two limits.
// Keep this capability stable for CPUs already applying a profile during fallback.
static CPPC: AtomicBool = AtomicBool::new(false);

pub(super) fn cppc() -> bool {
    CPPC.load(Ordering::Relaxed)
}

/// Value of the request register: maximum, minimum, no fixed level, and the
/// preference between speed (0) and energy (255). Cores of one computer
/// differ in their capabilities.
fn request(capabilities: u64, profile: PowerProfile, on_battery: bool) -> u64 {
    let level = |at: u32| capabilities >> at & 0xff;
    let highest = match level(24) {
        0 => 0xff,
        known => known,
    };
    let lowest = level(0).min(highest);
    let nominal = level(16).clamp(lowest, highest);
    // Below this level a slower clock no longer saves energy.
    let efficient = level(8).clamp(lowest, highest);
    let (min, max) = match profile {
        PowerProfile::PowerSaver => (lowest, nominal),
        PowerProfile::Balanced => (efficient, highest),
        PowerProfile::Performance => (nominal, highest),
    };
    // Without stated levels the processor must not be held at zero.
    let max = if max == 0 { highest } else { max };
    max | min << 8 | super::preference(profile, on_battery) << 24
}

fn has_cppc() -> bool {
    use crate::arch::x86::cpuid::cpuid;
    cpuid(0x8000_0000, 0).0 >= 0x8000_0008 && cpuid(0x8000_0008, 0).1 & 1 << 27 != 0
}

fn cppc_levels() -> Option<u64> {
    let levels = unsafe { msr::read(MSR_CPPC_CAPABILITIES)? };
    let highest = levels >> 24 & 0xff;
    (highest != 0 && (levels & 0xff) <= highest).then_some(levels)
}

// A second early init after ACPI timer calibration must not retry a failed MSR.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

fn passive() {
    set_active_control(false);
    set_driver_kind(0);
    let mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
    set_frequency_limits(mhz, mhz);
}

fn unavailable() {
    UNAVAILABLE.store(true, Ordering::Relaxed);
    passive();
}

pub(super) fn init_pstates() {
    if UNAVAILABLE.load(Ordering::Relaxed) {
        return passive();
    }
    let Some(pstate0) = (unsafe { msr::read(MSR_AMD_PSTATE_DEF_BASE) }) else {
        crate::serial_verbose_println!("  AMD: P-state register unavailable, using TSC reference");
        return unavailable();
    };
    if pstate0 & (1 << 63) == 0 {
        return passive();
    }
    if has_cppc() {
        let Some(levels) = cppc_levels() else {
            return unavailable();
        };
        CPPC.store(true, Ordering::Relaxed);
        crate::serial_verbose_println!("  AMD: the processor selects its clock, levels {:#010x}", levels);
    }
    let freq = match pstate_frequency_mhz(pstate0) {
        0 => (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32,
        known => known,
    };
    set_frequency_limits(freq, freq);
    set_driver_kind(DRIVER_AMD_PSTATE);
    set_active_control(true);
    crate::serial_verbose_println!("  AMD P-state 0: {}MHz", freq);
}

pub(super) fn apply_profile(profile: PowerProfile, on_battery: bool) -> bool {
    if !super::has_active_control() || UNAVAILABLE.load(Ordering::Relaxed) {
        return false;
    }
    let applied = apply(profile, on_battery).is_some();
    if !applied {
        unavailable();
    }
    applied
}

/// Number of the state for a speed. State 0 is the fastest and permits the
/// boost. The processor itself holds back while it only allows slower ones,
/// so a short limit must not become a lasting request. None if the statement
/// is not plausible.
fn state(limits: u64, level: Level) -> Option<u32> {
    let (fastest, slowest) = (limits as u32 & 7, limits as u32 >> 4 & 7);
    if fastest > slowest {
        return None;
    }
    Some(match level {
        // Of only two states, the slower one is for rest.
        Level::Base if slowest >= 2 => 1,
        Level::Top | Level::Base => 0,
        Level::Low => slowest,
    })
}

/// Processors without CPPC keep the state they are given.
pub(super) fn apply_level(level: Level) -> bool {
    if !super::has_active_control() || UNAVAILABLE.load(Ordering::Relaxed) {
        return false;
    }
    // Older families count their boost states in the definitions as well.
    let signature = crate::arch::x86::cpuid::cpuid(1, 0).0;
    let zen = crate::drivers::thermal::amd_family(signature) >= 0x17;
    let level = if zen { level } else { Level::Top };
    let applied = unsafe { msr::read(MSR_AMD_PSTATE_LIMIT) }
        .and_then(|limits| state(limits, level))
        .is_some_and(write_state);
    if !applied {
        unavailable();
    }
    applied
}

/// A state chosen by the administrator, up to the slowest one. A wrong wish is
/// refused; only a register that does not answer ends the control.
pub(super) fn set_state(number: u8) -> bool {
    if !super::has_active_control() || cppc() || UNAVAILABLE.load(Ordering::Relaxed) {
        return false;
    }
    let number = number as u32;
    let known = unsafe {
        msr::read(MSR_AMD_PSTATE_LIMIT).and_then(|limits| match state(limits, Level::Low) {
            Some(slowest) if number <= slowest => msr::read(MSR_AMD_PSTATE_DEF_BASE + number),
            _ => Some(0),
        })
    };
    let Some(definition) = known else {
        unavailable();
        return false;
    };
    if definition & 1 << 63 == 0 {
        return false;
    }
    let applied = write_state(number);
    if !applied {
        unavailable();
    }
    applied
}

/// Only a state that the processor defines
fn write_state(number: u32) -> bool {
    unsafe {
        msr::read(MSR_AMD_PSTATE_DEF_BASE + number).is_some_and(|s| s & 1 << 63 != 0)
            && msr::write(MSR_AMD_PSTATE_CTRL, number as u64)
    }
}

fn apply(profile: PowerProfile, on_battery: bool) -> Option<()> {
    if !has_cppc() {
        return None;
    }
    let levels = cppc_levels()?;
    let ok = unsafe {
        msr::write(MSR_CPPC_ENABLE, 1)
            && msr::write(MSR_CPPC_REQUEST, request(levels, profile, on_battery))
    };
    ok.then_some(())
}

pub(super) fn current_frequency_mhz(base_mhz: u32) -> u32 {
    if !super::has_active_control() || UNAVAILABLE.load(Ordering::Relaxed) {
        return base_mhz;
    }
    let state = unsafe {
        msr::read(MSR_AMD_PSTATE_STATUS)
            .and_then(|status| msr::read(MSR_AMD_PSTATE_DEF_BASE + (status & 7) as u32))
    };
    let Some(def) = state else {
        unavailable();
        return super::max_frequency_mhz();
    };
    match pstate_frequency_mhz(def) {
        known if known != 0 && def & (1 << 63) != 0 => known,
        _ => base_mhz,
    }
}

fn pstate_frequency_mhz(pstate: u64) -> u32 {
    let signature = crate::arch::x86::cpuid::cpuid(1, 0).0;
    frequency_mhz(crate::drivers::thermal::amd_family(signature), pstate)
}

/// The fields changed their meaning with the processor families.
pub(crate) fn frequency_mhz(family: u32, pstate: u64) -> u32 {
    let field = |at: u32, bits: u32| (pstate >> at) as u32 & ((1 << bits) - 1);
    match family {
        0x1a.. => field(0, 12) * 5,
        0x17.. => (200 * field(0, 8)).checked_div(field(8, 6)).unwrap_or(0),
        0x15 | 0x16 => 100 * (field(0, 6) + 0x10) >> field(6, 3),
        _ => 0,
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_request(ctx: &mut crate::kunit::TestContext) {
    // Highest 236, nominal 124, efficient 40, lowest 18
    let levels = 0xec7c_2812;
    ctx.expect_eq(request(levels, PowerProfile::PowerSaver, false), 0xc000_127c, "saving");
    ctx.expect_eq(request(levels, PowerProfile::Balanced, false), 0x8000_28ec, "balanced");
    ctx.expect_eq(request(levels, PowerProfile::Balanced, true), 0xc000_28ec, "balanced on battery");
    ctx.expect_eq(request(levels, PowerProfile::Performance, false), 0x7cec, "fast");
    ctx.expect_eq(request(0, PowerProfile::Balanced, false), 0x8000_00ff, "no levels");
    ctx.expect_eq(request(0, PowerProfile::PowerSaver, false), 0xc000_00ff, "no levels, saving");
    // Three states, the first one allowed, then not allowed for the moment
    ctx.expect_eq([Level::Top, Level::Base, Level::Low].map(|l| state(0x20, l)), [Some(0), Some(1), Some(2)], "states");
    ctx.expect_eq([Level::Top, Level::Base, Level::Low].map(|l| state(0x21, l)), [Some(0), Some(1), Some(2)], "limited"); // still the usual ones
    ctx.expect_eq([Level::Top, Level::Base, Level::Low].map(|l| state(0x10, l)), [Some(0), Some(0), Some(1)], "two states");
    ctx.expect_eq(state(0, Level::Low), Some(0), "one state");
    ctx.expect_eq(state(0x12, Level::Top), None, "contradiction");
    ctx.expect_eq(request(0xec10_2812, PowerProfile::PowerSaver, false),
        0xc000_1212, "lowest level above nominal");
}

#[cfg(feature = "kunit")]
pub(crate) fn test_frequency(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_eq(frequency_mhz(0x1a, 860), 4300, "family 1Ah");
    ctx.expect_eq(frequency_mhz(0x19, 0x0888), 3400, "family 19h");
    ctx.expect_eq(frequency_mhz(0x17, 0x0a90), 2880, "family 17h with a divisor");
    ctx.expect_eq(frequency_mhz(0x17, 0x0088), 0, "switched off");
    ctx.expect_eq(frequency_mhz(0x15, 0x0018), 4000, "family 15h");
}
