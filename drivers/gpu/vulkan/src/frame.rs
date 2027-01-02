// SPDX-License-Identifier: MIT
//! One turn of the device: its commands, the data that only these need, and
//! what may go away once they are done.

use alloc::vec::Vec;
use ash::vk;

use crate::device::{only, Card, Result};
use crate::memory::{Block, Span, SHARED};
use crate::Gl;

pub const TURNS: usize = 3;
/// Largest block of uniforms, see MAX_UNIFORM_SLOTS of libgl.
pub const UNIFORM_BYTES: u64 = 128 * 16;
pub const CHUNK: u64 = 4 << 20;
/// After so many of them the device should start.
const FULL: usize = 4;
/// After so many copies into textures too, however small they are, so that no submission
/// holds thousands of them.
pub(crate) const COPIES: u32 = 128;
const PATIENCE: u64 = 10_000_000_000;

/// Only turn zero holds the totals, shared across all three turns of this
/// driver instance. No global counters survive closing and reopening a card.
#[cfg(all(feature = "desktop-proof", not(feature = "host")))]
#[derive(Default)]
pub(crate) struct Readbacks {
    since: Option<u32>,
    calls: u64,
    bytes: u64,
    copies: u64,
    allocations: u64,
    pub(crate) targets: u64,
    chunks: u64,
    prepare: u64,
    submit: u64,
    wait: u64,
    longest: u32,
    invalidate: u64,
    copy: u64,
    // Independent of the five fetch phases. A turn renewed inside fetch
    // also contributes to prepare, so do not sum this with those phases.
    renew_wait: u64,
}

#[cfg(all(feature = "desktop-proof", not(feature = "host")))]
impl Readbacks {
    fn record(&mut self, times: [u32; 6], bytes: u64, allocated: bool, copied: bool) {
        let [start, submit, wait, invalidate, copy, end] = times;
        let elapsed = end.wrapping_sub(*self.since.get_or_insert(start));
        let waited = invalidate.wrapping_sub(wait);
        self.calls += 1;
        self.bytes += bytes;
        self.copies += u64::from(copied);
        self.allocations += u64::from(allocated);
        self.prepare += u64::from(submit.wrapping_sub(start));
        self.submit += u64::from(wait.wrapping_sub(submit));
        self.wait += u64::from(waited);
        self.longest = self.longest.max(waited);
        self.invalidate += u64::from(copy.wrapping_sub(invalidate));
        self.copy += u64::from(end.wrapping_sub(copy));
        if elapsed >= 30_000 {
            // Write once to keep other threads' reports out of this line.
            libsyscall::write_bytes(alloc::format!(
                concat!("VULKAN_READBACK tid={} elapsed_ms={} calls={} bytes={} copies={} allocations={} targets={} chunks={} ",
                    "pre_submit_ms={} submit_ms={} wait_ms={} max_wait_ms={} invalidate_ms={} copy_ms={} renew_wait_ms={}\n"),
                libsyscall::get_tid(), elapsed, self.calls, self.bytes, self.copies, self.allocations, self.targets, self.chunks,
                self.prepare, self.submit, self.wait, self.longest, self.invalidate, self.copy, self.renew_wait,
            ).as_bytes());
            *self = Self { since: Some(end), ..Self::default() };
        }
    }
}

pub enum Trash {
    Mesh(Span),
    Image(vk::Image, vk::ImageView, Span),
    View(vk::ImageView),
    Frame(vk::Framebuffer),
    Set(vk::DescriptorPool, vk::DescriptorSet),
    Shader(vk::ShaderModule),
    Pipeline(vk::Pipeline),
}

/// Data that the commands of one turn read, handed out from front to back.
struct Chunk {
    block: Block,
    size: u64,
    uniforms: vk::DescriptorSet,
    pool: vk::DescriptorPool,
}

/// A place in a chunk that the caller fills right away.
#[derive(Clone, Copy)]
pub struct Piece {
    pub buffer: vk::Buffer,
    pub at: u64,
    pub map: *mut u8,
    pub uniforms: vk::DescriptorSet,
}

#[derive(PartialEq, Eq)]
enum Fence {
    Ready,
    Pending,
    Complete,
}

pub struct Turn {
    pool: vk::CommandPool,
    /// Uploads that no earlier command of the turn waits for, then the rest.
    early: vk::CommandBuffer,
    main: vk::CommandBuffer,
    done: vk::Fence,
    fence: Fence,
    has_early: bool,
    chunks: Vec<Chunk>,
    chunk: usize,
    used: u64,
    /// Copies into textures so far.
    pub(crate) copies: u32,
    trash: Vec<Trash>,
    /// For pictures that go back to the processor.
    back: Option<Block>,
    back_size: u64,
    #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
    pub(crate) readbacks: Readbacks,
}

