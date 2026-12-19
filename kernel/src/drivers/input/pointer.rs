//! Bounded HID report decoding shared between USB and HID-over-I2C.
//! Supports a single pointer or first finger, no gesture recognition.
#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub(crate) enum Kind {
    #[default]
    Mouse,
    Tablet,
    Touchpad,
}

#[derive(Debug, Copy, Clone, Default)]
struct Field {
    bit: usize,
    size: usize,
    max: u32,
}

impl Field {
    fn get(self, data: &[u8]) -> u32 {
        let mut v = 0;
        for i in 0..self.size {
            let at = self.bit + i;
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
        (u64::from(self.get(data).min(self.max)) * u64::from(pixels.saturating_sub(1))
            / u64::from(self.max)) as i32
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub(crate) struct Pointer {
    pub kind: Kind,
    id: u8,
    bits: usize,
    x: Field,
    y: Field,
    tip: Field,
    buttons: [Field; 3],
    contact: Field,
    wheel: Field,
    last: Option<(u32, i32, i32)>,
}

impl Pointer {
    /// Recognize top-level Generic Desktop Mouse and Digitizer Touch Pad
    /// collections only. Reject unsupported encodings instead of treating
    /// unrelated vendor or multimedia reports as absolute pointer positions.
    pub fn parse(mut desc: &[u8]) -> Option<Self> {
        let mut p = Self::default();
        let (mut page, mut id, mut size, mut count, mut max) = (0, 0u8, 0usize, 0usize, 0);
        let mut usages = [0u32; 32];
        let mut used = 0;
        let mut start = None;
        let mut depth = 0usize;
        let mut active = false;
        let mut absolute = None;
        let mut finished = false;
        while !desc.is_empty() {
            let tag = desc[0];
            let bytes = [0, 1, 2, 4][(tag & 3) as usize];
            let mut raw = [0u8; 4];
            raw[..bytes].copy_from_slice(desc.get(1..1 + bytes)?);
            desc = &desc[1 + bytes..];
            let n = u32::from_le_bytes(raw);
            match tag & !3 {
                0x04 => page = n,
                0x24 => max = n,
                0x74 => size = n as usize,
                0x84 => {
                    id = u8::try_from(n).ok()?;
                    if id == 0 {
                        return None;
                    }
                }
                0x94 => count = n as usize,
                0xa4 | 0xb4 | 0xfc => return None, // PUSH, POP and long items
                0x08 => {
                    *usages.get_mut(used)? = (page << 16) | n;
                    used += 1;
                }
                0x18 => start = Some(n),
                0x28 => {
                    let min = start.take()?;
                    if n.checked_sub(min)? >= 32 {
                        return None;
                    }
                    for value in min..=n {
                        *usages.get_mut(used)? = (page << 16) | value;
                        used += 1;
                    }
                }
                0xa0 => {
                    if depth == 0 && n == 1 && used > 0 && !finished {
                        active = matches!(usages[0], 0x10002 | 0xd0005);
                        if usages[0] == 0xd0005 {
                            p.kind = Kind::Touchpad;
                        }
                    }
                    depth += 1;
                }
                0xc0 => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        finished |= active;
                        active = false;
                    }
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
                                bit: p.bits,
                                size,
                                max,
                            };
                            p.bits += size;
                            if p.bits > 8192 {
                                return None;
                            }
                            if n & 3 != 2 || i >= used {
                                continue;
                            }
                            match usages[i] {
                                0x10030 | 0x10031 => {
                                    let abs = n & 4 == 0;
                                    if size > 16
                                        || (abs && max == 0)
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
                                0xd0042 if p.tip.size == 0 => p.tip = f,
                                0xd0051 if p.contact.size == 0 => p.contact = f,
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
        if depth != 0 || p.x.size == 0 || p.y.size == 0 {
            return None;
        }
        if p.kind == Kind::Touchpad {
            if !absolute? || p.tip.size == 0 {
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
        self.last = None;
    }

    /// Returns (x, y, scroll, buttons). Only tablets use absolute positions.
    pub fn decode(&mut self, data: &[u8], screen: (u32, u32)) -> Option<(i32, i32, i32, u8)> {
        if data.len() < self.bytes() || (self.id != 0 && data[0] != self.id) {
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
                if self.tip.get(data) == 0 {
                    self.last = None;
                    (0, 0)
                } else {
                    let id = self.contact.get(data);
                    let x = self.x.scale(data, screen.0);
                    let y = self.y.scale(data, screen.1);
                    match self.last.replace((id, x, y)) {
                        Some((old, a, b)) if old == id => (x - a, y - b),
                        _ => (0, 0),
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(sample(&[3, 0, 0]), None);
        assert_eq!(sample(&[3, 3, 22, 0, 47, 0]), Some((2, -3, 0, 0)));
        assert_eq!(sample(&[3, 0, 0, 0, 0, 0]), Some((0, 0, 0, 0)));
        assert_eq!(sample(&[3, 3, 110, 0, 50, 0]), Some((0, 0, 0, 0)));
        p.reset_motion();
        assert_eq!(p.decode(&[3, 3, 240, 0, 40, 0], (4096,4096)), Some((0,0,0,0)));
        assert_eq!(p.decode(&[3, 3, 243, 0, 44, 0], (4096,4096)), Some((3,4,0,0)));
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
