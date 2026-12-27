//! Select only modes actually advertised by the active GOP.
pub fn panel(edid: &[u8; 128]) -> Option<(usize, usize)> {
    // First base-block detailed timing, not a monitor descriptor.
    if edid[24] & 2 == 0 || edid[54..56] == [0, 0] || edid[71] & 0x80 != 0 {
        return None;
    }
    let pixels = |i: usize| usize::from(edid[i]) | (usize::from(edid[i + 2] & 0xf0) << 4);
    Some((pixels(56), pixels(59)))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FramebufferFormat {
    Rgb,
    Bgr,
}

/// Only accept bitmasks that describe our complete 32-bit pixel layout.
pub fn masked_format(channels: [u32; 4]) -> Option<FramebufferFormat> {
    match channels {
        [0xff, 0xff00, 0xff0000, 0xff000000] => Some(FramebufferFormat::Rgb),
        [0xff0000, 0xff00, 0xff, 0xff000000] => Some(FramebufferFormat::Bgr),
        _ => None,
    }
}

/// Validate the active framebuffer, including firmware fallback modes which
/// never passed through rank(). Account for scanline padding on every row.
pub fn active_pitch(
    (w, h): (usize, usize),
    stride: usize,
    base: u64,
    capacity: usize,
) -> Option<u32> {
    if w < 640 || h < 480 || stride < w || base == 0 || base & 3 != 0 {
        return None;
    }
    let pitch = stride.checked_mul(4)?;
    let bytes = pitch.checked_mul(h)?;
    if bytes > capacity || bytes > 64 << 20 {
        return None;
    }
    base.checked_add(bytes as u64)?;
    u32::try_from(pitch).ok()
}

/// A real graphics card, by its PCI vendor: Intel, AMD or NVIDIA. Its firmware
/// knows the screen. Virtual cards list any size and start with 1024x768.
pub fn real_card(vendor: u16) -> bool {
    matches!(vendor, 0x8086 | 0x1002 | 0x10de)
}

/// The size of the screen: what it says itself, or what the firmware has already
/// set if that is more than the usual choice without knowledge of the screen.
pub fn native(edid: Option<&[u8; 128]>, active: (usize, usize)) -> Option<(usize, usize)> {
    edid.and_then(panel).or((active.0 > WIDTH || active.1 > HEIGHT).then_some(active))
}

/// The largest size without knowledge of the screen
const WIDTH: usize = 1920;
const HEIGHT: usize = 1200;

pub fn rank(
    real: bool,
    native: Option<(usize, usize)>,
    (w, h): (usize, usize),
    stride: usize,
) -> Option<(bool, usize)> {
    if stride < w || stride.checked_mul(h)?.checked_mul(4)? > 64 << 20 {
        return None;
    }
    if !real {
        return ((w, h) == (1024, 768)).then_some((false, 0));
    }
    if !(1024..=4096).contains(&w) || !(720..=2400).contains(&h) {
        return None;
    }
    let preferred = native == Some((w, h));
    (preferred || (w <= WIDTH && h <= HEIGHT)).then_some((preferred, w * h))
}

/// Keep one advertised native timing, one bounded alternative and the
/// compatibility mode. Some firmware advertises modes it cannot set.
/// Store actual GOP mode descriptors, never synthesize a mode number.
pub fn candidates<M>(
    real: bool,
    native: Option<(usize, usize)>,
    modes: impl Iterator<Item = ((usize, usize), usize, M)>,
) -> [Option<M>; 3] {
    let mut preferred = None;
    let mut fallback = None;
    let mut compat = None;
    let mut best = 0;
    for (size, stride, mode) in modes {
        let Some((exact, area)) = rank(real, native, size, stride) else {
            continue;
        };
        if exact {
            preferred = Some(mode);
        } else if size == (1024, 768) {
            compat = Some(mode);
        } else if area >= best {
            fallback = Some(mode);
            best = area;
        }
    }
    if compat.is_some() && best < 1024 * 768 {
        [preferred, compat, fallback]
    } else {
        [preferred, fallback, compat]
    }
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
        let pick = |real| {
            [(1024, 768), (1920, 1080), (3840, 2160)]
                .into_iter()
                .filter_map(|m| rank(real, None, m, m.0).map(|r| (r, m)))
                .max()
                .unwrap()
                .1
        };
        assert_eq!(pick(true), (1920, 1080));
        assert_eq!(pick(false), (1024, 768));
        assert!(rank(true, None, (1920, 1080), usize::MAX).is_none());
        assert!(rank(true, None, (1920, 1080), 1024).is_none());
    }

    #[test]
    fn notebook_panels_of_every_shape() {
        // The panel, what the firmware offers besides 1024x768, and the choice
        for (panel, offered, choice) in [
            ((3840, 2400), (3840, 2400), (3840, 2400)),
            ((2880, 1800), (2880, 1800), (2880, 1800)),
            ((1920, 1200), (1920, 1200), (1920, 1200)),
            ((2880, 1800), (1920, 1200), (1920, 1200)), // its own size is missing
        ] {
            let modes = [(1024, 768), (1920, 1080), offered].into_iter().map(|m| (m, m.0, m));
            assert_eq!(candidates(true, Some(panel), modes)[..2].iter().flatten().next(), Some(&choice));
        }
    }
    #[test]
    fn screen_without_a_description() {
        assert_eq!(native(None, (800, 600)), None);
        assert_eq!(native(None, (1920, 1080)), None);
        assert_eq!(native(None, (2560, 1600)), Some((2560, 1600))); // on the screen already
        let mut edid = [0; 128];
        (edid[24], edid[54], edid[56], edid[58], edid[59], edid[61]) = (2, 1, 0x56, 0x50, 0, 0x30);
        assert_eq!(native(Some(&edid), (2560, 1600)), Some((1366, 768)));
    }
    #[test]
    fn only_virtual_cards_start_small() {
        assert!([0x8086, 0x1002, 0x10de].into_iter().all(real_card));
        // QEMU, virtio, VMware, VirtualBox, QXL, Hyper-V
        assert!(![0x1234, 0x1af4, 0x15ad, 0x80ee, 0x1b36, 0x1414].into_iter().any(real_card));
    }

    #[test]
    fn rejected_panel_mode_can_fall_back_without_repeating_the_request() {
        let modes = [
            ((1024, 768), 1024, 0),
            ((3840, 2160), 4096, 1),
            ((1920, 1080), 1920, 2),
            ((1280, 720), 1280, 3),
            ((3840, 2160), 1024, 4),
        ];
        let panel = Some((3840, 2160));
        let list = candidates(true, panel, modes.into_iter());
        assert_eq!(list, [Some(1), Some(2), Some(0)]);
        assert_eq!(candidates(false, panel, modes.into_iter()), [None, Some(0), None]);
        assert_eq!(candidates(true, None, modes.into_iter()), [None, Some(2), Some(0)]);
        assert_eq!(candidates(true, Some((1920, 1080)), modes.into_iter()), [Some(2), Some(3), Some(0)]);
    }

    #[test]
    fn firmware_fallback_must_fit_the_actual_padded_buffer() {
        let bytes = 832 * 600 * 4;
        let size = (800, 600);
        assert_eq!(active_pitch(size, 832, 0x100000000, bytes), Some(3328));
        assert_eq!(active_pitch(size, 832, 0x1000, bytes - 1), None);
        for bad in [0, 2, u64::MAX - 3] {
            assert_eq!(active_pitch(size, 832, bad, bytes), None);
        }
        for stride in [799, usize::MAX, usize::MAX / 4] {
            assert_eq!(active_pitch(size, stride, 0x1000, usize::MAX), None);
        }
        assert_eq!(active_pitch((800, 100), 832, 0x1000, bytes), None);
        assert_eq!(active_pitch(size, 32768, 0x1000, usize::MAX), None);
    }

    #[test]
    fn masked_pixels_require_known_channel_positions_and_stride() {
        use FramebufferFormat::*;
        assert_eq!(masked_format([0xff, 0xff00, 0xff0000, 0xff000000]), Some(Rgb));
        assert_eq!(masked_format([0xff0000, 0xff00, 0xff, 0xff000000]), Some(Bgr));
        assert_eq!(masked_format([0xff, 0xff00, 0xff0000, 0]), None);
        assert_eq!(masked_format([0xf800, 0x07e0, 0x001f, 0]), None);
    }
}