impl Turn {
    pub fn new(card: &Card) -> Result<Self> {
        let d = &card.device;
        // SAFETY: plain creation, `close` of the driver destroys the pool.
        unsafe {
            let pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(card.family)
                .flags(vk::CommandPoolCreateFlags::TRANSIENT), None)?;
            let lists = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(2))?;
            let done = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            Ok(Self {
                pool, early: lists[0], main: lists[1], done, fence: Fence::Ready, has_early: false,
                chunks: Vec::new(), chunk: 0, used: 0, copies: 0, trash: Vec::new(), back: None, back_size: 0,
                #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
                readbacks: Readbacks::default(),
            })
        }
    }

    pub fn destroy(&mut self, card: &Card) {
        for chunk in &self.chunks {
            chunk.block.destroy(card);
        }
        if let Some(block) = &self.back {
            block.destroy(card);
        }
        unsafe {
            card.device.destroy_fence(self.done, None);
            card.device.destroy_command_pool(self.pool, None);
        }
    }
}

impl Gl {
    /// Let go of something that commands up to now may still use.
    pub fn throw(&mut self, trash: Trash) {
        let last = if self.recording { self.turn } else { (self.turn + TURNS - 1) % TURNS };
        self.turns[last].trash.push(trash);
    }

    /// Wait for the current turn and make its things free for use again.
    fn renew(&mut self) -> Result<()> {
        #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
        let mut waited = 0;
        let turn = &mut self.turns[self.turn];
        // SAFETY: the fence says that the device has finished all this.
        unsafe {
            if turn.fence == Fence::Pending {
                #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
                let start = libsyscall::uptime_ms();
                self.card.device.wait_for_fences(&[turn.done], true, PATIENCE).inspect_err(crate::device::failure("vkWaitForFences"))?;
                #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
                { waited = libsyscall::uptime_ms().wrapping_sub(start); }
                turn.fence = Fence::Complete;
            }
            if turn.fence == Fence::Complete {
                self.card.device.reset_fences(&[turn.done]).inspect_err(crate::device::failure("vkResetFences"))?;
                turn.fence = Fence::Ready;
            }
            self.card.device.reset_command_pool(turn.pool, vk::CommandPoolResetFlags::empty()).inspect_err(crate::device::failure("vkResetCommandPool"))?;
        }
        // Large ones that the last turn had no use for.
        let mut i = turn.chunk + 1;
        while i < turn.chunks.len() {
            if turn.chunks[i].size > CHUNK {
                let old = turn.chunks.remove(i);
                old.block.destroy(&self.card);
                turn.trash.push(Trash::Set(old.pool, old.uniforms));
            } else {
                i += 1;
            }
        }
        (turn.chunk, turn.used, turn.copies, turn.has_early) = (0, 0, 0, false);
        for trash in core::mem::take(&mut turn.trash) {
            self.destroy_now(trash);
        }
        #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
        { self.turns[0].readbacks.renew_wait += u64::from(waited); }
        Ok(())
    }

    pub fn destroy_now(&mut self, trash: Trash) {
        let d = &self.card.device;
        unsafe {
            match trash {
                Trash::Mesh(span) => self.mesh_memory.give(&self.card, span),
                Trash::Image(image, view, span) => {
                    d.destroy_image_view(view, None);
                    d.destroy_image(image, None);
                    self.image_memory.give(&self.card, span);
                }
                Trash::View(view) => d.destroy_image_view(view, None),
                Trash::Frame(frame) => d.destroy_framebuffer(frame, None),
                Trash::Set(pool, set) => { let _ = d.free_descriptor_sets(pool, &[set]); }
                Trash::Shader(module) => d.destroy_shader_module(module, None),
                Trash::Pipeline(pipeline) => d.destroy_pipeline(pipeline, None),
            }
        }
    }

    /// The list of commands of this turn, which begins with the first of them.
    pub fn list(&mut self) -> Result<vk::CommandBuffer> {
        if !self.recording {
            self.renew()?;
            let main = self.turns[self.turn].main;
            unsafe { self.card.device.begin_command_buffer(main, &once()).inspect_err(crate::device::failure("vkBeginCommandBuffer"))? };
            self.recording = true;
            self.bound = Default::default();
        }
        Ok(self.turns[self.turn].main)
    }

