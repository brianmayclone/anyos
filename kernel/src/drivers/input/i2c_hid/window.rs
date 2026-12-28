//! Address for a controller that the firmware left without one.
//!
//! Sizes of other devices are unknown, since measuring them would disturb
//! them while they work. A page below the lowest address in use, or beyond the
//! alignment of the highest, cannot overlap any of them. The caller still checks that the controller answers.
const GIB: u64 = 1 << 30;
/// Client firmware opens the range for 64-bit registers here.
const HIGH: u64 = 256 * GIB;
const GAP: u64 = 1 << 20;

/// End of the addresses that every processor with these controllers reaches
const END: u64 = 512 * GIB;

/// `used`: start addresses of registers and bridge windows, and the last page
/// of each window. `low` and `high`: ends of the memory below and above 4 GiB
/// according to the host bridge.
///
/// Right above the last registers comes first. The firmware put those into a
/// range that it forwards. The range may begin exactly at the first registers,
/// so an address below them can lie outside.
pub fn candidates(used: impl Iterator<Item = u64> + Clone, low: u32, high: u64) -> [Option<u64>; 3] {
    let below = |from: u64, to: u64, open: u64| {
        let first = used.clone().filter(|a| (from..to).contains(a)).min().unwrap_or(open);
        first.checked_sub(GAP).map(|a| a & !(GAP - 1)).filter(|a| *a >= from)
    };
    let low = u64::from(low & 0xfff0_0000);
    let high = (high & 0x7f_fff0_0000).max(4 * GIB);
    // Registers are aligned to their size, and all others end before the last.
    let last = used.clone().filter(|a| (high..END).contains(a)).max();
    let above = last
        .map(|a| (a + (a & a.wrapping_neg())).next_multiple_of(GAP))
        .filter(|a| a + GAP <= END);
    [
        above,
        below(high, END, HIGH + GIB),
        if low >= GIB { below(low, 4 * GIB, 0) } else { None },
    ]
}
