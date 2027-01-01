//! Bounded HID report decoding shared between USB and HID-over-I2C.
//! Mouse and tablet reports share the parser with multi-contact touchpads.
#[path = "../../../../drivers/input/precision.rs"]
pub(crate) mod precision;
#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub(crate) enum Kind {
    #[default]
    Mouse,
    Tablet,
    Touchpad,
}

#[derive(Debug, Copy, Clone, Default)]
struct Field {
    bit: u16,
    size: u8,
    min: i32,
    max: i32,
}

fn signed_item(value: u32, bytes: usize) -> i32 {
    match bytes {
        1 => value as i8 as i32,
        2 => value as i16 as i32,
        _ => value as i32,
    }
}

impl Field {
    fn get(self, data: &[u8]) -> u32 {
        let mut v = 0;
        for i in 0..self.size {
            let at = usize::from(self.bit) + usize::from(i);
            v |= u32::from((data[at / 8] >> (at % 8)) & 1) << i;
        }
        v
    }

    fn signed(self, data: &[u8]) -> i32 {
        if self.size == 0 {
            return 0;
        }
        let shift = 32 - self.size;
        ((self.get(data) << shift) as i32) >> shift
    }

    fn scale(self, data: &[u8], pixels: u32) -> i32 {
        // HID absolute fields are signed only when Logical Minimum is negative.
        let raw = if self.min < 0 {
            self.signed(data)
        } else {
            self.get(data) as i32
        };
        let offset = raw.clamp(self.min, self.max) - self.min;
        (u64::from(offset as u32) * u64::from(pixels.saturating_sub(1))
            / (self.max - self.min) as u64) as i32
    }
}

/// Feature report that only holds the switches for fingers and buttons
#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub(crate) struct Switch {
    id: u8,
    bits: usize,
    on: u32,
    /// Something else shares the report, so nothing is written to it.
    mixed: bool,
}

