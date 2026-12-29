//! Speeds from the firmware's list (_PSS) for the first Core i generation.
//! Without kernel dependencies, so `tests/power/listed.rs` runs it on the host.

/// Nehalem and Westmere. Their control register holds the multiplier in other
/// bits than that of later models, so the list of the firmware decides.
pub(crate) fn needs_list(signature: u32) -> bool {
    let model = signature >> 4 & 15 | signature >> 12 & 0xf0;
    signature >> 8 & 15 == 6 && matches!(model, 0x1A | 0x1E | 0x1F | 0x25 | 0x2C | 0x2E | 0x2F)
}

/// One state of the list
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Speed {
    pub mhz: u32,
    pub control: u32,
}

/// Lowest, base and highest value for the control register. The list must fit
/// what the processor states about itself (`platform`), or it is not used.
pub(crate) fn controls(platform: u64, list: &[Speed]) -> Option<[u8; 3]> {
    let (base, lowest) = (platform >> 8 & 0xff, platform >> 40 & 0xff);
    let (first, last) = (list.first()?, list.last()?);
    // The multiplier alone: no voltage or other field above it
    let plain = list.iter().all(|s| s.control <= 0xff);
    let falling = list.windows(2).all(|w| w[0].control > w[1].control && w[0].mhz > w[1].mhz);
    let known = list.iter().find(|s| s.control as u64 == base)?;
    // Bus clock 133 1/3 MHz, two percent for rounding
    let expected = base as u32 * 400 / 3;
    let clock = known.mhz.abs_diff(expected) * 50 <= expected;
    // One step above the base clock stands for the whole turbo.
    let top = first.control as u64;
    let plausible = lowest >= 4 && lowest <= last.control as u64 && base >= 6 && top <= base + 1;
    (plain && falling && clock && plausible)
        .then_some([last.control as u8, base as u8, first.control as u8])
}
