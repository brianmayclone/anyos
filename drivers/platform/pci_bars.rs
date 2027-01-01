// SPDX-License-Identifier: MIT
//! Assign one slot's firmware windows to the functions of an inserted card.
use super::pci_ports::Ports;
use alloc::vec::Vec;

/// Address ranges of the bridge: ordinary and prefetchable memory
#[derive(Clone, Copy)]
pub(super) struct Ranges(pub(super) [(u64, u64); 2]);
impl Ranges {
    fn take(&mut self, bytes: u64, wide: bool, prefetch: bool) -> Option<u64> {
        // Prefetchable registers prefer their range but work in the other.
        let order: &[usize] = if prefetch { &[1, 0] } else { &[0] };
        for i in order {
            let (next, end) = self.0[*i];
            let at = next.checked_next_multiple_of(bytes)?;
            let after = at.checked_add(bytes)?;
            if next < end && after <= end && (wide || after <= 1 << 32) {
                self.0[*i].0 = after;
                return Some(at);
            }
        }
        None
    }
}

// Decoding remains off on failure. Only a complete function reserves space.
pub(super) fn assign(
    memory: &mut Ranges,
    io: &mut Ports,
    mut access: impl FnMut(u8, Option<u32>) -> u32,
) -> bool {
    let (mut ranges, mut ports) = (*memory, *io);
    let mut assigned = None;
    let mut wanted = Vec::new();
    let mut offset = 0x10u8;
    while offset < 0x28 {
        access(offset, Some(u32::MAX));
        let low = access(offset, None);
        let wide = low & 7 == 4 && offset < 0x24;
        if low & 1 != 0 {
            if !ports.assign(low, &mut assigned, |value| access(offset, value)) {
                return false;
            }
        } else if low != 0 {
            let mut mask = u64::from(low & !15) | 0xffff_ffff_0000_0000;
            if wide {
                access(offset + 4, Some(u32::MAX));
                mask = u64::from(low & !15) | u64::from(access(offset + 4, None)) << 32;
            }
            wanted.push(((!mask).wrapping_add(1), offset, wide, low & 8 != 0));
        } else {
            access(offset, Some(0));
        }
        offset += if wide { 8 } else { 4 };
    }
    // Large ones first, so that nothing is lost to alignment
    wanted.sort_by(|a, b| b.0.cmp(&a.0));
    for (bytes, offset, wide, prefetch) in wanted {
        let Some(at) = ranges.take(bytes.max(4096), wide, prefetch) else { return false };
        access(offset, Some(at as u32));
        if wide {
            access(offset + 4, Some((at >> 32) as u32));
        }
        // Verify the address after both halves have been programmed.
        // The low nibble describes the BAR and is not part of the address.
        if access(offset, None) & !15 != at as u32
            || (wide && access(offset + 4, None) != (at >> 32) as u32)
        {
            return false;
        }
    }
    *memory = ranges;
    *io = ports;
    true
}