    /// The list that runs before the others of this turn.
    pub fn early(&mut self) -> Result<vk::CommandBuffer> {
        self.list()?;
        let turn = &mut self.turns[self.turn];
        if !turn.has_early {
            unsafe { self.card.device.begin_command_buffer(turn.early, &once()).inspect_err(crate::device::failure("vkBeginCommandBuffer upload"))? };
            turn.has_early = true;
        }
        Ok(turn.early)
    }

    /// Room for data until the end of this turn.
    pub fn piece(&mut self, size: u64, align: u64) -> Result<Piece> {
        self.list()?;
        loop {
            let turn = &mut self.turns[self.turn];
            let Some(chunk) = turn.chunks.get(turn.chunk) else { break };
            let at = turn.used.next_multiple_of(align);
            if at + size <= chunk.size {
                turn.used = at + size;
                // SAFETY: within the block.
                let map = unsafe { chunk.block.map.add(at as usize) };
                return Ok(Piece { buffer: chunk.block.buffer, at, map, uniforms: chunk.uniforms });
            }
            (turn.chunk, turn.used) = (turn.chunk + 1, 0);
        }
        let usage = vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::VERTEX_BUFFER
            | vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC;
        let room = size.max(CHUNK);
        #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
        { self.turns[0].readbacks.chunks += 1; }
        // The device sees a whole block of uniforms, however short they are.
        let block = Block::buffer(&self.card, room + UNIFORM_BYTES, usage, &SHARED)?;
        let (pool, uniforms) = match self.sets.uniforms(&self.card, block.buffer) {
            Ok(set) => set,
            Err(why) => {
                block.destroy(&self.card);
                return Err(why);
            }
        };
        let (map, buffer) = (block.map, block.buffer);
        let turn = &mut self.turns[self.turn];
        turn.chunks.push(Chunk { block, size: room, uniforms, pool });
        (turn.chunk, turn.used) = (turn.chunks.len() - 1, size);
        Ok(Piece { buffer, at: 0, map, uniforms })
    }

    /// Let the device begin if this turn holds much data or many copies, so that
    /// large uploads take the same memory again.
    pub fn make_room(&mut self) -> Result<()> {
        let turn = &self.turns[self.turn];
        if self.recording && (turn.chunk >= FULL || turn.copies >= COPIES) { self.submit() } else { Ok(()) }
    }

    /// Copy data into this turn.
    pub fn send(&mut self, data: &[u8], align: u64) -> Result<Piece> {
        let piece = self.piece(data.len() as u64, align)?;
        // SAFETY: the piece has this many bytes and is mapped.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), piece.map, data.len()) };
        Ok(piece)
    }

    /// Hand over all commands so far.
    pub fn submit(&mut self) -> Result<()> {
        if !self.recording {
            return Ok(());
        }
        self.leave_target()?;
        self.recording = false;
        let turn = &mut self.turns[self.turn];
        let d = &self.card.device;
        // SAFETY: both lists are complete, the fence is not in use.
        unsafe {
            d.end_command_buffer(turn.main).inspect_err(crate::device::failure("vkEndCommandBuffer"))?;
            let mut lists = [turn.early, turn.main];
            let lists = if turn.has_early {
                d.end_command_buffer(turn.early).inspect_err(crate::device::failure("vkEndCommandBuffer upload"))?;
                &lists[..]
            } else {
                lists.swap(0, 1);
                &lists[..1]
            };
            d.queue_submit(self.card.queue, &[vk::SubmitInfo::default().command_buffers(lists)], turn.done).inspect_err(crate::device::failure("vkQueueSubmit"))?;
        }
        turn.fence = Fence::Pending;
        self.turn = (self.turn + 1) % TURNS;
        self.serial += 1;
        Ok(())
    }

    /// Submit and wait until the device has nothing left to do.
    pub fn finish(&mut self) -> Result<()> {
        self.submit()?;
        let last = &mut self.turns[(self.turn + TURNS - 1) % TURNS];
        if last.fence == Fence::Pending {
            unsafe { self.card.device.wait_for_fences(&[last.done], true, PATIENCE)? };
            last.fence = Fence::Complete;
        }
        Ok(())
    }

    /// The picture of the window in `out`, top row first.
    pub fn read_back(&mut self, out: &mut [u8]) -> Result<()> {
        if out.len() as u64 != self.size.0 as u64 * self.size.1 as u64 * 4 {
            return Err(vk::Result::ERROR_UNKNOWN);
        }
        self.fetch_into(Some(out)).map(|_| ())
    }

    /// The picture of the window, top row first. It stays until the driver
    /// has used all its turns, so at least until the next picture is done.
    pub fn fetch(&mut self) -> Result<*const u8> {
        self.fetch_into(None)
    }

