//! Size of a range of a PCI device, from what its register says after all ones
//! were written to it.

/// `low` is the answer of the register, `high` that of the one after it for a
/// 64-bit range. `None` if no size can be read from it.
pub fn bytes(low: u32, high: Option<u32>, io: bool) -> Option<u64> {
    let low = if io { low & !3 | 0xffff_0000 } else { low & !15 };
    let high = match high {
        // Only memory of 4 GiB and more has its size in the upper half.
        // Below that a card that answers zero there has a size all the same.
        None if low == 0 => return None,
        None => u32::MAX,
        Some(0) if low != 0 => u32::MAX,
        Some(0) => return None,
        // Some cards leave out the highest bits, which they cannot use.
        Some(high) => high | !(u32::MAX >> high.leading_zeros()),
    };
    let bytes = (!(u64::from(high) << 32 | u64::from(low))).wrapping_add(1);
    (bytes.is_power_of_two() && bytes <= 256 << 30).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As it was before ranges of 4 GiB were read
    fn before(low: u32, io: bool) -> u32 {
        let mask = if io { !3 } else { !15 };
        (!(low & mask | if io { 0xffff_0000 } else { 0 })).wrapping_add(1)
    }

    #[test]
    fn small_ranges_are_as_before() {
        for shift in 4..29 {
            let size = 1u32 << shift;
            for kind in [0, 4, 8, 12] {
                let low = !(size - 1) | kind;
                assert_eq!(before(low, false), size);
                for high in [None, Some(u32::MAX), Some(0)] {
                    assert_eq!(bytes(low, high, false), Some(size.into()));
                }
            }
        }
        for size in [4u32, 32, 256] {
            for upper in [0xffff_0000, 0] {
                let low = (!(size - 1) & 0xffff) | upper | 1;
                assert_eq!((before(low, true), bytes(low, None, true)), (size, Some(size.into())));
            }
        }
    }

    #[test]
    fn large_ranges_have_their_size_in_the_upper_half() {
        assert_eq!(bytes(0x8000_000c, Some(u32::MAX), false), Some(2 << 30));
        assert_eq!(bytes(0xc, Some(0xffff_ffff), false), Some(4 << 30));
        assert_eq!(bytes(0xc, Some(0xffff_fff8), false), Some(32 << 30));
        assert_eq!(bytes(0xc, Some(0xffff_ff00), false), None);
        assert_eq!(bytes(0xc, Some(0xfff8), false), Some(32 << 30), "a card with 48 bits");
    }

    #[test]
    fn nonsense_has_no_size() {
        assert_eq!(bytes(0, None, false), None);
        assert_eq!(bytes(0xc, Some(0), false), None);
        assert_eq!(bytes(0xfff0_f000, None, false), None);
    }
}
