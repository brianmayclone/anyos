//! Address for a controller that the firmware left without one.
//!
//! Sizes of other devices are unknown, since measuring them would disturb
//! them while they work. A page below the lowest address in use cannot
//! overlap any of them. The caller still checks that the controller answers.
const GIB: u64 = 1 << 30;
/// Client firmware opens the range for 64-bit registers here.
const HIGH: u64 = 256 * GIB;
const GAP: u64 = 1 << 20;

/// `used`: start addresses of registers and bridge windows. `low` and `high`:
/// ends of the memory below and above 4 GiB according to the host bridge.
pub fn candidates(used: impl Iterator<Item = u64> + Clone, low: u32, high: u64) -> [Option<u64>; 2] {
    let pick = |from: u64, to: u64, open: u64| {
        let first = used.clone().filter(|a| (from..to).contains(a)).min().unwrap_or(open);
        first.checked_sub(GAP).map(|a| a & !(GAP - 1)).filter(|a| *a >= from)
    };
    let low = u64::from(low & 0xfff0_0000);
    let high = (high & 0x7f_fff0_0000).max(4 * GIB);
    [
        pick(high, 512 * GIB, HIGH + GIB),
        if low >= GIB { pick(low, 4 * GIB, 0) } else { None },
    ]
}
