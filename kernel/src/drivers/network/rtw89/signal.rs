//! AX PPDU status, using the RTL8852B descriptor and signal conventions
//! in Linux v6.8 rtw89/txrx.h, core.c and rtw8852b.c.
//! Only the immediately following report in the same dwell can match.

fn word(desc: &[u8; 32], pos: usize) -> u32 {
    u32::from_le_bytes(desc[pos..pos + 4].try_into().unwrap())
}

pub(super) fn dbm(beacon: &[u8; 32], report: &[u8; 32], phy: &[u8]) -> Option<i8> {
    let a = word(beacon, 0);
    let b = word(report, 0);
    // Wi-Fi MPDU followed by a PHY-only status on the same baseband.
    // MAC-info prefixes have a variable size and cannot be parsed as PHY.
    if (a >> 24) & 15 != 0 || (b >> 24) & 15 != 1 || b & (1 << 23) != 0 || (a ^ b) & (1 << 22) != 0
    {
        return None;
    }
    // Match PPDU count, rate, GI/LTF and bandwidth. The 3-bit count
    // wraps frequently and must not be used by itself as a cache key.
    let fields = (7 << 4) | (0xfff << 16) | (3 << 30);
    if (word(beacon, 4) ^ word(report, 4)) & fields != 0 {
        return None;
    }
    let hdr = phy.get(..8)?;
    if hdr[0] & 0x80 == 0 || usize::from(hdr[1]) * 8 != phy.len() {
        return None;
    }
    // Two receive chains, half-dB units relative to -110 dBm.
    let raw = hdr[4..6]
        .iter()
        .copied()
        .filter(|v| (1..=220).contains(v))
        .max()?;
    Some((raw >> 1) as i8 - 110)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> [u8; 32] {
        let mut r = [0; 32];
        r[3] = 1;
        r
    }

    #[test]
    fn strongest_real_chain_wins() {
        for (a, b, expected) in [
            (100, 134, Some(-43)),
            (135, 0, Some(-43)),
            (0xff, 90, Some(-65)),
            (0, 0xff, None),
        ] {
            let phy = [0x80, 1, 0, 0, a, b, 0, 0];
            assert_eq!(dbm(&[0; 32], &report(), &phy), expected);
        }
    }

    #[test]
    fn unrelated_reports_never_supply_signal() {
        let phy = [0x80, 1, 0, 0, 100, 100, 0, 0];
        for (byte, bit) in [(2, 6), (2, 7), (3, 0), (4, 4), (6, 0), (7, 1), (7, 6)] {
            let mut r = report();
            r[byte] ^= 1 << bit;
            assert_eq!(dbm(&[0; 32], &r, &phy), None);
        }
    }

    #[test]
    fn malformed_phy_lengths_are_ignored() {
        let mut phy = [0x80, 1, 0, 0, 100, 100, 0, 0];
        for n in 0..8 {
            assert_eq!(dbm(&[0; 32], &report(), &phy[..n]), None);
        }
        phy[0] = 0;
        assert_eq!(dbm(&[0; 32], &report(), &phy), None);
        phy[0] = 0x80;
        phy[1] = 2;
        assert_eq!(dbm(&[0; 32], &report(), &phy), None);
    }
}
