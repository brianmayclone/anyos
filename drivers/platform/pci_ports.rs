// SPDX-License-Identifier: MIT
//! I/O range reserved by firmware for one PCI Express slot. All functions
//! added together share the cursor. Removing the card releases the window.
#[derive(Clone, Copy)]
pub(super) struct Ports {
    next: u32,
    end: u32,
}

impl Ports {
    pub(super) fn new(command: u32, control: u32, window: u32, upper: u32) -> Self {
        let base = (window & 0xf0) << 8;
        let end = (window & 0xf000) + 0x1000;
        // The limit is inclusive. A 32-bit bridge can still route x86
        // ports if both upper words are zero. ISA forwarding leaves holes.
        let supported = match window & 0x0f0f {
            0 => true,
            0x0101 => upper == 0,
            _ => false,
        };
        if command == 0xffff || command & 1 == 0 || control & 4 != 0 || !supported || base == 0 {
            return Self { next: 0, end: 0 };
        }
        Self { next: base, end }
    }

    pub(super) fn inventory(&mut self, header: u8, cached: &[u32; 6], read: impl Fn(u8) -> u32) {
        // The device inventory caches BARs only for type 0.
        match header & 0x7f {
            0 => self.exclude(cached),
            1 => self.exclude(&[read(0x10), read(0x14)]),
            _ => {}
        }
    }

    // Do not resize a running function to find the extent of its BAR.
    // Natural alignment bounds the possible extent even for a BAR which
    // starts below the slot. Leave the window alone on a possible overlap.
    pub(super) fn exclude(&mut self, bars: &[u32]) {
        let mut words = bars.iter();
        while let Some(&bar) = words.next() {
            if bar & 7 == 4 {
                words.next();
            } else if bar & 1 != 0 {
                let base = bar & !3;
                let maximum = base & base.wrapping_neg();
                if base != 0 && base < self.end && base + maximum > self.next {
                    self.end = 0;
                    return;
                }
            }
        }
    }

    // Port decoding is enabled for the whole function. Never publish a
    // mix of assigned and unassigned ports. A memory-only driver can
    // still use a function whose port BARs are all unassigned.
    pub(super) fn assign(
        &mut self,
        mask: u32,
        assigned: &mut Option<bool>,
        mut access: impl FnMut(Option<u32>) -> u32,
    ) -> bool {
        let base = self.take(mask);
        if *assigned.get_or_insert(base.is_some()) != base.is_some() {
            access(Some(0));
            return false;
        }
        let Some(base) = base else {
            access(Some(0));
            return access(None) == 1;
        };
        let bar = u32::from(base) | 1;
        access(Some(bar));
        if access(None) != bar {
            access(Some(0));
            return false;
        }
        true
    }

    pub(super) fn take(&mut self, mask: u32) -> Option<u16> {
        if mask & 3 != 1 || !matches!(mask >> 16, 0 | 0xffff) {
            return None;
        }
        let bytes = 0x10000 - (mask & 0xfffc);
        if !bytes.is_power_of_two() {
            return None;
        }
        let base = self.next.checked_next_multiple_of(bytes)?;
        if base + bytes > self.end {
            return None;
        }
        self.next = base + bytes;
        Some(base as u16)
    }
}
