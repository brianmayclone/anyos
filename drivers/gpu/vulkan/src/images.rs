// SPDX-License-Identifier: MIT
//! Textures and targets. Each one is in one state at a time; whoever needs it
//! in another one changes that outside of a pass.

use alloc::vec::Vec;
use ash::vk;
use libsyscall::texture::{stored_block, BC1, BC1_RGB, BC3, BC5, BC7, RGBA8};

use crate::device::Result;
use crate::frame::{Trash, CHUNK};
use crate::memory::Span;
use crate::Gl;

pub const PICTURE: vk::Format = vk::Format::B8G8R8A8_UNORM;
pub const DEPTH: vk::Format = vk::Format::D32_SFLOAT;
const SMOOTH: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    New,
    Read,
    Drawn,
    Written,
    Copied,
}

pub struct Image {
    pub image: vk::Image,
    pub view: vk::ImageView,
    /// What shaders see. A depth fills all three colors there.
    pub seen: vk::ImageView,
    pub(super) span: Span,
    /// Name of the texture in OpenGL, 0 for those of the driver.
    pub name: u32,
    /// Never used twice, unlike the handles of Vulkan.
    pub serial: u32,
    pub format: vk::Format,
    pub size: (u32, u32),
    levels: u32,
    /// 0 for a plain texture.
    layers: u32,
    pub target: bool,
    pub state: State,
    /// The last turn whose main commands use it.
    pub used: u64,
    /// Complete levels of a texture that programs bring in parts, as bits.
    filled: u32,
}

impl Image {
    pub fn depth(&self) -> bool {
        self.format == DEPTH
    }

    pub fn levels(&self) -> u32 {
        self.levels
    }

    fn aspect(&self) -> vk::ImageAspectFlags {
        if self.depth() { vk::ImageAspectFlags::DEPTH } else { vk::ImageAspectFlags::COLOR }
    }
}

pub struct Shape {
    pub format: vk::Format,
    pub size: (u32, u32),
    pub levels: u32,
    pub layers: u32,
    pub target: bool,
}

/// A rectangle of one level and layer with its data.
struct Part<'a> {
    level: u32,
    layer: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// Texels that one row of the data is high.
    side: u32,
    rows: Rows<'a>,
}

/// Rows of `length` bytes, `stride` apart.
struct Rows<'a> {
    data: &'a [u8],
    length: usize,
    stride: usize,
    count: usize,
}

fn bytes(pixels: &[u32]) -> &[u8] {
    // SAFETY: the same memory, any bytes are fine.
    unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len() * 4) }
}

/// Rectangle `r` of a level that `pixels` holds as a whole.
fn cut<'a>(pixels: &'a [u32], level: u32, r: &libgpu::Update2d) -> Part<'a> {
    let first = (r.y * r.width + r.x) as usize;
    Part {
        level, layer: 0, x: r.x, y: r.y, w: r.w, h: r.h, side: 1,
        rows: Rows { data: bytes(&pixels[first..]), length: r.w as usize * 4, stride: r.width as usize * 4, count: r.h as usize },
    }
}

fn whole(size: (u32, u32), level: u32) -> libgpu::Update2d {
    let (w, h) = ((size.0 >> level).max(1), (size.1 >> level).max(1));
    libgpu::Update2d { width: w, height: h, x: 0, y: 0, w, h }
}

impl Gl {
    pub fn image(&self, index: usize) -> Option<&Image> {
        self.images.get(index).and_then(Option::as_ref)
    }

    fn named(&self, name: u32) -> Option<usize> {
        self.names.get(&name).copied()
    }

    /// The image behind a resource number of the driver interface.
    pub fn resource(resource: u32) -> usize {
        resource.wrapping_sub(1) as usize
    }