impl Switch {
    /// Report ID and data, if there is anything to switch on
    pub(crate) fn data(&self) -> Option<(u8, [u8; 4], usize)> {
        (self.on != 0 && !self.mixed && self.bits <= 32)
            .then(|| (self.id, self.on.to_le_bytes(), self.bits.div_ceil(8)))
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub(crate) struct Pointer {
    pub kind: Kind,
    id: u8,
    bits: usize,
    x: Field,
    y: Field,
    pad: precision::Pad,
    /// Report that selects the mode of a touchpad, and its data
    pub(crate) mode: Option<(u8, &'static [u8])>,
    pub(crate) switches: [Switch; 2],
    buttons: [Field; 3],
    wheel: Field,
}

impl Pointer {
    /// Recognize top-level Generic Desktop Mouse and Digitizer Touch Pad
    /// collections only. Reject unsupported encodings instead of treating
    /// unrelated vendor or multimedia reports as absolute pointer positions.
    pub fn parse(desc: &[u8]) -> Option<Self> {
        Self::collection(desc, true).or_else(|| Self::mouse(desc))
    }

    pub(crate) fn mouse(desc: &[u8]) -> Option<Self> {
        Self::collection(desc, false)
    }

    fn collection(mut desc: &[u8], touchpad: bool) -> Option<Self> {
        let mut p = Self::default();
        let (mut page, mut id, mut size, mut count) = (0, 0u8, 0usize, 0usize);
        let (mut min, mut max) = (0i32, 0i32);
        let mut usages = [0u32; 32];
        let mut used = 0;
        let mut start = None;
        let mut depth = 0usize;
        let mut active = false;
        let mut absolute = None;
        let mut finished = false;
        let mut config = false;
        let mut finger_count = 0usize;
        let mut finger_depth = None;
        let mut features = [false; 256];
        let mut globals = [(0, 0u8, 0usize, 0usize, 0, 0); 4];
        let mut stacked = 0usize;
        while !desc.is_empty() {
            let tag = desc[0];
            let bytes = [0, 1, 2, 4][(tag & 3) as usize];
            let mut raw = [0u8; 4];
            raw[..bytes].copy_from_slice(desc.get(1..1 + bytes)?);
            desc = &desc[1 + bytes..];
            let n = u32::from_le_bytes(raw);
            match tag & !3 {
                0x04 => page = n,
                0x14 => min = signed_item(n, bytes),
                0x24 => {
                    max = if min < 0 {
                        signed_item(n, bytes)
                    } else {
                        n as i32
                    }
                }
                0x74 => size = n as usize,
                0x84 => {
                    id = u8::try_from(n).ok()?;
                    if id == 0 {
                        return None;
                    }
                }
                0x94 => count = n as usize,
                0xa4 => {
                    *globals.get_mut(stacked)? = (page, id, size, count, min, max);
                    stacked += 1;
                }
                0xb4 => {
                    stacked = stacked.checked_sub(1)?;
                    (page, id, size, count, min, max) = globals[stacked];
                }
                0xfc => return None,
                0x08 => {
                    *usages.get_mut(used)? = (page << 16) | n;
                    used += 1;
                }
                0x18 => start = Some(n),
                0x28 => {
                    let min = start.take()?;
                    n.checked_sub(min)?;
                    // Keyboards in the same device name hundreds of keys at
                    // once. Only the first ones can matter to a pointer.
                    for (value, place) in (min..=n).zip(&mut usages[used..]) {
                        *place = (page << 16) | value;
                        used += 1;
                    }
                }
                0xa0 => {
                    if depth == 0 && n == 1 && used > 0 {
                        active = !finished && usages[0] == if touchpad { 0xd0005 } else { 0x10002 };
                        config = touchpad && usages[0] == 0xd000e;
                        if active && touchpad {
                            p.kind = Kind::Touchpad;
                        }
                    } else if active && touchpad && used > 0 && usages[0] == 0xd0022 {
                        if finger_depth.is_some() {
                            return None;
                        }
                        finger_depth = Some(depth);
                        finger_count += 1;
                    }
                    depth += 1;
                }
                0xc0 => {
                    depth = depth.checked_sub(1)?;
                    if finger_depth == Some(depth) {
                        finger_depth = None;
                    }
                    if depth == 0 {
                        config = false;
                        finished |= active;
                        active = false;
                    }
                }
                0xb0 if touchpad => {
                    // Only write a standalone Input Mode feature. No other
                    // controls may share the same report ID, apart from the
                    // number of the device, which stays zero. Of several
                    // modes the first one counts, as in Linux.
                    let numbered = used == 2
                        && usages[..2] == [0xd0052, 0xd0053]
                        && (size, count) == (8, 2);
                    if config
                        && (used == 1 && usages[0] == 0xd0052 || numbered)
                        && p.mode.is_none_or(|m| m.0 == id)
                    {
                        // One byte as in the specification. Touchpads of ELAN
                        // use two, as one large value or as the value twice.
                        let data: &[u8] = match (size, count) {
                            (8, 1) => &[3],
                            (8, 2) if numbered => &[3, 0],
                            (8, 2) => &[3, 3],
                            (16, 1) => &[3, 0],
                            _ => return None,
                        };
                        if id == 0
                            || n & 3 != 2
                            || max < 3
                            || features[id as usize]
                            || p.mode.is_some()
                        {
                            return None;
                        }
                        p.mode = Some((id, data));
                    } else if p.mode.is_some_and(|m| m.0 == id) {
                        return None;
                    }
                    // Fingers (57) and buttons (58) are on after a reset, but
                    // Linux and Windows do not rely on it.
                    let constant = n & 1 != 0;
                    let switch = config
                        && !constant
                        && id != 0
                        && size == 1
                        && count == used
                        && usages[..used].iter().all(|u| matches!(u, 0xd0057 | 0xd0058));
                    let known = p.switches.iter().position(|s| s.id == id && id != 0);
                    let place = match known {
                        None if switch && !features[id as usize] => {
                            p.switches.iter().position(|s| s.id == 0)
                        }
                        known => known,
                    };
                    if let Some(s) = place.map(|i| &mut p.switches[i]) {
                        s.id = id;
                        s.mixed |= !switch && !constant;
                        if switch && s.bits + count <= 32 {
                            s.on |= ((1u64 << count) - 1 << s.bits) as u32;
                        }
                        s.bits = s.bits.saturating_add(size.saturating_mul(count));
                    }
                    features[id as usize] = true;
                }
                0x80 if active => {
                    if p.bits == 0 {
                        p.id = id;
                    }
                    if id == p.id {
                        if !(1..=32).contains(&size) || !(1..=512).contains(&count) {
                            return None;
                        }
                        for i in 0..count {
                            let f = Field {
                                bit: p.bits as u16,
                                size: size as u8,
                                min,
                                max,
                            };
                            p.bits += size;
                            if p.bits > 8192 {
                                return None;
                            }
                            if n & 3 != 2 || i >= used {
                                continue;
                            }
                            if touchpad {
                                let slot = if finger_depth.is_some() {
                                    finger_count - 1
                                } else {
                                    0
                                };
                                p.pad.field(slot, usages[i], f)?;
                            }
                            match usages[i] {
                                0x10030 | 0x10031 => {
                                    let abs = n & 4 == 0;
                                    if size > 16
                                        || (abs
                                            && (min >= max
                                                || min < i16::MIN as i32
                                                || max > u16::MAX as i32))
                                        || absolute.is_some_and(|v| v != abs)
                                    {
                                        return None;
                                    }
                                    absolute = Some(abs);
                                    if usages[i] == 0x10030 && p.x.size == 0 {
                                        p.x = f;
                                    }
                                    if usages[i] == 0x10031 && p.y.size == 0 {
                                        p.y = f;
                                    }
                                }
                                0x10038 if size <= 16 => p.wheel = f,
                                0x90001..=0x90003 => p.buttons[(usages[i] - 0x90001) as usize] = f,
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
            if tag & 12 == 0 {
                used = 0;
                start = None;
            }
        }
        if depth != 0 || stacked != 0 || p.x.size == 0 || p.y.size == 0 {
            return None;
        }
        if p.kind == Kind::Touchpad {
            if !absolute? || !p.pad.valid() {
                return None;
            }
        } else if absolute? {
            p.kind = Kind::Tablet;
        }
        Some(p)
    }

    pub fn bytes(&self) -> usize {
        self.bits.div_ceil(8) + usize::from(self.id != 0)
    }

    /// Lost transfers may hide a lift or a new contact at a distant position.
    /// Ignore only the next motion delta. A NAK is not a lost report.
    pub(crate) fn reset_motion(&mut self) {
        self.pad.reset();
    }

    /// Returns (x, y, scroll, buttons). Only tablets use absolute positions.
    pub fn decode(&mut self, data: &[u8], screen: (u32, u32)) -> Option<(i32, i32, i32, u8)> {
        if self.id != 0 && data.first() != Some(&self.id) {
            return None;
        }
        // A short report from this collection may hide a lift. Reports
        // from other collections can be shorter without breaking contact.
        if data.len() < self.bytes() {
            self.reset_motion();
            return None;
        }
        let data = &data[usize::from(self.id != 0)..];
        let mut buttons = 0;
        for (i, b) in self.buttons.iter().enumerate() {
            buttons |= u8::from(b.get(data) != 0) << i;
        }
        let (x, y) = match self.kind {
            Kind::Mouse => (self.x.signed(data), self.y.signed(data)),
            Kind::Tablet => (self.x.scale(data, screen.0), self.y.scale(data, screen.1)),
            Kind::Touchpad => {
                // Precision touchpads: 1 is the pad itself, 2 and 3 are the
                // separate left and right button.
                if self.mode.is_some() {
                    buttons = (buttons | buttons >> 1) & 1 | (buttons >> 1) & 2;
                }
                return self.pad.decode(data, screen, buttons);
            }
        };
        Some((x, y, -self.wheel.signed(data), buttons))
    }
}

/// PS/2 Explorer packets use only the low nibble for the scroll delta.
/// Bits 4 and 5 belong to side buttons.
pub(crate) fn ps2_wheel(id: u8, byte: u8) -> i32 {
    match id {
        3 => byte as i8 as i32,
        4 => ((byte << 4) as i8 >> 4) as i32,
        _ => 0,
    }
}

/// Whether a PS/2 byte belongs to the packets with which a hypervisor announces
/// its own pointer data. They look like tiny movements without buttons, and a
/// missed byte turns their first byte into eight notches of the wheel. A real
/// PS/2 mouse is heard again one second after the last pointer data.
#[allow(dead_code)]
pub(crate) fn is_filler(last_data: Option<u32>, now: u32, ticks_per_second: u32) -> bool {
    last_data.is_some_and(|last| now.wrapping_sub(last) < ticks_per_second)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets_that_announce_hypervisor_data_are_ignored() {
        assert!(!is_filler(None, 5, 1000));
        assert!(is_filler(Some(5), 5, 1000));
        assert!(is_filler(Some(u32::MAX), 998, 1000));
        assert!(!is_filler(Some(5), 1005, 1000));
    }
    #[test]
    fn explorer_side_buttons_are_not_wheel_motion() {
        assert_eq!(ps2_wheel(4, 0x30), 0);
        assert_eq!(ps2_wheel(4, 0x1f), -1);
        assert_eq!(ps2_wheel(3, 0xfe), -2);
    }
    #[test]
    fn touchpad_stationary_click_and_lift() {
        let desc = [
            5, 13, 9, 5, 0xa1, 1, 0x85, 3, 9, 0x42, 9, 0x47, 0x75, 1, 0x95, 2, 0x81, 2, 5, 9, 9, 1,
            0x95, 1, 0x81, 2, 0x95, 5, 0x81, 3, 5, 1, 9, 0x30, 9, 0x31, 0x26, 0xff, 0x0f, 0x75, 16,
            0x95, 2, 0x81, 2, 0xc0,
        ];
        let mut p = Pointer::parse(&desc).unwrap();
        let mut sample = |d: &[u8]| p.decode(d, (4096, 4096));
        assert_eq!(sample(&[3, 3, 20, 0, 50, 0]), Some((0, 0, 0, 0)));
        assert_eq!(sample(&[3, 7, 20, 0, 50, 0]), Some((0, 0, 0, 1)));
        assert_eq!(sample(&[4, 0, 0, 0, 0, 0]), None);
        assert_eq!(sample(&[3, 3, 22, 0, 47, 0]), Some((2, -3, 0, 0)));
        assert_eq!(sample(&[3, 0, 0]), None);
        assert_eq!(sample(&[3, 3, 90, 0, 47, 0]), Some((0, 0, 0, 0)));
        assert_eq!(sample(&[3, 3, 92, 0, 44, 0]), Some((2, -3, 0, 0)));
        assert_eq!(sample(&[3, 0, 0, 0, 0, 0]), Some((0, 0, 0, 0)));
        assert_eq!(sample(&[3, 3, 110, 0, 50, 0]), Some((0, 0, 0, 0)));
        p.reset_motion();
        assert_eq!(
            p.decode(&[3, 3, 240, 0, 40, 0], (4096, 4096)),
            Some((0, 0, 0, 0))
        );
        assert_eq!(
            p.decode(&[3, 3, 243, 0, 44, 0], (4096, 4096)),
            Some((3, 4, 0, 0))
        );
        for i in 0..desc.len() {
            assert!(Pointer::parse(&desc[..i]).is_none());
        }
    }
    #[test]
    fn relative_signed_deltas_and_absolute_limits() {
        let mut desc = [
            5, 1, 9, 2, 0xa1, 1, 9, 0x30, 9, 0x31, 0x25, 127, 0x75, 8, 0x95, 2, 0x81, 6, 0xc0,
        ];
        let mut p = Pointer::parse(&desc).unwrap();
        assert_eq!(p.decode(&[255, 2], (800, 600)), Some((-1, 2, 0, 0)));
        desc[17] = 2;
        let mut p = Pointer::parse(&desc).unwrap();
        assert_eq!(p.decode(&[127, 255], (800, 600)), Some((799, 599, 0, 0)));
        desc[3] = 6;
        assert!(Pointer::parse(&desc).is_none());
    }
}
