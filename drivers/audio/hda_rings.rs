// SPDX-License-Identifier: MIT
//! HDA command and response ring controls. All accesses are byte wide.

pub(crate) const REG_CORBCTL: u32 = 0x4c;
pub(crate) const REG_RIRBCTL: u32 = 0x5c;
pub(crate) const REG_RIRBSTS: u32 = 0x5d;
pub(crate) const RING_RUN: u8 = 1 << 1;

/// A latched response interrupt can block the next command ring start.
/// Discard it only after both DMA engines report stopped in the same poll.
pub(crate) fn stop_and_ack(mut read: impl FnMut(u32) -> u8, mut write: impl FnMut(u32, u8)) -> bool {
    write(REG_CORBCTL, 0);
    write(REG_RIRBCTL, 0);
    for _ in 0..1000 {
        let command = read(REG_CORBCTL);
        let response = read(REG_RIRBCTL);
        if (command | response) & RING_RUN == 0 {
            write(REG_RIRBSTS, 0x05);
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Only one solicited reply per codec may be outstanding. RIRB entries
/// identify the codec but not the verb. After a timeout, retire that reply
/// before sending another verb to the same codec, or wait for link reset.
#[derive(Default)]
pub(crate) struct Replies {
    late: u16,
}

impl Replies {
    fn solicited(&mut self, extended: u32) -> Option<u8> {
        if extended & 0x10 != 0 {
            return None;
        }
        let source = (extended & 15) as u8;
        self.late &= !(1 << source);
        Some(source)
    }

    pub(crate) fn exchange<T>(
        &mut self,
        link: &mut T,
        codec: u8,
        send: impl FnOnce(&mut T) -> bool,
        mut next: impl FnMut(&mut T) -> Option<(u32, u32)>,
    ) -> Option<u32> {
        let bit = 1u16 << codec;
        if self.late & bit != 0 {
            // One look per attempt. A silent codec must not repeatedly
            // consume the entire polling budget under the controller lock.
            let (_, extended) = next(link)?;
            if self.solicited(extended) != Some(codec) {
                return None;
            }
        }
        if !send(link) {
            return None;
        }
        for _ in 0..100_000 {
            if let Some((value, extended)) = next(link) {
                if self.solicited(extended) == Some(codec) {
                    return Some(value);
                }
            }
            core::hint::spin_loop();
        }
        self.late |= bit;
        None
    }
}