    fn fetch_into(&mut self, out: Option<&mut [u8]>) -> Result<*const u8> {
        #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
        let start = libsyscall::uptime_ms();
        let (width, height) = self.size;
        let bytes = width as u64 * height as u64 * 4;
        self.list()?;
        self.leave_target()?;
        self.change(self.main.0, crate::images::State::Copied)?;
        let list = self.list()?;
        let (at, turn) = (self.turn, &mut self.turns[self.turn]);
        let allocate = turn.back.is_none() || turn.back_size < bytes;
        if allocate {
            if let Some(old) = turn.back.take() {
                old.destroy(&self.card);
            }
            // The processor reads all of it, which is slow without a cache.
            let wishes = [2 | 4 | 8, 2 | 8, 2 | 4].map(vk::MemoryPropertyFlags::from_raw);
            turn.back = Some(Block::buffer(&self.card, bytes, vk::BufferUsageFlags::TRANSFER_DST, &wishes)?);
            turn.back_size = bytes;
        }
        let Some(back) = &turn.back else { return Err(vk::Result::ERROR_UNKNOWN) };
        let coherent = self.card.kinds.memory_types[back.kind as usize].property_flags
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        let (buffer, map, whole) = (back.buffer, back.map, back.whole());
        let area = vk::BufferImageCopy::default().image_extent(vk::Extent3D { width, height, depth: 1 })
            .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1));
        let ready = vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(vk::AccessFlags::HOST_READ);
        let image = self.images[self.main.0].as_ref().map_or(vk::Image::null(), |i| i.image);
        // SAFETY: the buffer has room for the picture and is mapped.
        unsafe {
            let d = &self.card.device;
            d.cmd_copy_image_to_buffer(list, image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, buffer, &[area]);
            d.cmd_pipeline_barrier(list, vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(), &[ready], &[], &[]);
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            let submit = libsyscall::uptime_ms();
            self.submit()?;
            let d = &self.card.device;
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            let wait = libsyscall::uptime_ms();
            d.wait_for_fences(&[self.turns[at].done], true, PATIENCE)?;
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            let invalidate = libsyscall::uptime_ms();
            // The transfer-to-host barrier and this fence remain mandatory.
            // Only non-coherent mappings need explicit cache invalidation.
            self.turns[at].fence = Fence::Complete;
            if !coherent {
                d.invalidate_mapped_memory_ranges(&[whole])?;
            }
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            let copy = libsyscall::uptime_ms();
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            let copied = out.is_some();
            if let Some(output) = out {
                // read_back checked that the destination matches this image.
                core::ptr::copy_nonoverlapping(map, output.as_mut_ptr(), output.len());
            }
            #[cfg(all(feature = "desktop-proof", not(feature = "host")))]
            {
                let end = if copied { libsyscall::uptime_ms() } else { copy };
                self.turns[0].readbacks.record([start, submit, wait, invalidate, copy, end], bytes, allocate, copied);
            }
        }
        Ok(map)
    }

    pub fn empty_all(&mut self) {
        for i in 0..TURNS {
            for trash in core::mem::take(&mut self.turns[i].trash) {
                self.destroy_now(trash);
            }
        }
    }
}

fn once() -> vk::CommandBufferBeginInfo<'static> {
    vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)
}

/// Sets of textures and uniforms, from as many pools as it takes.
#[derive(Default)]
pub struct Sets {
    pools: Vec<vk::DescriptorPool>,
    pub uniform_layout: vk::DescriptorSetLayout,
    pub texture_layout: vk::DescriptorSetLayout,
}

pub const SLOTS: usize = 8;
const SETS: u32 = 256;

