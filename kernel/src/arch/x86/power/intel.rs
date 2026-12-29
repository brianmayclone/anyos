//! Intel CPU frequency control backends.
//!
//! Handles Intel HWP and legacy PERF_CTL based P-state control.

#[path = "listed.rs"]
mod listed;

use super::{
    msr, policy::Level, set_active_control, set_driver_kind, set_frequency_limits, PowerProfile,
};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const MSR_PLATFORM_INFO: u32 = 0xCE;
const MSR_PERF_STATUS: u32 = 0x198;
const MSR_PERF_CTL: u32 = 0x199;

const MSR_MISC_ENABLE: u32 = 0x1A0;
const MSR_TURBO_RATIO_LIMIT: u32 = 0x1AD;

const MSR_PM_ENABLE: u32 = 0x770;
const MSR_HWP_CAPABILITIES: u32 = 0x771;
const MSR_HWP_REQUEST: u32 = 0x774;

const MSR_ENERGY_PERF_BIAS: u32 = 0x1B0;

const DRIVER_INTEL_HWP: u32 = 1;
const DRIVER_INTEL_LEGACY: u32 = 2;

static HWP_UNAVAILABLE: AtomicBool = AtomicBool::new(false);
/// A failed register stays unused, also after another init.
static LEGACY_UNAVAILABLE: AtomicBool = AtomicBool::new(false);
/// `SpeedStep` in one word, so that no processor sees half of a change. 0
/// while it is not in use.
static LEGACY: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
struct SpeedStep {
    /// Multipliers that the processor states: lowest, highest without turbo,
    /// and highest
    ratios: [u8; 3],
    /// Highest one that the firmware allows for now (_PPC), 0 without a limit
    limit: u8,
    /// Lowest bit of the multiplier in the control and status registers
    shift: u8,
}

impl SpeedStep {
    fn word(self) -> u64 {
        let [lowest, base, top] = self.ratios;
        u64::from_le_bytes([lowest, base, top, self.limit, self.shift, 1, 0, 0])
    }
    fn of(word: u64) -> Option<Self> {
        let [lowest, base, top, limit, shift, used, ..] = word.to_le_bytes();
        (used != 0).then_some(Self { ratios: [lowest, base, top], limit, shift })
    }
    fn now() -> Option<Self> {
        Self::of(LEGACY.load(Ordering::Acquire))
    }
    /// The highest multiplier for now. Never below the lowest one.
    fn highest(&self) -> u8 {
        let [lowest, _, top] = self.ratios;
        if self.limit == 0 { top } else { self.limit.clamp(lowest, top) }
    }
    /// The multiplier for a level; `own` is the turbo limit of this core, 0 if
    /// it states none. The cores of one computer can have different ones.
    fn ratio(&self, level: Level, own: u8) -> u8 {
        let [_, base, top] = self.ratios;
        let wanted = match level {
            Level::Top if own != 0 => own.clamp(base.min(top), top),
            _ => self.ratios[level as usize],
        };
        wanted.min(self.highest())
    }
    /// Within what processor and firmware allow. Not with a list of the
    /// firmware (shift 0), which may leave out values in between.
    fn may_set(&self, ratio: u8) -> bool {
        self.shift != 0 && (self.ratios[0]..=self.highest()).contains(&ratio)
    }
    /// With the limit from the control value of the fastest state that the
    /// firmware allows, 0 for all. Less than the lowest multiplier means that
    /// one. None if the firmware gave no answer (`u32::MAX`) or the value holds
    /// anything else.
    fn limited(self, control: u32) -> Option<Self> {
        let ratio = control >> self.shift;
        let limit = match control {
            0 => 0,
            _ if ratio << self.shift != control || ratio > 0xff => return None,
            _ => (ratio as u8).max(self.ratios[0]),
        };
        Some(Self { limit, ..self })
    }
}

/// Processors whose control register holds nothing but the multiplier in bits
/// 8 to 15, and which state their multipliers: the Core and Xeon models from
/// Sandy Bridge to Raptor Lake. Nehalem has it in other bits, and Atoms have
/// other layouts, some with a voltage. Models that are not listed keep the
/// clock of their firmware.
fn has_ratios(signature: u32) -> bool {
    let family = signature >> 8 & 15;
    let model = signature >> 4 & 15 | signature >> 12 & 0xf0;
    family == 6 && matches!(model,
        0x2A | 0x2D | 0x3A | 0x3E           // Sandy Bridge, Ivy Bridge
        | 0x3C | 0x3F | 0x45 | 0x46           // Haswell
        | 0x3D | 0x47 | 0x4F | 0x56           // Broadwell
        | 0x4E | 0x5E | 0x55 | 0x8E | 0x9E    // Skylake to Coffee Lake
        | 0xA5 | 0xA6 | 0x66 | 0x7E | 0xA7    // Comet, Cannon, Ice and Rocket Lake
        | 0x8C | 0x8D | 0x97 | 0x9A | 0xB7 | 0xBA | 0xBF)
}

