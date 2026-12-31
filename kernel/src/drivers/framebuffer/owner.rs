//! Which card shows the picture of the firmware

pub type Place = (u8, u8, u8);

/// How far into the memory of a card its picture may start
const NEAR: u64 = 256 << 20;

/// The card whose memory holds the picture at `addr`, out of (its place, the
/// starts of its memory ranges, whether it is a display). Sizes stay unknown,
/// because asking for them would turn the picture off for a moment. So the
/// start next below counts, if it is near.
pub fn holder(addr: u64, cards: impl Iterator<Item = (Place, [u32; 6], bool)>) -> Option<Place> {
    let mut best: Option<(u64, Place, bool)> = None;
    for (place, bars, display) in cards {
        let mut n = 0;
        while n < 6 {
            let low = bars[n];
            let wide = low & 7 == 4;
            let high = if wide && n < 5 { bars[n + 1] } else { 0 };
            let start = u64::from(high) << 32 | u64::from(low & !15);
            if low & 1 == 0 && start != 0 && start <= addr && best.map_or(true, |b| start > b.0) {
                best = Some((start, place, display));
            }
            n += if wide { 2 } else { 1 };
        }
    }
    best.filter(|&(start, _, display)| display && addr - start < NEAR).map(|b| b.1)
}

/// Whether a driver that takes this card would end the picture of the firmware.
/// `picture`: whose it is, if there is one. An unknown card is any card, unless
/// `elsewhere`, when a driver of anyOS shows the desktop on another one.
pub fn carries(card: Place, picture: Option<Option<Place>>, elsewhere: bool) -> bool {
    match picture {
        None => false,
        Some(Some(owner)) => owner == card,
        Some(None) => !elsewhere,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTEL: (Place, [u32; 6], bool) = ((0, 2, 0), [0xEB00_0004, 0, 0x8000_000C, 0, 0xF001, 0], true);
    const NVIDIA: (Place, [u32; 6], bool) = ((1, 0, 0), [0xEC00_0000, 0xC000_000C, 0, 0xD000_000C, 0, 0xE001], true);
    const DISK: (Place, [u32; 6], bool) = ((0, 23, 0), [0xED10_0000, 0xED10_2000, 0xF091, 0xF081, 0xF061, 0xED10_3000], false);

    fn find(addr: u64) -> Option<Place> {
        holder(addr, [DISK, INTEL, NVIDIA].into_iter())
    }

    #[test]
    fn the_card_with_the_memory_owns_the_picture() {
        assert_eq!(find(0x8000_0000), Some(INTEL.0));
        assert_eq!(find(0x8070_0000), Some(INTEL.0));
        assert_eq!(find(0xC000_0000), Some(NVIDIA.0));
        assert_eq!(find(0xD010_0000), Some(NVIDIA.0));
    }

    #[test]
    fn a_picture_elsewhere_belongs_to_nobody() {
        assert_eq!(find(0x7E9F_7000), None); // plain memory below all cards
        assert_eq!(find(0xA000_0000), None); // too far from the start
        assert_eq!(find(0xED10_4000), None); // behind the disk controller
        assert_eq!(find(0x40_0000_0000), None);
        assert_eq!(holder(0x8000_0000, core::iter::empty()), None);
    }

    #[test]
    fn only_a_card_without_the_picture_may_change_its_driver() {
        let (this, other) = (NVIDIA.0, INTEL.0);
        assert!(!carries(this, None, false));
        for elsewhere in [false, true] {
            assert!(carries(this, Some(Some(this)), elsewhere));
            assert!(!carries(this, Some(Some(other)), elsewhere));
        }
        // Nobody knows: perhaps it is the only card.
        assert!(carries(this, Some(None), false));
        assert!(!carries(this, Some(None), true));
    }

    #[test]
    fn addresses_above_four_gigabytes_count_in_full() {
        let high = ((3, 0, 0), [0x000C, 0x60, 0xE000_000C, 0x5F, 0, 0], true);
        let cards = || [INTEL, high].into_iter();
        assert_eq!(holder(0x5F_E000_0000, cards()), Some(high.0));
        assert_eq!(holder(0x60_0000_0000, cards()), Some(high.0));
        assert_eq!(holder(0x8000_0000, cards()), Some(INTEL.0));
    }
}