impl Sets {
    pub fn new(card: &Card) -> Result<Self> {
        let block = [vk::DescriptorSetLayoutBinding::default().descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .descriptor_count(1).stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
        let textures: [_; SLOTS] = core::array::from_fn(|i| vk::DescriptorSetLayoutBinding::default().binding(i as u32)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).descriptor_count(1).stage_flags(vk::ShaderStageFlags::FRAGMENT));
        let layout = |bindings: &[vk::DescriptorSetLayoutBinding]| unsafe {
            card.device.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings), None)
        };
        Ok(Self { pools: Vec::new(), uniform_layout: layout(&block)?, texture_layout: layout(&textures)? })
    }

    pub fn take(&mut self, card: &Card, layout: vk::DescriptorSetLayout) -> Result<(vk::DescriptorPool, vk::DescriptorSet)> {
        let layouts = [layout];
        let take = |pool| unsafe {
            card.device.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts))
                .and_then(only).map(|set| (pool, set))
        };
        if let Some(found) = self.pools.iter().rev().find_map(|pool| take(*pool).ok()) {
            return Ok(found);
        }
        let sizes = [
            vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: SETS * SLOTS as u32 },
            vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, descriptor_count: SETS },
        ];
        let pool = unsafe {
            card.device.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(SETS).pool_sizes(&sizes)
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET), None).inspect_err(crate::device::failure("vkCreateDescriptorPool"))?
        };
        self.pools.push(pool);
        take(pool).inspect_err(crate::device::failure("vkAllocateDescriptorSets"))
    }

    fn uniforms(&mut self, card: &Card, buffer: vk::Buffer) -> Result<(vk::DescriptorPool, vk::DescriptorSet)> {
        let (pool, set) = self.take(card, self.uniform_layout)?;
        let part = [vk::DescriptorBufferInfo { buffer, offset: 0, range: UNIFORM_BYTES }];
        let write = vk::WriteDescriptorSet::default().dst_set(set)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC).buffer_info(&part);
        unsafe { card.device.update_descriptor_sets(&[write], &[]) };
        Ok((pool, set))
    }

    pub fn destroy(&self, card: &Card) {
        unsafe {
            for pool in &self.pools {
                card.device.destroy_descriptor_pool(*pool, None);
            }
            card.device.destroy_descriptor_set_layout(self.uniform_layout, None);
            card.device.destroy_descriptor_set_layout(self.texture_layout, None);
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod reuse_test {
    use super::*;
    extern crate std;
    use core::cell::Cell;

    std::thread_local! {
        static WAIT: Cell<Option<vk::PFN_vkWaitForFences>> = const { Cell::new(None) };
        static WAITS: Cell<usize> = const { Cell::new(0) };
        static INVALIDATE: Cell<Option<vk::PFN_vkInvalidateMappedMemoryRanges>> = const { Cell::new(None) };
        static INVALIDATIONS: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "system" fn wait(device: vk::Device, n: u32, fences: *const vk::Fence,
        all: vk::Bool32, timeout: u64) -> vk::Result {
        WAITS.set(WAITS.get() + 1);
        WAIT.get().unwrap()(device, n, fences, all, timeout)
    }

    unsafe extern "system" fn invalidate(device: vk::Device, n: u32,
        ranges: *const vk::MappedMemoryRange<'_>) -> vk::Result {
        INVALIDATIONS.set(INVALIDATIONS.get() + 1);
        INVALIDATE.get().unwrap()(device, n, ranges)
    }

    #[test]
    fn many_small_copies_do_not_share_one_submission() {
        let mut gl = Gl::open(8, 8).unwrap();
        let begun = gl.serial;
        let bytes = [255u8; 4 * 4 * 4];
        let count = 2100;
        for i in 0..count {
            let layer = i % 64;
            gl.write_stored(7, libsyscall::texture::RGBA8, [4, 4, 64], 0, [0, 0, layer, 4, 4, 1], Some(&bytes)).unwrap();
            assert!(gl.turns[gl.turn].copies <= COPIES);
        }
        assert_eq!(gl.serial - begun, ((count - 1) / COPIES) as _);
        gl.finish().unwrap();
        gl.close();
    }

    #[test]
    fn readback_waits_once_per_submission() {
        let mut gl = Gl::open(8, 8).unwrap();
        let d = &gl.card.device;
        let mut table = d.fp_v1_0().clone();
        WAIT.set(Some(table.wait_for_fences));
        INVALIDATE.set(Some(table.invalidate_mapped_memory_ranges));
        table.wait_for_fences = wait;
        table.invalidate_mapped_memory_ranges = invalidate;
        gl.card.device = ash::Device::from_parts_1_3(d.handle(), table, d.fp_v1_1().clone(),
            d.fp_v1_2().clone(), d.fp_v1_3().clone());
        let mut out = [0; 8 * 8 * 4];
        let count = 3 * TURNS;
        for i in 0..count {
            let red = (i % 2) as u8;
            gl.clear_target(Some([red as f32, 0., 0., 1.]), None).unwrap();
            gl.read_back(&mut out).unwrap();
            assert!(out.chunks_exact(4).all(|p| p == [0, 0, red * 255, 255]));
            gl.finish().unwrap();
        }
        let coherent = gl.turns.iter().all(|turn| {
            let kind = turn.back.as_ref().unwrap().kind;
            gl.card.kinds.memory_types[kind as usize].property_flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT)
        });
        gl.close();
        assert_eq!(WAITS.get(), count);
        if coherent { assert_eq!(INVALIDATIONS.get(), 0); }
        else { assert_eq!(INVALIDATIONS.get(), count); }
    }
}
