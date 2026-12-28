//! AMD CPU frequency control backend.

use super::{
    rdmsr, set_active_control, set_driver_kind, set_frequency_limits, wrmsr, PowerProfile,
};
use core::sync::atomic::{AtomicBool, Ordering};

const MSR_AMD_PSTATE_CTRL: u32 = 0xC001_0062;
const MSR_AMD_PSTATE_STATUS: u32 = 0xC001_0063;
const MSR_AMD_PSTATE_DEF_BASE: u32 = 0xC001_0064;

const MSR_CPPC_CAPABILITIES: u32 = 0xC001_02B0;
const MSR_CPPC_ENABLE: u32 = 0xC001_02B1;
const MSR_CPPC_REQUEST: u32 = 0xC001_02B3;

const DRIVER_AMD_PSTATE: u32 = 3;

/// The processor chooses its clock itself between two limits.
static CPPC: AtomicBool = AtomicBool::new(false);

/// Value of the request register: maximum, minimum, no fixed level, and the
/// preference between speed (0) and energy (255). Cores of one computer
/// differ in their capabilities.
fn request(capabilities: u64, profile: PowerProfile, on_battery: bool) -> u64 {
    let level = |at: u32| capabilities >> at & 0xff;
    let highest = match level(24) {
        0 => 0xff,
        known => known,
    };
    let nominal = level(16).min(highest);
    // Below this level a slower clock no longer saves energy.
    let efficient = level(8).min(highest);
    let (min, max) = match profile {
        PowerProfile::PowerSaver => (level(0).min(highest), nominal),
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

pub(super) fn init_pstates(hypervisor: bool) {
    unsafe {
        if hypervisor {
            let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
            set_frequency_limits(tsc_mhz, tsc_mhz);
            crate::serial_verbose_println!("  AMD: hypervisor detected, using TSC={}MHz", tsc_mhz);
            return;
        }

        let pstate0 = rdmsr(MSR_AMD_PSTATE_DEF_BASE);
        if pstate0 & (1 << 63) != 0 {
            let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
            let freq = match pstate_frequency_mhz(pstate0) {
                0 => tsc_mhz,
                known => known,
            };
            set_frequency_limits(freq, freq);
            set_active_control(true);
            set_driver_kind(DRIVER_AMD_PSTATE);
            crate::serial_verbose_println!("  AMD P-state 0: {}MHz", freq);
            if has_cppc() {
                CPPC.store(true, Ordering::Relaxed);
                crate::serial_verbose_println!(
                    "  AMD: the processor selects its clock, levels {:#010x}",
                    rdmsr(MSR_CPPC_CAPABILITIES)
                );
            }
        } else {
            let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
            set_frequency_limits(tsc_mhz, tsc_mhz);
            crate::serial_verbose_println!("  AMD: using TSC={}MHz (no P-state info)", tsc_mhz);
        }
    }
}

pub(super) fn apply_profile(profile: PowerProfile, on_battery: bool, hypervisor: bool, active_control: bool) -> bool {
    if hypervisor || !active_control {
        return false;
    }
    if CPPC.load(Ordering::Relaxed) {
        unsafe {
            wrmsr(MSR_CPPC_ENABLE, 1);
            wrmsr(MSR_CPPC_REQUEST, request(rdmsr(MSR_CPPC_CAPABILITIES), profile, on_battery));
        }
        return true;
    }
    // A fixed lower state also switches the boost off. Nothing here raises
    // the state under load, so only saving energy may choose one.
    let preferred = match profile {
        PowerProfile::Performance | PowerProfile::Balanced => 0u32,
        PowerProfile::PowerSaver => 2u32,
    };

    unsafe {
        for offset in 0..=preferred {
            let idx = preferred - offset;
            let pstate = rdmsr(MSR_AMD_PSTATE_DEF_BASE + idx);
            if pstate & (1 << 63) != 0 {
                wrmsr(MSR_AMD_PSTATE_CTRL, idx as u64);
                return true;
            }
        }
    }
    false
}

pub(super) fn current_frequency_mhz(base_mhz: u32, hypervisor: bool) -> u32 {
    unsafe {
        if hypervisor {
            return base_mhz;
        }
        let status = rdmsr(MSR_AMD_PSTATE_STATUS);
        let cur_pstate = (status & 0x7) as u32;
        let pstate_def = rdmsr(MSR_AMD_PSTATE_DEF_BASE + cur_pstate);
        match pstate_frequency_mhz(pstate_def) {
            known if known != 0 && pstate_def & (1 << 63) != 0 => known,
            _ => base_mhz,
        }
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
}

#[cfg(feature = "kunit")]
pub(crate) fn test_frequency(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_eq(frequency_mhz(0x1a, 860), 4300, "family 1Ah");
    ctx.expect_eq(frequency_mhz(0x19, 0x0888), 3400, "family 19h");
    ctx.expect_eq(frequency_mhz(0x17, 0x0a90), 2880, "family 17h with a divisor");
    ctx.expect_eq(frequency_mhz(0x17, 0x0088), 0, "switched off");
    ctx.expect_eq(frequency_mhz(0x15, 0x0018), 4000, "family 15h");
}
