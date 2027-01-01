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
const PATIENCE: u64 = 10_000_000_000;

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

pub struct Turn {
    pool: vk::CommandPool,
    /// Uploads that no earlier command of the turn waits for, then the rest.
    early: vk::CommandBuffer,
    main: vk::CommandBuffer,
    done: vk::Fence,
    running: bool,
    has_early: bool,
    chunks: Vec<Chunk>,
    chunk: usize,
    used: u64,
    trash: Vec<Trash>,
    /// For pictures that go back to the processor.
    back: Option<Block>,
    back_size: u64,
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
                pool, early: lists[0], main: lists[1], done, running: false, has_early: false,
                chunks: Vec::new(), chunk: 0, used: 0, trash: Vec::new(), back: None, back_size: 0,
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
        let turn = &mut self.turns[self.turn];
        // SAFETY: the fence says that the device has finished all this.
        unsafe {
            if core::mem::take(&mut turn.running) {
                self.card.device.wait_for_fences(&[turn.done], true, PATIENCE).inspect_err(crate::device::failure("vkWaitForFences"))?;
                self.card.device.reset_fences(&[turn.done]).inspect_err(crate::device::failure("vkResetFences"))?;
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
        (turn.chunk, turn.used, turn.has_early) = (0, 0, false);
        for trash in core::mem::take(&mut turn.trash) {
            self.destroy_now(trash);
        }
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

    /// Let the device begin if this turn holds much data, so that large
    /// uploads take the same memory again.
    pub fn make_room(&mut self) -> Result<()> {
        if self.recording && self.turns[self.turn].chunk >= FULL { self.submit() } else { Ok(()) }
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
        turn.running = true;
        self.turn = (self.turn + 1) % TURNS;
        self.serial += 1;
        Ok(())
    }

    /// Submit and wait until the device has nothing left to do.
    pub fn finish(&mut self) -> Result<()> {
        self.submit()?;
        let last = &self.turns[(self.turn + TURNS - 1) % TURNS];
        if last.running {
            unsafe { self.card.device.wait_for_fences(&[last.done], true, PATIENCE)? };
        }
        Ok(())
    }

    /// The picture of the window in `out`, top row first.
    pub fn read_back(&mut self, out: &mut [u8]) -> Result<()> {
        if out.len() as u64 != self.size.0 as u64 * self.size.1 as u64 * 4 {
            return Err(vk::Result::ERROR_UNKNOWN);
        }
        let map = self.fetch()?;
        // SAFETY: as large as the picture, and the device has finished it.
        unsafe { core::ptr::copy_nonoverlapping(map, out.as_mut_ptr(), out.len()) };
        Ok(())
    }

    /// The picture of the window, top row first. It stays until the driver
    /// has used all its turns, so at least until the next picture is done.
    pub fn fetch(&mut self) -> Result<*const u8> {
        let (width, height) = self.size;
        let bytes = width as u64 * height as u64 * 4;
        self.list()?;
        self.leave_target()?;
        self.change(self.main.0, crate::images::State::Copied)?;
        let list = self.list()?;
        let (at, turn) = (self.turn, &mut self.turns[self.turn]);
        if turn.back.is_none() || turn.back_size < bytes {
            if let Some(old) = turn.back.take() {
                old.destroy(&self.card);
            }
            // The processor reads all of it, which is slow without a cache.
            let wishes = [2 | 4 | 8, 2 | 8, 2 | 4].map(vk::MemoryPropertyFlags::from_raw);
            turn.back = Some(Block::buffer(&self.card, bytes, vk::BufferUsageFlags::TRANSFER_DST, &wishes)?);
            turn.back_size = bytes;
        }
        let Some(back) = &turn.back else { return Err(vk::Result::ERROR_UNKNOWN) };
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
            self.submit()?;
            let d = &self.card.device;
            d.wait_for_fences(&[self.turns[at].done], true, PATIENCE)?;
            d.invalidate_mapped_memory_ranges(&[whole])?;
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
