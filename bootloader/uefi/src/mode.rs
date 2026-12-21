//! Select only modes actually advertised by the active GOP.
pub fn panel(edid: &[u8; 128]) -> Option<(usize, usize)> {
    // First base-block detailed timing, not a monitor descriptor.
    if edid[24] & 2 == 0 || edid[54..56] == [0, 0] || edid[71] & 0x80 != 0 {
        return None;
    }
    let pixels = |i: usize| usize::from(edid[i]) | (usize::from(edid[i + 2] & 0xf0) << 4);
    Some((pixels(56), pixels(59)))
}

pub fn rank(
    intel: bool,
    native: Option<(usize, usize)>,
    (w, h): (usize, usize),
    stride: usize,
) -> Option<(bool, usize)> {
    if stride < w || stride.checked_mul(h)?.checked_mul(4)? > 64 << 20 {
        return None;
    }
    if !intel {
        return ((w, h) == (1024, 768)).then_some((false, 0));
    }
    if !(1024..=4096).contains(&w) || !(720..=2160).contains(&h) {
        return None;
    }
    let preferred = native == Some((w, h));
    // With no matching timing keep the fallback within Full HD.
    (preferred || (w <= 1920 && h <= 1080)).then_some((preferred, w * h))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_active_timing_over_larger_mode() {
        let mut edid = [0; 128];
        edid[24] = 2;
        edid[54] = 1;
        edid[56] = 0x56;
        edid[58] = 0x50;
        edid[61] = 0x30;
        let n = panel(&edid);
        assert_eq!(n, Some((1366, 768)));
        assert!(rank(true, n, (1366, 768), 1408) > rank(true, n, (1920, 1080), 1920));
        edid[71] = 128;
        assert_eq!(panel(&edid), None);
    }
    #[test]
    fn bounded_fallback_and_legacy_default() {
        let pick = |intel| {
            [(1024, 768), (1920, 1080), (3840, 2160)]
                .into_iter()
                .filter_map(|m| rank(intel, None, m, m.0).map(|r| (r, m)))
                .max()
                .unwrap()
                .1
        };
        assert_eq!(pick(true), (1920, 1080));
        assert_eq!(pick(false), (1024, 768));
        assert!(rank(true, None, (1920, 1080), usize::MAX).is_none());
        assert!(rank(true, None, (1920, 1080), 1024).is_none());
    }
}
