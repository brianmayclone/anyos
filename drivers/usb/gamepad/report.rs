//! Input-only HID game controllers. Accept one unnumbered report in a
//! single Joystick or Game Pad application. Reject mixed collections,
//! vendor reports, keyboard usages and output/feature commands.

pub(super) fn input_bytes(mut desc: &[u8], packet: usize) -> Option<usize> {
    if !(1..=64).contains(&packet) || desc.len() > 512 {
        return None;
    }
    let (mut width, mut count, mut bits) = (0usize, 0usize, 0usize);
    let mut page = 0;
    let mut root = None;
    let mut depth = 0;
    let mut usage = false;
    let mut controls = false;
    while let Some((&tag, tail)) = desc.split_first() {
        let n = [0, 1, 2, 4][usize::from(tag & 3)];
        let (bytes, rest) = tail.split_at_checked(n)?;
        desc = rest;
        let mut raw = [0; 4];
        raw[..n].copy_from_slice(bytes);
        let value = u32::from_le_bytes(raw) as usize;
        match tag & !3 {
            0x04 if value == 1 || (depth > 0 && value == 9) => page = value,
            0x08 if depth == 0 && page == 1 && matches!(value, 4 | 5) && root.is_none() => {
                root = Some(value);
            }
            0xa0 if depth == 0 && value == 1 && root.is_some() && page == 1 => depth = 1,
            0xa0 if (1..8).contains(&depth) && matches!(value, 0 | 2) => {
                usage = false;
                depth += 1;
            }
            0xc0 if depth > 0 && n == 0 => {
                depth -= 1;
                usage = false;
                if depth == 0 {
                    return (desc.is_empty() && controls).then_some(bits.div_ceil(8));
                }
            }
            0x08 | 0x18 | 0x28 if depth > 0 && n < 4 => {
                match page {
                    1 if matches!(value, 0x01 | 0x30..=0x39) => {}
                    9 if (1..=128).contains(&value) => {}
                    _ => return None,
                }
                usage = true;
            }
            0x14 | 0x24 | 0x34 | 0x44 | 0x54 | 0x64 => {} // bounds, units
            0x74 if (1..=32).contains(&value) => width = value,
            0x94 if (1..=512).contains(&value) => count = value,
            0x80 if depth > 0 && width > 0 && count > 0 && n != 0 => {
                bits += width * count;
                if bits > packet * 8 {
                    return None;
                }
                if value & 1 == 0 {
                    if !usage || value & 2 == 0 {
                        return None;
                    }
                    controls = true;
                }
                usage = false;
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAD: &[u8] = &[
        5, 1, 9, 5, 0xa1, 1, 9, 0x30, 9, 0x31, 0x15, 0, 0x26, 0xff, 0, 0x75, 8, 0x95, 2, 0x81, 2,
        5, 9, 0x19, 1, 0x29, 8, 0x75, 1, 0x95, 8, 0x81, 2, 0xc0,
    ];
    #[test]
    fn one_controller_with_axes_and_buttons() {
        assert_eq!(input_bytes(PAD, 8), Some(3));
        assert_eq!(input_bytes(PAD, 2), None);
        let mut joystick = PAD.to_vec();
        joystick[3] = 4;
        assert_eq!(input_bytes(&joystick, 3), Some(3));
    }
    #[test]
    fn refuse_partial_composite_and_other_reports() {
        for end in 0..PAD.len() {
            assert_eq!(input_bytes(&PAD[..end], 8), None);
        }
        assert_eq!(input_bytes(&[PAD, PAD].concat(), 8), None);
        for (index, bad) in [
            (3, 6),
            (3, 2),
            (7, 0x81),
            (22, 7),
            (19, 0x91),
            (19, 0xb1),
            (17, 0x85),
        ] {
            let mut d = PAD.to_vec();
            d[index] = bad;
            assert_eq!(input_bytes(&d, 8), None);
        }
    }
}
