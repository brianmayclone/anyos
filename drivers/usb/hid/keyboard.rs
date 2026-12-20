// SPDX-License-Identifier: MIT
//! HID report keyboards with a six-key array or a variable bit per key. Accept an
//! optional report ID and ignore other numbered collections on the endpoint.
//! Unsupported layouts never feed arbitrary endpoint bytes to the key decoder.

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Report {
    id: u8,
    bitmap_bytes: u8,
}

impl Report {
    pub(super) fn parse(mut desc: &[u8], packet: usize) -> Option<Self> {
        let (mut page, mut id, mut width, mut count) = (0u32, 0u8, 0u32, 0u32);
        let (mut usage, mut low, mut high) = (None, None, None);
        let (mut minimum, mut maximum) = (0u32, 0u32);
        let mut depth = 0u8;
        let mut keyboard = false;
        let mut fields = 0;
        let mut bitmap_bytes = 0;
        let mut selected = None;
        let mut ids = [false; 256];
        while let Some((&tag, tail)) = desc.split_first() {
            if tag == 0xfe {
                return None;
            }
            let n = [0, 1, 2, 4][(tag & 3) as usize];
            let (bytes, rest) = tail.split_at_checked(n)?;
            desc = rest;
            let mut raw = [0; 4];
            raw[..n].copy_from_slice(bytes);
            let val = u32::from_le_bytes(raw);
            match tag & !3 {
                0x04 => page = val,
                0x14 => minimum = val,
                0x24 => maximum = val,
                0x34 | 0x44 | 0x54 | 0x64 => {} // physical bounds and units
                0x74 => width = val,
                0x84 if (1..=255).contains(&val) => id = val as u8,
                0x94 => count = val,
                0x08 => usage = Some(val),
                0x18 => low = Some(val),
                0x28 => high = Some(val),
                0xa0 => {
                    if depth == 0 {
                        keyboard = page == 1 && usage == Some(6) && val == 1;
                        if keyboard && selected.is_some() {
                            return None;
                        }
                    }
                    depth = depth.checked_add(1)?;
                }
                0xc0 if n == 0 => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        if keyboard && fields != 3 {
                            return None;
                        }
                        keyboard = false;
                    }
                }
                0x80 if depth != 0 => {
                    if keyboard {
                        if selected.is_some_and(|s| s != id) || (fields == 0 && ids[id as usize]) {
                            return None;
                        }
                        selected = Some(id);
                        match fields {
                            0 if page == 7
                                && width == 1
                                && count == 8
                                && val == 2
                                && low == Some(224)
                                && high == Some(231)
                                && minimum == 0
                                && maximum == 1 => {}
                            // One bit per usage, with the modifier byte separate.
                            // Require whole bytes, an exact range and no overlap
                            // with the standard modifier usages at 224..231.
                            1 if page == 7
                                && width == 1
                                && (8..=224).contains(&count)
                                && count % 8 == 0
                                && val == 2
                                && low == Some(0)
                                && high == Some(count - 1)
                                && minimum == 0
                                && maximum == 1 =>
                            {
                                bitmap_bytes = (count / 8) as u8;
                                fields = 2;
                            }
                            1 if width.checked_mul(count) == Some(8) && val & 1 == 1 => {}
                            2 if page == 7
                                && width == 8
                                && count == 6
                                && val == 0
                                && low == Some(0)
                                && matches!(high, Some(4..=255))
                                && minimum == 0
                                && maximum >= 4 => {}
                            _ => return None,
                        }
                        fields += 1;
                    } else if selected == Some(id) {
                        return None;
                    }
                    ids[id as usize] = true;
                }
                0x90 | 0xb0 if depth != 0 => {} // output and feature reports
                _ => return None,
            }
            if tag & 12 == 0 {
                usage = None;
                low = None;
                high = None;
            }
        }
        let id = selected?;
        let layout = Self { id, bitmap_bytes };
        if depth != 0
            || fields != 3
            || packet < layout.size() + usize::from(id != 0)
            || (ids[0] && ids[1..].contains(&true))
        {
            return None;
        }
        Some(layout)
    }

    pub(super) fn is_bitmap(self) -> bool {
        self.bitmap_bytes != 0
    }

    fn size(self) -> usize {
        if self.is_bitmap() {
            1 + self.bitmap_bytes as usize
        } else {
            8
        }
    }

    pub(super) fn input(self, data: &[u8]) -> Option<&[u8]> {
        let payload = if self.id == 0 {
            data
        } else {
            data.strip_prefix(&[self.id])?
        };
        payload.get(..self.size())
    }
}