    pub fn create(&mut self, name: u32, shape: &Shape) -> Result<usize> {
        let (d, depth) = (&self.card.device, shape.format == DEPTH);
        let most = self.card.limits.max_image_dimension2_d;
        if shape.size.0 > most || shape.size.1 > most {
            return Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY);
        }
        let mut usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        if shape.target {
            usage |= vk::ImageUsageFlags::TRANSFER_SRC
                | if depth { vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT } else { vk::ImageUsageFlags::COLOR_ATTACHMENT };
        }
        let extent = vk::Extent3D { width: shape.size.0, height: shape.size.1, depth: 1 };
        let info = vk::ImageCreateInfo::default().image_type(vk::ImageType::TYPE_2D).format(shape.format).extent(extent)
            .mip_levels(shape.levels).array_layers(shape.layers.max(1)).samples(vk::SampleCountFlags::TYPE_1).usage(usage);
        // SAFETY: what was created before a failure is destroyed.
        unsafe {
            let image = d.create_image(&info, None).inspect_err(crate::device::failure("vkCreateImage"))?;
            let need = d.get_image_memory_requirements(image);
            let span = match self.image_memory.texture(&self.card, &need) {
                Ok(span) => span,
                Err(why) => {
                    d.destroy_image(image, None);
                    return Err(why);
                }
            };
            if let Err(why) = d.bind_image_memory(image, self.image_memory.memory(span), span.at) {
                libsyscall::serial_println!("[vulkan] vkBindImageMemory bytes={} mask={:#x} result={}", need.size, need.memory_type_bits, why.as_raw());
                d.destroy_image(image, None);
                self.image_memory.give(&self.card, span);
                return Err(why);
            }
            self.serials += 1;
            let mut made = Image {
                image, view: vk::ImageView::null(), seen: vk::ImageView::null(), span, name, serial: self.serials, format: shape.format, size: shape.size,
                levels: shape.levels, layers: shape.layers, target: shape.target, state: State::New, used: 0, filled: 0,
            };
            let views = self.view(&made, shape.levels, false).and_then(|view| {
                made.view = view;
                if depth { self.view(&made, shape.levels, true) } else { Ok(view) }
            });
            match views {
                Ok(seen) => made.seen = seen,
                Err(why) => {
                    self.destroy_now(Trash::Image(image, made.view, span));
                    return Err(why);
                }
            }
            let index = match self.images.iter().position(Option::is_none) {
                Some(index) => index,
                None => {
                    self.images.push(None);
                    self.images.len() - 1
                }
            };
            self.images[index] = Some(made);
            if name != 0 {
                self.names.insert(name, index);
            }
            Ok(index)
        }
    }

    unsafe fn view(&self, image: &Image, levels: u32, spread: bool) -> Result<vk::ImageView> {
        let kind = if image.layers == 0 { vk::ImageViewType::TYPE_2D } else { vk::ImageViewType::TYPE_2D_ARRAY };
        // An attachment needs a view that changes nothing.
        let mut order = vk::ComponentMapping::default();
        if spread {
            order = vk::ComponentMapping { r: vk::ComponentSwizzle::R, g: vk::ComponentSwizzle::R, b: vk::ComponentSwizzle::R, a: vk::ComponentSwizzle::ONE };
        }
        self.card.device.create_image_view(&vk::ImageViewCreateInfo::default().image(image.image).view_type(kind).format(image.format).components(order)
            .subresource_range(vk::ImageSubresourceRange::default().aspect_mask(image.aspect()).level_count(levels)
                .layer_count(image.layers.max(1))), None).inspect_err(crate::device::failure("vkCreateImageView"))
    }

    pub fn release(&mut self, index: usize) {
        let Some(image) = self.images.get_mut(index).and_then(Option::take) else { return };
        if image.name != 0 {
            self.names.remove(&image.name);
        }
        self.forget(image.serial);
        if image.seen != image.view {
            self.throw(Trash::View(image.seen));
        }
        self.throw(Trash::Image(image.image, image.view, image.span));
    }

    pub fn release_name(&mut self, name: u32) -> Result<()> {
        let Some(index) = self.named(name) else { return Ok(()) };
        if self.target.0 == Some(index) || self.target.1 == Some(index) {
            self.aim(self.main())?;
        }
        self.release(index);
        Ok(())
    }

    /// Bring an image into another state, after which earlier commands have
    /// finished with it.
    pub fn change(&mut self, index: usize, state: State) -> Result<()> {
        let Some(image) = self.image(index) else { return Ok(()) };
        if image.state != state {
            self.leave_target()?;
        }
        self.change_outside(index, state)
    }

    /// The same while no pass is open, without a look at what else is due.
    pub fn change_outside(&mut self, index: usize, state: State) -> Result<()> {
        let list = self.list()?;
        if self.image(index).is_some_and(|i| i.state != state) {
            self.barrier(list, index, state);
        }
        let serial = self.serial;
        if let Some(image) = &mut self.images[index] {
            image.used = serial;
        }
        Ok(())
    }

    fn barrier(&mut self, list: vk::CommandBuffer, index: usize, state: State) {
        use vk::{AccessFlags as A, ImageLayout as L, PipelineStageFlags as S};
        let Some(image) = &mut self.images[index] else { return };
        let depth = image.depth();
        let about = |state| match state {
            State::New => (L::UNDEFINED, S::TOP_OF_PIPE, A::empty()),
            State::Read => (L::SHADER_READ_ONLY_OPTIMAL, S::FRAGMENT_SHADER, A::SHADER_READ),
            State::Written => (L::TRANSFER_DST_OPTIMAL, S::TRANSFER, A::TRANSFER_WRITE),
            State::Copied => (L::TRANSFER_SRC_OPTIMAL, S::TRANSFER, A::TRANSFER_READ),
            State::Drawn if depth => (L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL, S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS,
                A::DEPTH_STENCIL_ATTACHMENT_READ | A::DEPTH_STENCIL_ATTACHMENT_WRITE),
            State::Drawn => (L::COLOR_ATTACHMENT_OPTIMAL, S::COLOR_ATTACHMENT_OUTPUT, A::COLOR_ATTACHMENT_READ | A::COLOR_ATTACHMENT_WRITE),
        };
        let (from, to) = (about(image.state), about(state));
        let range = vk::ImageSubresourceRange::default().aspect_mask(image.aspect())
            .level_count(vk::REMAINING_MIP_LEVELS).layer_count(vk::REMAINING_ARRAY_LAYERS);
        let step = vk::ImageMemoryBarrier::default().image(image.image).subresource_range(range)
            .old_layout(from.0).new_layout(to.0).src_access_mask(from.2).dst_access_mask(to.2)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED).dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
        image.state = state;
        unsafe { self.card.device.cmd_pipeline_barrier(list, from.1, to.1, vk::DependencyFlags::empty(), &[], &[], &[step]) };
    }

    /// Copy data into a texture. If nothing in this turn uses it yet, that
    /// happens before all drawing and interrupts no pass.
    fn write(&mut self, index: usize, parts: &[Part]) -> Result<()> {
        self.list()?;
        if self.target.0 == Some(index) || self.target.1 == Some(index) {
            self.leave_target()?;
        }
        for part in parts {
            // In strips, so that a large picture needs no large buffer.
            let rows = &part.rows;
            let most = (CHUNK as usize / rows.length).max(1);
            for first in (0..rows.count).step_by(most) {
                let count = most.min(rows.count - first);
                self.make_room()?;
                let piece = self.piece((rows.length * count) as u64, 16)?;
                for row in 0..count {
                    let from = &rows.data[(first + row) * rows.stride..][..rows.length];
                    // SAFETY: the piece has room for all rows.
                    unsafe { core::ptr::copy_nonoverlapping(from.as_ptr(), piece.map.add(row * rows.length), rows.length) };
                }
                let list = self.list_for(index)?;
                let Some((aspect, image)) = self.image(index).map(|i| (i.aspect(), i.image)) else {
                    return Err(vk::Result::ERROR_UNKNOWN);
                };
                self.barrier(list, index, State::Written);
                let below = first as u32 * part.side;
                let layer = vk::ImageSubresourceLayers { aspect_mask: aspect, mip_level: part.level, base_array_layer: part.layer, layer_count: 1 };
                let copy = vk::BufferImageCopy::default().buffer_offset(piece.at).image_subresource(layer)
                    .image_offset(vk::Offset3D { x: part.x as i32, y: (part.y + below) as i32, z: 0 })
                    .image_extent(vk::Extent3D { width: part.w, height: (count as u32 * part.side).min(part.h - below), depth: 1 });
                unsafe { self.card.device.cmd_copy_buffer_to_image(list, piece.buffer, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[copy]) };
                self.turns[self.turn].copies += 1;
            }
        }
        let list = self.list_for(index)?;
        self.barrier(list, index, State::Read);
        Ok(())
    }

    /// Commands that write a texture go before all draws unless one has used it.
    fn list_for(&mut self, index: usize) -> Result<vk::CommandBuffer> {
        if self.image(index).is_some_and(|i| i.used == self.serial) {
            self.leave_target()?;
            self.list()
        } else {
            self.early()
        }
    }

    /// A texture with these levels, or the one that already has the name.
    pub fn upload(&mut self, name: u32, size: (u32, u32), levels: &[&[u32]]) -> Result<u32> {
        if let Some(index) = self.named(name) {
            let same = self.image(index).is_some_and(|i| (i.size, i.format) == (size, PICTURE)
                && (levels.len() == 1 || (!i.target && i.levels as usize == levels.len())));
            return if same { Ok(index as u32 + 1) } else { Err(vk::Result::ERROR_UNKNOWN) };
        }
        let shape = Shape { format: PICTURE, size, levels: levels.len() as u32, layers: 0, target: false };
        let index = self.create(name, &shape)?;
        let parts: Vec<Part> = levels.iter().enumerate().map(|(i, data)| cut(data, i as u32, &whole(size, i as u32))).collect();
        if let Err(why) = self.write(index, &parts) {
            self.release(index);
            return Err(why);
        }
        Ok(index as u32 + 1)
    }

    /// Write a rectangle of a level that the device already has.
    pub fn replace(&mut self, index: usize, level: u32, pixels: &[u32], r: &libgpu::Update2d) -> Result<bool> {
        let fits = self.image(index).is_some_and(|i| {
            let all = whole(i.size, level.min(31));
            i.format == PICTURE && i.layers == 0 && level < i.levels && (all.width, all.height) == (r.width, r.height)
        });
        if !fits || !r.valid(pixels.len()) {
            return Ok(false);
        }
        self.write(index, &[cut(pixels, level, r)]).map(|()| true)
    }

    pub fn write_level(&mut self, name: u32, level: u32, pixels: &[u32], r: &libgpu::Update2d) -> Result<bool> {
        match self.named(name) {
            Some(index) if self.image(index).is_some_and(|i| !i.target) => self.replace(index, level, pixels, r),
            _ => Ok(false),
        }
    }

    /// A texture that can be drawn into. Kinds as for `drv_target_create_v1`.
    pub fn target_texture(&mut self, name: u32, size: (u32, u32), kind: u32, pixels: Option<&[u32]>) -> Result<u32> {
        let format = match kind {
            0 => PICTURE,
            1 => SMOOTH,
            2 => DEPTH,
            _ => return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED),
        };
        if let Some(index) = self.named(name) {
            let same = self.image(index).is_some_and(|i| i.target && (i.size, i.format) == (size, format));
            return if same { Ok(index as u32 + 1) } else { Err(vk::Result::ERROR_UNKNOWN) };
        }
        let index = self.create(name, &Shape { format, size, levels: 1, layers: 0, target: true })?;
        if let Some(pixels) = pixels.filter(|_| kind == 0) {
            if let Err(why) = self.write(index, &[cut(pixels, 0, &whole(size, 0))]) {
                self.release(index);
                return Err(why);
            }
        }
        Ok(index as u32 + 1)
    }

    pub fn stored_formats(&self) -> u32 {
        let arrays = if self.card.limits.max_image_array_layers >= 256 { RGBA8 } else { 0 };
        arrays | if self.card.compressed { BC1_RGB | BC1 | BC3 | BC5 | BC7 } else { 0 }
    }

    /// Whole blocks of a texture that only the device holds, see the same call
    /// of the VirGL driver.
    pub fn write_stored(
        &mut self, name: u32, kind: u32, [width, height, layers]: [u32; 3], level: u32,
        [x, y, z, w, h, d]: [u32; 6], data: Option<&[u8]>,
    ) -> Result<u32> {
        const REFUSED: vk::Result = vk::Result::ERROR_FORMAT_NOT_SUPPORTED;
        let format = match kind {
            BC1_RGB => vk::Format::BC1_RGB_UNORM_BLOCK,
            BC1 => vk::Format::BC1_RGBA_UNORM_BLOCK,
            BC3 => vk::Format::BC3_UNORM_BLOCK,
            BC5 => vk::Format::BC5_UNORM_BLOCK,
            BC7 => vk::Format::BC7_UNORM_BLOCK,
            RGBA8 => vk::Format::R8G8B8A8_UNORM,
            _ => return Err(REFUSED),
        };
        let block = stored_block(kind).ok_or(REFUSED)?;
        let count = layers.max(1);
        if name == 0 || self.stored_formats() & kind == 0 || width == 0 || height == 0 || w == 0 || h == 0 || d == 0
            || level > width.max(height).ilog2() || z >= count || d > count - z || count > self.card.limits.max_image_array_layers
        {
            return Err(REFUSED);
        }
        let (across, down) = ((width >> level).max(1), (height >> level).max(1));
        let bytes = block.layer_bytes(w, h);
        // Only the edge of the texture may cut a block.
        let whole = |at: u32, length: u32, all: u32| at % block.side == 0 && (length % block.side == 0 || at.checked_add(length) == Some(all));
        if !whole(x, w, across) || !whole(y, h, down) || x > across || y > down || w > across - x || h > down - y || data.is_some_and(|data| data.len() as u64 != bytes * d as u64) {
            return Err(REFUSED);
        }
        let previous = self.named(name);
        let index = match previous {
            Some(index) => {
                let same = self.image(index).is_some_and(|i| (i.size, i.layers, i.format) == ((width, height), layers, format));
                if !same {
                    return Err(REFUSED);
                }
                index
            }
            None => {
                let levels = width.max(height).ilog2() + 1;
                self.create(name, &Shape { format, size: (width, height), levels, layers, target: false })?
            }
        };
        let result = (|| {
            if previous.is_none() {
                self.fill(index, 0)?;
            }
            if let Some(data) = data {
                let length = (w.div_ceil(block.side) * block.bytes) as usize;
                let parts: Vec<Part> = data.chunks_exact(bytes as usize).enumerate().map(|(layer, data)| Part {
                    level, layer: z + layer as u32, x, y, w, h, side: block.side,
                    rows: Rows { data, length, stride: length, count: h.div_ceil(block.side) as usize },
                }).collect();
                self.write(index, &parts)?;
            }
            if [x, y, z, w, h, d] == [0, 0, 0, across, down, count] {
                self.fill(index, 1 << level)?;
            }
            Ok(index as u32 + 1)
        })();
        // Keep an existing texture on a rejected update. A new one must
        // relinquish its name and retire any uploads already recorded.
        if result.is_err() && previous.is_none() {
            self.release(index);
        }
        result
    }

    /// Show the shaders the levels from zero on that are complete now.
    fn fill(&mut self, index: usize, level: u32) -> Result<()> {
        let Some(image) = self.image(index) else { return Ok(()) };
        let seen = |filled: u32| filled.trailing_ones().max(1);
        let filled = image.filled | level;
        let (old, serial) = (image.view, image.serial);
        if seen(filled) != seen(image.filled) || level == 0 {
            // SAFETY: the old view goes once nothing uses it any more.
            let view = unsafe { self.view(image, seen(filled), false)? };
            self.forget(serial);
            self.throw(Trash::View(old));
            self.serials += 1;
            let serial = self.serials;
            if let Some(image) = &mut self.images[index] {
                (image.view, image.seen, image.serial) = (view, view, serial);
            }
        }
        if let Some(image) = &mut self.images[index] {
            image.filled = filled;
        }
        Ok(())
    }

    /// A sampler for these modes of OpenGL, which stays until the end.
    pub fn sampler(&mut self, min: u32, mag: u32, wrap: [u32; 2]) -> Result<u32> {
        let key = [min, mag, wrap[0], wrap[1]];
        if let Some(i) = self.samplers.iter().position(|(k, _)| *k == key) {
            return Ok(i as u32);
        }
        let around = |mode| match mode {
            0x812f => vk::SamplerAddressMode::CLAMP_TO_EDGE,
            0x8370 => vk::SamplerAddressMode::MIRRORED_REPEAT,
            _ => vk::SamplerAddressMode::REPEAT,
        };
        let smooth = |yes| if yes { vk::Filter::LINEAR } else { vk::Filter::NEAREST };
        let between = if matches!(min, 0x2702 | 0x2703) { vk::SamplerMipmapMode::LINEAR } else { vk::SamplerMipmapMode::NEAREST };
        let mut info = vk::SamplerCreateInfo::default().min_filter(smooth(matches!(min, 0x2601 | 0x2701 | 0x2703)))
            .mag_filter(smooth(mag == 0x2601)).mipmap_mode(between)
            .address_mode_u(around(wrap[0])).address_mode_v(around(wrap[1])).address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            // Without levels, but still with the filter for smaller pictures.
            .max_lod(if min >= 0x2700 { vk::LOD_CLAMP_NONE } else { 0.25 });
        // Smooth levels are for surfaces seen at a flat angle. Keep them sharp.
        if min == 0x2703 && self.card.anisotropy {
            info = info.anisotropy_enable(true).max_anisotropy(self.card.limits.max_sampler_anisotropy.min(8.0));
        }
        let made = unsafe { self.card.device.create_sampler(&info, None)? };
        self.samplers.push((key, made));
        Ok(self.samplers.len() as u32 - 1)
    }

    /// The set for the first `count` bound textures.
    pub fn texture_set(&mut self, count: usize) -> Result<vk::DescriptorSet> {
        let mut key = [(0, 0); crate::frame::SLOTS];
        for (key, slot) in key.iter_mut().zip(&self.slots[..count]) {
            *key = (slot.and_then(|(i, _)| self.image(i)).map_or(0, |i| i.serial), slot.map_or(0, |(_, sampler)| sampler));
        }
        if let Some((_, set)) = self.texture_sets.get(&key) {
            return Ok(*set);
        }
        let (pool, set) = self.sets.take(&self.card, self.sets.texture_layout)?;
        let infos: Vec<[vk::DescriptorImageInfo; 1]> = self.slots[..count].iter().flatten().filter_map(|&(i, sampler)| {
            Some([vk::DescriptorImageInfo {
                sampler: self.samplers.get(sampler as usize)?.1,
                image_view: self.image(i)?.seen,
                image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            }])
        }).collect();
        let writes: Vec<_> = infos.iter().enumerate().map(|(i, info)| vk::WriteDescriptorSet::default().dst_set(set)
            .dst_binding(i as u32).descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(info)).collect();
        unsafe { self.card.device.update_descriptor_sets(&writes, &[]) };
        self.texture_sets.insert(key, (pool, set));
        Ok(set)
    }

    /// Nothing may find the image with this serial any more.
    fn forget(&mut self, serial: u32) {
        let gone: Vec<_> = self.texture_sets.keys().filter(|k| k.iter().any(|(s, _)| *s == serial)).copied().collect();
        for key in gone {
            if let Some((pool, set)) = self.texture_sets.remove(&key) {
                self.throw(Trash::Set(pool, set));
            }
        }
        while let Some(i) = self.frames.iter().position(|(key, _)| key.0 == serial || key.1 == serial) {
            let (_, frame) = self.frames.swap_remove(i);
            self.throw(Trash::Frame(frame));
        }
        let gone = |slot: &mut Option<(usize, u32)>, images: &[Option<Image>]| {
            if slot.is_some_and(|(i, _)| images.get(i).is_none_or(Option::is_none)) {
                *slot = None;
            }
        };
        for slot in &mut self.slots {
            gone(slot, &self.images);
        }
    }

    pub fn destroy_images(&mut self) {
        for index in 0..self.images.len() {
            self.release(index);
        }
        for (_, sampler) in self.samplers.drain(..) {
            unsafe { self.card.device.destroy_sampler(sampler, None) };
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn rejected_first_upload_releases_only_the_new_image() {
    let mut gl = Gl::open(32, 16).unwrap();
    let size = [4, 4, 2];
    let area = [0, 0, 0, 4, 4, 2];
    let data = [0u8; 32];
    let existing = gl.write_stored(1, BC7, size, 0, area, None).unwrap();
    let live = gl.images.iter().flatten().count();

    // Make the first staging buffer impossible while device images still fit.
    let kinds = gl.card.kinds;
    for kind in &mut gl.card.kinds.memory_types {
        kind.property_flags &= !vk::MemoryPropertyFlags::HOST_COHERENT;
    }
    for name in [1, 2] {
        assert_eq!(gl.write_stored(name, BC7, size, 0, area, Some(&data)), Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY));
    }
    gl.card.kinds = kinds;
    assert_eq!(gl.named(1), Some(Gl::resource(existing)));
    assert_eq!(gl.named(2), None);
    assert_eq!(gl.images.iter().flatten().count(), live);
    // Retry with another format. A stale BC7 definition would reject BC5.
    gl.write_stored(2, BC5, size, 0, area, Some(&data)).unwrap();
    gl.close();
}
