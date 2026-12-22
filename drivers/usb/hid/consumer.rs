// SPDX-License-Identifier: MIT
//! Volume keys of USB keyboards. They come as reports of the consumer page,
//! often on a second interface: a list of pressed usages or a bit for each.
use alloc::vec::Vec;

/// Usage of the consumer page and the extended scancode of the same key
const KEYS: [(u16, u8); 3] = [(0xe9, 0x30), (0xea, 0x2e), (0xe2, 0x20)];

struct Field {
    id: u8,
    /// First bit behind the report number
    start: u32,
    width: u32,
    count: u32,
    /// Usage of the first bit, or none for a list of usages
    first: Option<u16>,
    /// Smallest value of a list and the usage that it stands for
    base: (u32, u16),
}
pub(super) struct Report {
    fields: Vec<Field>,
    /// Keys that are down, by their position in the table
    down: u8,
}
fn bits(data: &[u8], start: u32, width: u32) -> Option<u32> {
    let mut value = 0;
    for i in 0..width {
        let at = start + i;
        let byte = data.get(at as usize / 8)?;
        value |= u32::from(byte >> (at % 8) & 1) << i;
    }
    Some(value)
}
impl Report {
    pub(super) fn parse(mut desc: &[u8]) -> Option<Self> {
        let mut fields = Vec::new();
        let (mut page, mut id, mut width, mut count, mut minimum) = (0u32, 0u8, 0u32, 0u32, 0u32);
        let mut stack = Vec::new();
        let mut usages: Vec<u32> = Vec::new();
        let mut low = None;
        let mut high = None;
        let (mut depth, mut consumer) = (0u32, false);
        // Bits used so far, for each report number
        let mut used = [0u32; 256];
        while let Some((&tag, tail)) = desc.split_first() {
            if tag == 0xfe {
                return None;
            }
            let n = [0, 1, 2, 4][usize::from(tag & 3)];
            let (bytes, rest) = tail.split_at_checked(n)?;
            desc = rest;
            let mut raw = [0; 4];
            raw[..n].copy_from_slice(bytes);
            let value = u32::from_le_bytes(raw);
            match tag & !3 {
                0x04 => page = value,
                0x14 => minimum = value,
                0x74 => width = value,
                0x84 => id = value as u8,
                0x94 => count = value,
                0xa4 => stack.push((page, id, width, count, minimum)),
                0xb4 => (page, id, width, count, minimum) = stack.pop()?,
                0x08 if usages.len() < 64 => usages.push(value),
                0x18 => low = Some(value),
                0x28 => high = Some(value),
                0xa0 => {
                    if depth == 0 {
                        consumer = page == 0x0c && usages.first() == Some(&1);
                    }
                    depth += 1;
                }
                0xc0 => depth = depth.checked_sub(1)?,
                0x80 => {
                    let start = used[usize::from(id)];
                    let size = width.checked_mul(count).filter(|s| *s <= 8192)?;
                    used[usize::from(id)] = start.checked_add(size)?;
                    let own = consumer && page == 0x0c && value & 1 == 0;
                    if own && value & 2 == 0 && width <= 16 {
                        let first = low.or(usages.first().copied()).unwrap_or(0) as u16;
                        fields.push(Field { id, start, width, count, first: None, base: (minimum, first) });
                    } else if own && width == 1 {
                        // Usages by name, or a range of them
                        let range = low.zip(high).map(|(l, h)| (l..=h).take(count as usize).collect());
                        let names: Vec<u32> = range.unwrap_or_else(|| usages.clone());
                        for (i, usage) in names.iter().take(count as usize).enumerate() {
                            let start = start + i as u32;
                            let first = Some(*usage as u16);
                            fields.push(Field { id, start, width: 1, count: 1, first, base: (0, 0) });
                        }
                    }
                }
                _ => {}
            }
            // Main items end the list of usages.
            if tag & 12 == 0 {
                usages.clear();
                (low, high) = (None, None);
            }
        }
        // A list may name any usage. A bit has to be one of the keys.
        fields.retain(|f| f.first.is_none_or(|u| KEYS.iter().any(|k| k.0 == u)));
        (depth == 0 && !fields.is_empty()).then_some(Self { fields, down: 0 })
    }
    /// Extended scancodes for what changed with this report
    pub(super) fn input(&mut self, data: &[u8], mut emit: impl FnMut(u8)) {
        let numbered = self.fields.iter().any(|f| f.id != 0);
        let (id, body) = match data.split_first() {
            Some((id, body)) if numbered => (*id, body),
            _ => (0, data),
        };
        if !self.fields.iter().any(|f| f.id == id) {
            return;
        }
        let mut down = 0;
        for f in self.fields.iter().filter(|f| f.id == id) {
            for i in 0..f.count {
                let Some(value) = bits(body, f.start + i * f.width, f.width) else { return };
                let usage = match f.first {
                    Some(usage) if value != 0 => usage,
                    None if value >= f.base.0 => ((value - f.base.0) as u16).wrapping_add(f.base.1),
                    _ => continue,
                };
                if let Some(k) = KEYS.iter().position(|k| k.0 == usage) {
                    down |= 1 << k;
                }
            }
        }
        let changed = self.down ^ down;
        self.down = down;
        for (i, (_, code)) in KEYS.iter().enumerate().filter(|(i, _)| changed >> i & 1 != 0) {
            emit(if down >> i & 1 != 0 { *code } else { code | 0x80 });
        }
    }
    pub(super) fn release(&mut self, mut emit: impl FnMut(u8)) {
        for (i, (_, code)) in KEYS.iter().enumerate() {
            if self.down >> i & 1 != 0 {
                emit(code | 0x80);
            }
        }
        self.down = 0;
    }
}
