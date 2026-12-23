//! AMD CPU frequency control backend.

use super::{
    rdmsr, set_active_control, set_driver_kind, set_frequency_limits, wrmsr, PowerProfile,
};

const MSR_AMD_PSTATE_CTRL: u32 = 0xC001_0062;
const MSR_AMD_PSTATE_STATUS: u32 = 0xC001_0063;
const MSR_AMD_PSTATE_DEF_BASE: u32 = 0xC001_0064;

const DRIVER_AMD_PSTATE: u32 = 3;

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
        } else {
            let tsc_mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
            set_frequency_limits(tsc_mhz, tsc_mhz);
            crate::serial_verbose_println!("  AMD: using TSC={}MHz (no P-state info)", tsc_mhz);
        }
    }
}

pub(super) fn apply_profile(profile: PowerProfile, hypervisor: bool, active_control: bool) -> bool {
    if hypervisor || !active_control {
        return false;
    }
    let preferred = match profile {
        PowerProfile::Performance => 0u32,
        PowerProfile::Balanced => 1u32,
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
pub(crate) fn test_frequency(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_eq(frequency_mhz(0x1a, 860), 4300, "family 1Ah");
    ctx.expect_eq(frequency_mhz(0x19, 0x0888), 3400, "family 19h");
    ctx.expect_eq(frequency_mhz(0x17, 0x0a90), 2880, "family 17h with a divisor");
    ctx.expect_eq(frequency_mhz(0x17, 0x0088), 0, "switched off");
    ctx.expect_eq(frequency_mhz(0x15, 0x0018), 4000, "family 15h");
}
