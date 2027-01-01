// SPDX-License-Identifier: MIT
//! Where the processor sees memory of the card. Some cards show all of it. Others
//! have a range of addresses (the CPU host aperture) in which the driver shows the
//! parts that are asked for, page by page in the size of the segment.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{
            abi::{MapWindow, UnmapWindow},
            heap::Heap,
            up,
        },
        setup::Card,
    },
    driver_status, Ground, Result, INVALID,
};
use alloc::vec::Vec;

/// For each segment the free part of its range, if it has one
pub(super) struct Windows(Vec<Option<Heap>>);

/// What of a segment is seen, and where: `physical` is an address of the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) segment: u32,
    pub(super) offset: u64,
    pub(super) bytes: u64,
    pub(super) physical: u64,
}

impl Windows {
    pub(super) fn new(card: &Card) -> Self {
        Self(card.segments.iter().map(|s| s.window().map(|(_, bytes)| Heap::new(bytes))).collect())
    }

    /// `allocation` is the driver's name for it, or 0 for page tables.
    pub(super) fn open(
        &mut self, ground: &impl Ground, adapter: u64, card: &Card, allocation: u64,
        (segment, offset, bytes): (u32, u64, u64),
    ) -> Result<Shown> {
        let about = card.segments.get(segment as usize).ok_or(INVALID)?;
        if about.seen_by_processor() {
            let physical = about.cpu.checked_add(offset).ok_or(INVALID)?;
            return Ok(Shown { segment, offset, bytes, physical });
        }
        let (start, _) = about.window().ok_or(INVALID)?;
        let heap = self.0[segment as usize].as_mut().ok_or(INVALID)?;
        let step = about.step();
        let before = offset % step;
        let size = up(before + bytes, step).ok_or(INVALID)?;
        let at = heap.take(size, step)?;
        let shown = Shown { segment, offset, bytes, physical: start + at + before };
        if let Err(why) = show(ground, adapter, card, allocation, &shown) {
            // Nothing was handed out, and the next one shows something else there.
            heap.give(at, size)?;
            return Err(why);
        }
        Ok(shown)
    }

    /// Only when nobody looks there any more
    pub(super) fn close(&mut self, ground: &impl Ground, adapter: u64, card: &Card, shown: &Shown) {
        let Some(heap) = self.0.get_mut(shown.segment as usize).and_then(|h| h.as_mut()) else { return };
        let Some((at, size, step)) = part(card, shown) else { return };
        let window = pages(at, size, step);
        let mut wish = UnmapWindow {
            count: window.len() as u64, window: window.as_ptr() as u64, segment: shown.segment as u16 + 1, adapter: 0,
        };
        // If the driver fails, these addresses are never used again.
        if ground.call(Function::UnmapCpuHostAperture, adapter, &raw mut wish as u64) == 0 {
            let done = heap.give(at, size);
            debug_assert!(done.is_ok());
        }
    }
}

/// Lets the driver show it, also once more after a reset.
pub(super) fn show(ground: &impl Ground, adapter: u64, card: &Card, allocation: u64, shown: &Shown) -> Result<()> {
    let Some((at, size, step)) = part(card, shown) else { return Ok(()) };
    let window = pages(at, size, step);
    let first = shown.offset / step;
    let memory: Vec<u64> = (first..first + window.len() as u64).collect();
    let mut wish = MapWindow {
        allocation,
        segment: shown.segment as u16 + 1,
        adapter: 0,
        count: memory.len() as u64,
        window: window.as_ptr() as u64,
        memory: memory.as_ptr() as u64,
    };
    driver_status(ground.call(Function::MapCpuHostAperture, adapter, &raw mut wish as u64))
}

/// Start and length in the range of addresses, and the size of its pages. None: all
/// of the segment is seen anyway.
fn part(card: &Card, shown: &Shown) -> Option<(u64, u64, u64)> {
    let about = card.segments.get(shown.segment as usize)?;
    let (start, _) = about.window()?;
    let step = about.step();
    let before = shown.offset % step;
    Some((shown.physical - start - before, up(before + shown.bytes, step)?, step))
}

fn pages(at: u64, size: u64, step: u64) -> Vec<u32> {
    (at / step..(at + size) / step).map(|page| page as u32).collect()
}
