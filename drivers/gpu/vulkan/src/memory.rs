// SPDX-License-Identifier: MIT
//! Memory of the device in large blocks, from which buffers and textures get
//! their parts. A mesh therefore costs a copy but no call to the device.

use alloc::vec;
use alloc::vec::Vec;
use ash::vk;

use crate::device::{Card, Result};

/// A part of a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub block: u32,
    pub at: u64,
    pub size: u64,
}

/// The free parts of a block, sorted and never adjacent.
pub struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    pub fn new(size: u64) -> Self {
        Self(vec![(0, size)])
    }

    pub fn take(&mut self, size: u64, align: u64) -> Option<u64> {
        let (i, at) = self.0.iter().enumerate().find_map(|(i, &(start, length))| {
            let at = start.next_multiple_of(align);
            (at + size <= start + length).then_some((i, at))
        })?;
        let (start, length) = self.0[i];
        let (before, after) = (at - start, start + length - at - size);
        match (before, after) {
            (0, 0) => { self.0.remove(i); }
            (0, _) => self.0[i] = (at + size, after),
            (_, 0) => self.0[i] = (start, before),
            _ => {
                self.0[i] = (start, before);
                self.0.insert(i + 1, (at + size, after));
            }
        }
        Some(at)
    }

    pub fn give(&mut self, at: u64, size: u64) {
        let i = self.0.partition_point(|r| r.0 < at);
        let joins_next = self.0.get(i).is_some_and(|r| at + size == r.0);
        let joins_last = i > 0 && self.0[i - 1].0 + self.0[i - 1].1 == at;
        match (joins_last, joins_next) {
            (true, true) => {
                self.0[i - 1].1 += size + self.0[i].1;
                self.0.remove(i);
            }
            (true, false) => self.0[i - 1].1 += size,
            (false, true) => self.0[i] = (at, size + self.0[i].1),
            (false, false) => self.0.insert(i, (at, size)),
        }
    }

    pub fn all_free(&self, size: u64) -> bool {
        self.0 == [(0, size)]
    }
}

pub struct Block {
    memory: vk::DeviceMemory,
    /// For blocks of a pool of buffers.
    pub buffer: vk::Buffer,
    pub map: *mut u8,
    size: u64,
    kind: u32,
    free: Ranges,
}

impl Block {
    /// One buffer over the whole memory, visible to the processor.
    pub fn buffer(card: &Card, size: u64, usage: vk::BufferUsageFlags, wishes: &[vk::MemoryPropertyFlags]) -> Result<Self> {
        let d = &card.device;
        // SAFETY: every object is used after its creation and destroyed on failure.
        unsafe {
            let buffer = d.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)?;
            let need = d.get_buffer_memory_requirements(buffer);
            let made = card.memory_kind(need.memory_type_bits, wishes).and_then(|kind| {
                let memory = d.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind), None)?;
                let map = d.bind_buffer_memory(buffer, memory, 0)
                    .and_then(|()| d.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()));
                match map {
                    Ok(map) => Ok(Self { memory, buffer, map: map.cast(), size, kind, free: Ranges::new(size) }),
                    Err(why) => {
                        d.free_memory(memory, None);
                        Err(why)
                    }
                }
            });
            if made.is_err() {
                d.destroy_buffer(buffer, None);
            }
            made
        }
    }

    fn textures(card: &Card, size: u64, kind: u32) -> Result<Self> {
        let info = vk::MemoryAllocateInfo::default().allocation_size(size).memory_type_index(kind);
        let memory = unsafe { card.device.allocate_memory(&info, None)? };
        Ok(Self { memory, buffer: vk::Buffer::null(), map: core::ptr::null_mut(), size, kind, free: Ranges::new(size) })
    }

    pub fn destroy(&self, card: &Card) {
        unsafe {
            card.device.destroy_buffer(self.buffer, None);
            card.device.free_memory(self.memory, None);
        }
    }

    pub fn whole(&self) -> vk::MappedMemoryRange<'static> {
        vk::MappedMemoryRange::default().memory(self.memory).size(vk::WHOLE_SIZE)
    }
}

/// Meshes the processor writes and the device reads, on the card if it can.
pub const SHARED: [vk::MemoryPropertyFlags; 2] = [
    vk::MemoryPropertyFlags::from_raw(1 | 2 | 4), // on the device, visible, coherent
    vk::MemoryPropertyFlags::from_raw(2 | 4),
];

#[derive(Default)]
pub struct Pool {
    blocks: Vec<Option<Block>>,
}

const BUFFERS: u64 = 16 << 20;
const TEXTURES: u64 = 32 << 20;

impl Pool {
    fn place(&mut self, size: u64, align: u64, fits: impl Fn(&Block) -> bool) -> Option<Span> {
        self.blocks.iter_mut().enumerate().find_map(|(i, block)| {
            let block = block.as_mut().filter(|b| fits(b))?;
            block.free.take(size, align).map(|at| Span { block: i as u32, at, size })
        })
    }

    fn add(&mut self, block: Block) {
        match self.blocks.iter_mut().find(|b| b.is_none()) {
            Some(empty) => *empty = Some(block),
            None => self.blocks.push(Some(block)),
        }
    }

    pub fn mesh(&mut self, card: &Card, size: u64) -> Result<Span> {
        const ALIGN: u64 = 16;
        let size = size.next_multiple_of(ALIGN);
        if let Some(span) = self.place(size, ALIGN, |_| true) {
            return Ok(span);
        }
        let usage = vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER;
        self.add(Block::buffer(card, size.max(BUFFERS), usage, &SHARED)?);
        self.place(size, ALIGN, |_| true).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
    }

    pub fn texture(&mut self, card: &Card, need: &vk::MemoryRequirements) -> Result<Span> {
        let fits = |b: &Block| need.memory_type_bits >> b.kind & 1 != 0;
        if let Some(span) = self.place(need.size, need.alignment, fits) {
            return Ok(span);
        }
        let kind = card.memory_kind(need.memory_type_bits, &[vk::MemoryPropertyFlags::DEVICE_LOCAL, vk::MemoryPropertyFlags::empty()])?;
        self.add(Block::textures(card, need.size.max(TEXTURES), kind)?);
        self.place(need.size, need.alignment, fits).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
    }

    pub fn memory(&self, span: Span) -> vk::DeviceMemory {
        self.blocks[span.block as usize].as_ref().map_or(vk::DeviceMemory::null(), |b| b.memory)
    }

    pub fn buffer(&self, span: Span) -> (vk::Buffer, *mut u8) {
        let block = self.blocks[span.block as usize].as_ref();
        // SAFETY: the span lies within the block.
        block.map_or((vk::Buffer::null(), core::ptr::null_mut()), |b| (b.buffer, unsafe { b.map.add(span.at as usize) }))
    }

    /// The device must no longer use the part. One empty block stays, so that
    /// a program at the edge does not get and return it again and again.
    pub fn give(&mut self, card: &Card, span: Span) {
        let Some(block) = self.blocks[span.block as usize].as_mut() else { return };
        block.free.give(span.at, span.size);
        let empty = |b: &Block| b.free.all_free(b.size);
        if empty(block) && self.blocks.iter().flatten().filter(|b| empty(b)).count() > 1 {
            if let Some(block) = self.blocks[span.block as usize].take() {
                block.destroy(card);
            }
        }
    }

    pub fn destroy(&mut self, card: &Card) {
        for block in self.blocks.drain(..).flatten() {
            block.destroy(card);
        }
    }
}
