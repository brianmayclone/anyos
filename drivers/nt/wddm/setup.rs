// SPDX-License-Identifier: MIT
//! Asks a driver how the memory of its card is made. Nothing it says is used
//! before it is checked.
use super::memory::{
    abi::{mode, query, Level, MmuCaps, PhysicalAdapter, Query, Segment, Segments},
    heap::Heap,
    residency, tables, Error, Result,
};
use alloc::{vec, vec::Vec};
use core::mem::size_of;

/// DXGK_SEGMENTFLAGS
const APERTURE: u32 = 1 << 0;
const PROCESSOR: u32 = 1 << 2;
const LARGE_PAGES: u32 = 1 << 11;
const WINDOW: u32 = 1 << 13;
/// An entry of a page table has five bits for a segment, and 0 is the computer.
const MOST_SEGMENTS: u32 = 31;
const MOST_LEVELS: u32 = 6;
/// DXGK_MAX_ASYMETRICAL_PROCESSING_NODES
const MOST_NODES: u16 = 64;

pub struct Card {
    pub segments: Vec<Segment>,
    /// The leaf level first
    pub levels: Vec<Level>,
    pub mmu: MmuCaps,
    /// About paging buffers. The list in it is gone.
    pub paging: Segments,
    /// Parts of the card that work on their own, and the one that moves memory
    pub nodes: u16,
    pub paging_node: u16,
}

/// `ask` is DxgkDdiQueryAdapterInfo and returns its status.
pub fn discover(mut ask: impl FnMut(&Query) -> u32) -> Result<Card> {
    // Nothing of DXGK_DRIVERCAPS is used yet. But Windows always asks for it, and AMD's
    // driver takes no work before. Newer systems have a longer one than the driver
    // knows, so any length does that is enough. A driver may also refuse.
    let _ = put(&mut ask, query::DRIVER_CAPS, &0u32, &mut [0u64; 128]);
    let mut mmu = MmuCaps::default();
    put(&mut ask, query::GPU_MMU_CAPS, &0u32, &mut mmu)?;
    if !(2..=MOST_LEVELS).contains(&mmu.levels) || !(24..=57).contains(&mmu.address_bits) || mmu.update_mode > 2 {
        return Err(Error::Invalid);
    }

    let mut paging = Segments::default();
    put(&mut ask, query::SEGMENTS, &0u32, &mut paging)?;
    let count = paging.count;
    let stride = if paging.stride == 0 { size_of::<Segment>() as u64 } else { paging.stride };
    if !(1..=MOST_SEGMENTS).contains(&count) || !(size_of::<Segment>() as u64..=4096).contains(&stride) || stride % 8 != 0 {
        return Err(Error::Invalid);
    }
    let mut list = vec![0u64; count as usize * stride as usize / 8];
    paging = Segments { count, list: list.as_mut_ptr() as u64, stride, ..Default::default() };
    put(&mut ask, query::SEGMENTS, &0u32, &mut paging)?;
    if paging.count != count || paging.stride != stride {
        return Err(Error::Invalid);
    }
    paging.list = 0;
    let segments: Vec<Segment> = list
        .chunks_exact(stride as usize / 8)
        // Large enough, aligned, and any bits make a valid structure.
        .map(|words| unsafe { words.as_ptr().cast::<Segment>().read() })
        .collect();
    // Holes and pictures of the firmware are not handled yet.
    let protected = |s: &Segment| {
        let end = s.protected_start.checked_add(s.protected_size);
        s.protected_size == 0 || (s.protected_start % 4096 == 0 && end.is_some_and(|end| end <= s.size & !4095))
    };
    let plain = |s: &Segment| s.size != 0 && s.invalid_ranges == 0 && protected(s) && s.firmware_ranges == 0;
    let known = |index: Option<u32>| index.map_or(true, |i| i < count);
    if !segments.iter().all(plain) || !known(paging.paging_segment.index()) || paging.paging_bytes == 0 {
        return Err(Error::Invalid);
    }

    let mut levels = Vec::new();
    for index in 0..mmu.levels {
        let mut level = Level::default();
        // DXGK_QUERYPAGETABLELEVELDESCIN has two short numbers: level and adapter.
        put(&mut ask, query::PAGE_TABLE_LEVEL, &[index as u16, 0], &mut level)?;
        // In an aperture they are single pages of the computer. Only the processor
        // writes those.
        let computer = mmu.update_mode == mode::PROCESSOR && level.bytes == 4096 && level.align <= 4096;
        let fits = |i: &u32| *i < count && (segments[*i as usize].flags & APERTURE == 0 || computer);
        let place = level.segment.index().filter(fits);
        if place.is_none() || level.bytes % 4096 != 0 || (level.align != 0 && !level.align.is_power_of_two()) {
            return Err(Error::Invalid);
        }
        levels.push(level);
    }
    let mut adapter = PhysicalAdapter::default();
    put(&mut ask, query::PHYSICAL_ADAPTER, &0u32, &mut adapter)?;
    let PhysicalAdapter { nodes, paging_node, .. } = adapter;
    if !(1..=MOST_NODES).contains(&nodes) || paging_node >= nodes {
        return Err(Error::Invalid);
    }
    let card = Card { segments, levels, mmu, paging, nodes, paging_node };
    // The widths have to fit together. The place does not matter for that.
    tables::Tables::new(&card.tables(), mmu.address_bits, tables::Place { segment: 0, offset: 0 })?;
    Ok(card)
}

