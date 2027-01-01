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
    pub(super) kind: u32,
    free: Ranges,
}

/// A compatible heap can still be full or unavailable for host mapping.
/// Try each allowed type once, in preference order. Never relax the flags
/// required by the caller or retry a lost device.
fn allocate<T>(
    kinds: &[vk::MemoryType], bits: u32, wishes: &[vk::MemoryPropertyFlags],
    preferred: Option<u32>, mut attempt: impl FnMut(u32) -> Result<T>,
) -> Result<T> {
    // Ordinary resources, without protected or device-coherent features.
    let excluded = vk::MemoryPropertyFlags::PROTECTED | vk::MemoryPropertyFlags::LAZILY_ALLOCATED
        | vk::MemoryPropertyFlags::DEVICE_COHERENT_AMD;
    let mut remaining = bits;
    let mut last = vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    // A previous retry is only a hint. Check the current resource mask
    // and required flags, and retain every other type as a fallback.
    let first = preferred.into_iter().map(|i| (1u32 << i, SHARED[1]));
    for (mask, wish) in first.chain(wishes.iter().map(|&wish| (u32::MAX, wish))) {
        for (i, kind) in kinds.iter().enumerate() {
            if remaining & mask & (1 << i) == 0 || !kind.property_flags.contains(wish)
                || kind.property_flags.intersects(excluded)
            {
                continue;
            }
            remaining &= !(1 << i);
            match attempt(i as u32) {
                Err(e) if e != vk::Result::ERROR_DEVICE_LOST => last = e,
                other => return other,
            }
        }
    }
    Err(last)
}

fn storage<T>(
    card: &Card, need: vk::MemoryRequirements, wishes: &[vk::MemoryPropertyFlags],
    mut use_memory: impl FnMut(vk::DeviceMemory, u32) -> Result<T>,
) -> Result<T> {
    let kinds = &card.kinds.memory_types[..card.kinds.memory_type_count as usize];
    let mut tried = false;
    let shared = wishes == SHARED;
    let preferred = if shared { card.shared_kind.get() } else { None };
    let result = allocate(kinds, need.memory_type_bits, wishes, preferred, |kind| {
        let retry = tried;
        tried = true;
        let info = vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind);
        let mut step = "vkAllocateMemory";
        // SAFETY: the successful block takes ownership. Failed attempts never
        // leave the allocation bound to an object.
        let result = unsafe { card.device.allocate_memory(&info, None) }.and_then(|memory| {
            step = "vkMapMemory";
            use_memory(memory, kind).inspect_err(|_| unsafe { card.device.free_memory(memory, None) })
        });
        if retry && result.is_ok() {
            if shared {
                card.shared_kind.set(Some(kind));
            }
            libsyscall::serial_println!("[vulkan] retry succeeded bytes={} type={} flags={:#x}",
                need.size, kind, kinds[kind as usize].property_flags.as_raw());
        }
        result.inspect_err(|why| {
            let ty = kinds[kind as usize];
            libsyscall::serial_println!("[vulkan] {} result={} bytes={} mask={:#x} type={} flags={:#x} heap={}",
                step, why.as_raw(), need.size, need.memory_type_bits, kind, ty.property_flags.as_raw(), ty.heap_index);
        })
    });
    if !tried {
        libsyscall::serial_println!("[vulkan] no memory type bytes={} mask={:#x} count={}", need.size, need.memory_type_bits, kinds.len());
        for wish in wishes {
            libsyscall::serial_println!("[vulkan] requested flags={:#x}", wish.as_raw());
        }
    }
    result
}

impl Block {
    /// One buffer over the whole memory, visible to the processor.
    pub fn buffer(card: &Card, size: u64, usage: vk::BufferUsageFlags, wishes: &[vk::MemoryPropertyFlags]) -> Result<Self> {
        let d = &card.device;
        // SAFETY: map before binding so a failed map can try another heap
        // without ever rebinding a buffer.
        unsafe {
            let buffer = d.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)
                .inspect_err(|e| libsyscall::serial_println!("[vulkan] vkCreateBuffer bytes={} usage={:#x} result={}", size, usage.as_raw(), e.as_raw()))?;
            let need = d.get_buffer_memory_requirements(buffer);
            let made = storage(card, need, wishes, |memory, kind| {
                let map = d.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?;
                Ok(Self { memory, buffer, map: map.cast(), size, kind, free: Ranges::new(size) })
            }).and_then(|block| {
                if let Err(why) = d.bind_buffer_memory(buffer, block.memory, 0) {
                    libsyscall::serial_println!("[vulkan] vkBindBufferMemory bytes={} type={} result={}", need.size, block.kind, why.as_raw());
                    d.free_memory(block.memory, None);
                    return Err(why);
                }
                Ok(block)
            });
            if made.is_err() {
                d.destroy_buffer(buffer, None);
            }
            made
        }
    }

    fn textures(card: &Card, need: vk::MemoryRequirements) -> Result<Self> {
        storage(card, need, &[vk::MemoryPropertyFlags::DEVICE_LOCAL, vk::MemoryPropertyFlags::empty()], |memory, kind| {
            Ok(Self { memory, buffer: vk::Buffer::null(), map: core::ptr::null_mut(), size: need.size, kind, free: Ranges::new(need.size) })
        })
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
        self.add(Block::textures(card, vk::MemoryRequirements { size: need.size.max(TEXTURES), ..*need })?);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(flags: u32) -> vk::MemoryType {
        vk::MemoryType { property_flags: vk::MemoryPropertyFlags::from_raw(flags), heap_index: 0 }
    }

    #[test]
    fn mapped_buffers_fall_back_once_per_compatible_type() {
        let kinds = [kind(6), kind(7), kind(7), kind(2), kind(7 | 32), kind(7 | 64), kind(7 | 16)];
        for failure in [
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY, vk::Result::ERROR_MEMORY_MAP_FAILED,
            vk::Result::ERROR_INVALID_EXTERNAL_HANDLE, vk::Result::ERROR_OUT_OF_HOST_MEMORY,
            vk::Result::ERROR_INITIALIZATION_FAILED, vk::Result::ERROR_UNKNOWN,
        ] {
            let mut tried = Vec::new();
            let found = allocate(&kinds, 0b11011, &SHARED, None, |i| {
                tried.push(i);
                if i == 1 { Err(failure) } else { Ok(i) }
            });
            assert_eq!(found, Ok(0));
            assert_eq!(tried, [1, 0]);
            let mut calls = 0;
            let failed = allocate(&kinds, 0b1111010, &SHARED, None, |_| {
                calls += 1;
                Err::<(), _>(failure)
            });
            assert_eq!(failed, Err(failure));
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn device_loss_is_final_and_missing_types_never_allocate() {
        let kinds = [kind(6), kind(7)];
        let failed = allocate(&kinds, 3, &SHARED, None, |i| {
            assert_eq!(i, 1);
            Err::<(), _>(vk::Result::ERROR_DEVICE_LOST)
        });
        assert_eq!(failed, Err(vk::Result::ERROR_DEVICE_LOST));
        assert_eq!(allocate::<()>(&kinds, 0, &SHARED, None, |_| unreachable!()), Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY));
    }
}

#[cfg(all(test, feature = "host"))]
mod upload_test;

#[cfg(all(test, feature = "host"))]
mod mapping_tests;