/// From the platform information and the turbo limit (0 without turbo). None
/// if the statement is not plausible.
fn legacy_ratios(platform: u64, turbo: u64) -> Option<[u8; 3]> {
    let (base, lowest) = ((platform >> 8) as u8, (platform >> 40) as u8);
    // The bus clock is 100 or 133 MHz, so no real multiplier is this low.
    if base < 6 || lowest < 4 || lowest > base {
        return None;
    }
    Some([lowest, base, (turbo as u8).max(base)])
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
    SpeedStep::now().is_some()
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

fn legacy_unavailable() {
    LEGACY_UNAVAILABLE.store(true, Ordering::Relaxed);
    keep_clock();
}

/// The clock stays as the firmware left it.
fn keep_clock() {
    LEGACY.store(0, Ordering::Release);
    set_active_control(false);
    set_driver_kind(0);
    let mhz = (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32;
    set_frequency_limits(mhz, mhz);
}

/// SpeedStep, for processors that do not choose their clock themselves or have
/// that switched off.
fn read_legacy_ratios() -> Option<[u8; 3]> {
    if !speedstep_on(has_ratios) {
        return None;
    }
    unsafe {
        let turbo = if super::has_turbo() { msr::read(MSR_TURBO_RATIO_LIMIT)? } else { 0 };
        legacy_ratios(msr::read(MSR_PLATFORM_INFO)?, turbo)
    }
}

/// Is it one of these Intel processors, with SpeedStep switched on?
fn speedstep_on(known: fn(u32) -> bool) -> bool {
    let (signature, _, features, _) = crate::arch::x86::cpuid::cpuid(1, 0);
    !LEGACY_UNAVAILABLE.load(Ordering::Relaxed)
        && &crate::arch::x86::cpuid::vendor()[..12] == b"GenuineIntel"
        && known(signature)
        && features & 1 << 7 != 0
        // The firmware may have switched it off.
        && unsafe { msr::read(MSR_MISC_ENABLE) }.is_some_and(|value| value & 1 << 16 != 0)
}

/// For notebooks of the first Core i generation, once the interpreter for the firmware
/// runs. Until then, and if its list does not fit, the clock stays as it is.
pub(super) fn use_firmware_list() -> bool {
    extern "C" {
        fn anyos_speed_states(out: *mut [listed::Speed; 32], running: u32) -> u32;
    }
    if !speedstep_on(listed::needs_list) {
        return false;
    }
    let mut list = [listed::Speed::default(); 32];
    let count = unsafe { anyos_speed_states(&mut list, crate::arch::x86::smp::cpu_count() as u32) } as usize;
    let list = &list[..count.min(32)];
    let Some(platform) = (unsafe { msr::read(MSR_PLATFORM_INFO) }) else { return false };
    // The limit comes first, so that no processor starts above it.
    let new = listed::controls(platform, list)
        .and_then(|ratios| SpeedStep { ratios, limit: 0, shift: 0 }.limited(firmware_limit()));
    let Some(new) = new else {
        crate::serial_println!("[POWER] {} speeds from the firmware, not used", count);
        return false;
    };
    start_legacy(new, list[0].mhz, new.ratios[1] as u32 * 400 / 3);
    true
}

pub(super) fn init_legacy_pstate() {
    if speedstep_on(listed::needs_list) {
        return keep_clock();
    }
    let Some(ratios) = read_legacy_ratios() else { return legacy_unavailable() };
    start_legacy(SpeedStep { ratios, limit: 0, shift: 8 }, ratios[2] as u32 * 100, ratios[1] as u32 * 100);
}

fn start_legacy(new: SpeedStep, top_mhz: u32, base_mhz: u32) {
    let [lowest, base, top] = new.ratios;
    set_frequency_limits(top_mhz, base_mhz);
    LEGACY.store(new.word(), Ordering::Release);
    set_driver_kind(DRIVER_INTEL_LEGACY);
    set_active_control(true);
    crate::serial_verbose_println!("  SpeedStep: ratios {} to {}, turbo {}", lowest, base, top);
}

/// Control value of the fastest state that the firmware allows, 0 for all and
/// `u32::MAX` if it has a limit that cannot be read
fn firmware_limit() -> u32 {
    extern "C" {
        fn anyos_speed_limit() -> u32;
    }
    unsafe { anyos_speed_limit() }
}

/// Read which speeds the firmware allows for now, for example fewer with a weak
/// power adapter. Only on the thread that owns the ACPI interpreter. True if
/// that changed. Without an answer, the last limit stays.
pub(super) fn read_firmware_limit() -> bool {
    let Some(now) = SpeedStep::now() else { return false };
    let Some(new) = now.limited(firmware_limit()).filter(|new| new.limit != now.limit) else { return false };
    crate::serial_println!("[POWER] the firmware allows multipliers up to {} (0: all)", new.limit);
    // Not if the control ended meanwhile
    LEGACY
        .compare_exchange(now.word(), new.word(), Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
}

pub(super) fn apply_legacy_level(level: Level) -> bool {
    let Some(now) = SpeedStep::now() else { return false };
    let own = level == Level::Top && super::has_turbo() && now.shift != 0;
    let turbo = if own { unsafe { msr::read(MSR_TURBO_RATIO_LIMIT) } } else { None };
    write_ratio(now.ratio(level, turbo.unwrap_or(0) as u8), now.shift)
}

/// A ratio chosen by the administrator
pub(super) fn set_ratio(ratio: u8) -> bool {
    SpeedStep::now().is_some_and(|now| now.may_set(ratio) && write_ratio(ratio, now.shift))
}

fn write_ratio(ratio: u8, shift: u8) -> bool {
    let applied = unsafe { msr::write(MSR_PERF_CTL, (ratio as u64) << shift) };
    if !applied {
        legacy_unavailable();
    }
    applied
}

pub(super) fn current_legacy_frequency_mhz(base_mhz: u32) -> u32 {
    let Some(SpeedStep { shift, .. }) = SpeedStep::now() else { return base_mhz };
    let Some(status) = (unsafe { msr::read(MSR_PERF_STATUS) }) else {
        legacy_unavailable();
        return base_mhz;
    };
    match (status >> shift) as u32 & 0xFF {
        0 => base_mhz,
        ratio if shift == 0 => ratio * 400 / 3,
        ratio => ratio * 100,
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_ratios(ctx: &mut crate::kunit::TestContext) {
    for (signature, known, name) in [
        (0x000306A9, true, "Ivy Bridge"), (0x000506E3, true, "Skylake"), (0x000906EA, true, "Coffee Lake"),
        (0x00030678, false, "Bay Trail"), (0x000406C4, false, "Cherry Trail"), (0x000506C9, false, "Apollo Lake"),
        (0x0001067A, false, "Core 2"), (0x000106E5, false, "Nehalem"), (0x000206C2, false, "Westmere"),
        (0x00000F41, false, "Pentium 4"), (0x000F06F0, false, "unknown"),
    ] {
        ctx.expect_eq(has_ratios(signature), known, name);
    }
    // Ivy Bridge notebook: 1.2 to 2.6 GHz, turbo 3.3 GHz
    ctx.expect_eq(legacy_ratios(0x0C00_0000_1A00, 0x1F20_2121), Some([12, 26, 33]), "SpeedStep");
    ctx.expect_eq(legacy_ratios(0x0C00_0000_1A00, 0), Some([12, 26, 26]), "no turbo");
    ctx.expect_eq(legacy_ratios(0x0C00_0000_1A00, 20), Some([12, 26, 26]), "turbo below base");
    ctx.expect_eq(legacy_ratios(0, 0x21), None, "no statement");
    let free = SpeedStep { ratios: [12, 26, 33], limit: 0, shift: 8 };
    ctx.expect_eq([0, 20, 30, 33, 40].map(|own| free.ratio(Level::Top, own)), [33, 26, 30, 33, 33], "own turbo");
    ctx.expect_eq([11, 12, 20, 33, 34].map(|r| free.may_set(r)), [false, true, true, true, false], "by hand");
    let list = SpeedStep { ratios: [9, 20, 21], limit: 0, shift: 0 };
    ctx.expect_eq([9, 10, 20, 21].map(|r| list.may_set(r)), [false; 4], "by hand with a list");
    // The firmware allows less for now.
    let held = SpeedStep { limit: 18, ..free };
    ctx.expect_eq([Level::Top, Level::Base, Level::Low].map(|l| held.ratio(l, 30)), [18, 18, 12], "limited");
    ctx.expect_eq([18, 19].map(|r| held.may_set(r)), [true, false], "by hand, limited");
    ctx.expect_eq(SpeedStep { limit: 28, ..free }.ratio(Level::Top, 30), 28, "limited turbo");
    ctx.expect_eq(SpeedStep { limit: 5, ..free }.ratio(Level::Top, 0), 12, "limit below the lowest");
    let limit = |of: SpeedStep, control| of.limited(control).map(|new| new.limit);
    ctx.expect_eq([0, 0x1200, 0x0500].map(|c| limit(held, c)), [Some(0), Some(18), Some(12)], "from the firmware");
    ctx.expect_eq([0x1234, 0x1_0000, u32::MAX].map(|c| limit(held, c)), [None; 3], "no usable answer");
    ctx.expect_eq([20, 5, 0x1400, u32::MAX].map(|c| limit(list, c)), [Some(20), Some(9), None, None], "with a list");
    ctx.expect_eq([free, list, held].map(|s| SpeedStep::of(s.word())), [Some(free), Some(list), Some(held)], "one word");
    ctx.expect_eq(SpeedStep::of(0), None, "not in use");
    ctx.expect_eq(legacy_ratios(0x1A00, 0x21), None, "no lowest");
    ctx.expect_eq(legacy_ratios(0x1B00_0000_1A00, 0x21), None, "lowest above base");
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