impl Segment {
    pub fn aperture(&self) -> bool {
        self.flags & APERTURE != 0
    }
    /// What lies here begins and ends at such a boundary.
    pub fn step(&self) -> u64 {
        if self.flags & LARGE_PAGES != 0 { 64 * 1024 } else { 4096 }
    }
    pub fn seen_by_processor(&self) -> bool {
        self.flags & PROCESSOR != 0 && self.cpu != 0
    }
    /// The addresses of the computer in which the driver shows parts of it on demand:
    /// start and length. Never both this and `seen_by_processor`.
    pub fn window(&self) -> Option<(u64, u64)> {
        let there = self.flags & (WINDOW | PROCESSOR) == WINDOW && self.cpu != 0 && self.window_pages != 0;
        let bytes = u64::from(self.window_pages) * self.step();
        (there && self.cpu.checked_add(bytes).is_some()).then_some((self.cpu, bytes))
    }
}

impl Card {
    pub fn tables(&self) -> Vec<tables::Level> {
        self.levels.iter().map(|l| tables::Level { index_bits: l.index_bits, bytes: l.bytes.into() }).collect()
    }

    /// The segment for the page tables of the system, if the processor does not see the
    /// one for programs.
    pub fn tables_apart(&self) -> Result<Option<u32>> {
        let seen = |i: u32| self.segments.get(i as usize).is_some_and(|s| s.seen_by_processor() || s.window().is_some());
        let first = self.levels[0].segment.index().ok_or(Error::Invalid)?;
        if seen(first) || self.segments[first as usize].aperture() {
            return Ok(None);
        }
        let other = self.levels[0].paging_segment.index().filter(|i| seen(*i) && !self.segments[*i as usize].aperture());
        let same = self.levels.iter().all(|l| l.paging_segment.index() == other);
        // Nobody but the processor would write them, or nobody the first ones.
        if other.is_none() || !same || self.mmu.update_mode == mode::PROCESSOR {
            return Err(Error::Invalid);
        }
        Ok(other)
    }

    pub fn memory(&self) -> residency::Memory {
        let segment = |s: &Segment| {
            let mut heap = Heap::new(s.size);
            if s.protected_size != 0 {
                // Kept for protected video. `discover` has checked that it lies inside.
                let done = heap.claim(s.protected_start, s.protected_size);
                debug_assert!(done.is_ok());
            }
            residency::Segment { heap, aperture: s.aperture() }
        };
        residency::Memory::new(self.segments.iter().map(segment).collect())
    }
}

fn put<I, O>(ask: &mut impl FnMut(&Query) -> u32, kind: u32, input: &I, output: &mut O) -> Result<()> {
    let status = ask(&Query {
        kind,
        input: input as *const I as u64,
        input_bytes: size_of::<I>() as u32,
        output: output as *mut O as u64,
        output_bytes: size_of::<O>() as u32,
        flags: 0,
        process: 0,
    });
    if status == 0 { Ok(()) } else { Err(Error::Invalid) }
}
