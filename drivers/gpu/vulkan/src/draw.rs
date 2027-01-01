// SPDX-License-Identifier: MIT
//! Programs, pipelines and the draws themselves.

use alloc::vec;
use alloc::vec::Vec;
use ash::vk;
use libgpu::DrvAttrib;

use crate::device::{only, Result};
use crate::frame::{Trash, SLOTS};
use crate::images::State;
use crate::memory::Span;
use crate::passes::{PassKey, Start};
use crate::Gl;

pub struct Shader {
    module: vk::ShaderModule,
    /// How many textures it reads.
    textures: usize,
}

impl Shader {
    /// # Safety
    /// No pipeline may be made of it any more.
    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe { device.destroy_shader_module(self.module, None) };
    }
}

/// Textures of a module of libgl: the variables of set 1.
pub fn textures_of(words: &[u32]) -> usize {
    const DECORATE_WITH_SET: [u32; 2] = [4 << 16 | 71, 34];
    let (mut at, mut found) = (5, 0);
    while at < words.len() && words[at] >> 16 != 0 {
        if let Some(&[op, _, kind, set]) = words.get(at..at + 4) {
            found += ([op, kind] == DECORATE_WITH_SET && set == 1) as usize;
        }
        at += (words[at] >> 16) as usize;
    }
    found.min(SLOTS)
}

/// How the numbers of a corner lie in its buffer.
#[derive(PartialEq, Eq)]
pub struct Layout {
    stride: u32,
    /// Offset and count of the components.
    parts: Vec<(u32, u32)>,
}

/// Modes of OpenGL as the program last set them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Modes {
    /// Factors for color and alpha, source before target.
    pub blend: Option<[u32; 4]>,
    /// Comparison and whether depth is written.
    pub depth: Option<(u32, bool)>,
    /// Faces to leave out and what makes a front face, as OpenGL numbers them.
    pub cull: (u32, u32),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PipelineKey {
    program: u32,
    layout: u32,
    topology: u32,
    modes: Modes,
    color: i32,
    has_depth: bool,
    /// Leaves the alpha of the target alone.
    opaque: bool,
}

/// What the commands of this turn have set already.
#[derive(Default)]
pub struct Bound {
    pipeline: vk::Pipeline,
    vertices: (vk::Buffer, u64),
    indices: (vk::Buffer, u64, u32),
    textures: vk::DescriptorSet,
    uniforms: Option<(vk::DescriptorSet, u32)>,
    viewport: Option<[i32; 4]>,
}

/// Indices in a buffer of the device.
#[derive(Clone, Copy)]
pub struct Indices {
    pub buffer: vk::Buffer,
    pub at: u64,
    /// Two or four bytes each.
    pub size: u32,
}

/// A buffer that libgl keeps on the device.
pub struct Mesh {
    pub span: Span,
    /// Indices of one byte are stored as two, which every card can read.
    pub widened: bool,
}

const LOOP: u32 = 2;

/// Read one index, which may lie anywhere.
fn index_at(data: &[u8], size: usize, i: usize) -> u32 {
    data[i * size..][..size].iter().rev().fold(0, |all, byte| all << 8 | *byte as u32)
}

pub fn widen(data: &[u8]) -> Vec<u8> {
    data.iter().flat_map(|b| [*b, 0]).collect()
}

impl Gl {
    pub fn shader(&mut self, words: &[u32]) -> Result<u32> {
        let module = unsafe { self.card.device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(words), None)? };
        self.shaders.push(Some(Shader { module, textures: textures_of(words) }));
        Ok(self.shaders.len() as u32)
    }

    pub fn drop_shader(&mut self, id: u32) {
        if let Some(shader) = self.shaders.get_mut(id.wrapping_sub(1) as usize).and_then(Option::take) {
            self.throw(Trash::Shader(shader.module));
        }
    }

    fn layout(&mut self, stride: u32, attribs: &[DrvAttrib]) -> u32 {
        let same = |l: &Layout| l.stride == stride && l.parts.len() == attribs.len()
            && l.parts.iter().zip(attribs).all(|(p, a)| *p == (a.offset, a.components));
        if let Some(i) = self.layouts.iter().position(same) {
            return i as u32;
        }
        self.layouts.push(Layout { stride, parts: attribs.iter().map(|a| (a.offset, a.components)).collect() });
        self.layouts.len() as u32 - 1
    }

    fn pipeline(&mut self, key: PipelineKey, formats: (Option<vk::Format>, bool)) -> Result<vk::Pipeline> {
        if let Some(pipeline) = self.pipelines.get(&key) {
            return Ok(*pipeline);
        }
        let pass = self.pass(PassKey { color: formats.0, depth: formats.1, start: [Start::Keep; 2] })?;
        let module = |id: u32| self.shaders.get(id.wrapping_sub(1) as usize).and_then(Option::as_ref).map(|s| s.module)
            .ok_or(vk::Result::ERROR_UNKNOWN);
        let (vertex, fragment) = self.programs[key.program as usize];
        let stage = |stage, module| vk::PipelineShaderStageCreateInfo::default().stage(stage).module(module).name(c"main");
        let stages = [stage(vk::ShaderStageFlags::VERTEX, module(vertex)?), stage(vk::ShaderStageFlags::FRAGMENT, module(fragment)?)];
        let layout = &self.layouts[key.layout as usize];
        let step = [vk::VertexInputBindingDescription { binding: 0, stride: layout.stride, input_rate: vk::VertexInputRate::VERTEX }];
        let inputs: Vec<_> = layout.parts.iter().enumerate().map(|(i, &(offset, count))| vk::VertexInputAttributeDescription {
            location: i as u32, binding: 0, offset,
            format: match count {
                1 => vk::Format::R32_SFLOAT,
                2 => vk::Format::R32G32_SFLOAT,
                3 => vk::Format::R32G32B32_SFLOAT,
                _ => vk::Format::R32G32B32A32_SFLOAT,
            },
        }).collect();
        let topology = match key.topology {
            0 => vk::PrimitiveTopology::POINT_LIST,
            1 => vk::PrimitiveTopology::LINE_LIST,
            LOOP | 3 => vk::PrimitiveTopology::LINE_STRIP,
            5 => vk::PrimitiveTopology::TRIANGLE_STRIP,
            6 => vk::PrimitiveTopology::TRIANGLE_FAN,
            _ => vk::PrimitiveTopology::TRIANGLE_LIST,
        };
        let mut mix = vk::PipelineColorBlendAttachmentState::default().color_write_mask(
            if key.opaque { vk::ColorComponentFlags::RGBA ^ vk::ColorComponentFlags::A } else { vk::ColorComponentFlags::RGBA });
        if let Some(blend) = key.modes.blend {
            let [from, to, from_alpha, to_alpha] = blend.map(factor);
            mix = mix.blend_enable(true).src_color_blend_factor(from).dst_color_blend_factor(to)
                .src_alpha_blend_factor(from_alpha).dst_alpha_blend_factor(to_alpha);
        }
        let mix = if formats.0.is_some() { &[mix][..] } else { &[] };
        let mut depth = vk::PipelineDepthStencilStateCreateInfo::default();
        if let Some((compare, writes)) = key.modes.depth {
            // The order of the comparisons is the same everywhere.
            depth = depth.depth_test_enable(true).depth_write_enable(writes).depth_compare_op(vk::CompareOp::from_raw(compare as i32));
        }
        let cull = match key.modes.cull.0 {
            0x404 => vk::CullModeFlags::FRONT,
            0x405 => vk::CullModeFlags::BACK,
            0x408 => vk::CullModeFlags::FRONT_AND_BACK,
            _ => vk::CullModeFlags::NONE,
        };
        // Turning the picture over with the viewport keeps the direction.
        let front = if key.modes.cull.1 == 0x900 { vk::FrontFace::CLOCKWISE } else { vk::FrontFace::COUNTER_CLOCKWISE };
        let dynamic = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        // SAFETY: all parts exist and fit each other.
        let pipeline = unsafe {
            self.card.device.create_graphics_pipelines(self.pipeline_cache, &[vk::GraphicsPipelineCreateInfo::default().stages(&stages)
                .vertex_input_state(&vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&step).vertex_attribute_descriptions(&inputs))
                .input_assembly_state(&vk::PipelineInputAssemblyStateCreateInfo::default().topology(topology))
                .viewport_state(&vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1))
                .rasterization_state(&vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0)
                    .cull_mode(cull).front_face(front))
                .multisample_state(&vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1))
                .depth_stencil_state(&depth)
                .color_blend_state(&vk::PipelineColorBlendStateCreateInfo::default().attachments(mix))
                .dynamic_state(&vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic))
                .layout(self.pipeline_layout).render_pass(pass)], None).map_err(|(_, why)| why).and_then(only).inspect_err(crate::device::failure("vkCreateGraphicsPipelines"))?
        };
        self.pipelines.insert(key, pipeline);
        Ok(pipeline)
    }

    /// Everything a draw needs apart from its indices. False if it draws nothing.
    fn prepare(&mut self, mode: u32, stride: u32, attribs: &[DrvAttrib], vertices: (vk::Buffer, u64)) -> Result<bool> {
        let Some(&(_, fragment)) = self.programs.get(self.program as usize) else { return Ok(false) };
        let [x, y, width, height] = self.viewport;
        if width <= 0 || height <= 0 || self.target == (None, None) {
            return Ok(false);
        }
        let textures = self.shaders.get(fragment.wrapping_sub(1) as usize).and_then(Option::as_ref).map_or(0, |s| s.textures);
        for slot in 0..textures {
            let Some((image, _)) = self.slots[slot] else { return Ok(false) };
            self.change(image, State::Read)?;
        }
        self.enter_target()?;
        let list = self.list()?;
        let formats = self.formats();
        let key = PipelineKey {
            program: self.program, layout: self.layout(stride, attribs), topology: mode, modes: self.modes,
            color: formats.0.map_or(-1, vk::Format::as_raw), has_depth: formats.1,
            opaque: self.opaque(),
        };
        let pipeline = self.pipeline(key, formats)?;
        let set = if textures > 0 { self.texture_set(textures)? } else { vk::DescriptorSet::null() };
        if self.bound.uniforms.is_none() || core::mem::take(&mut self.uniforms_changed) {
            let align = self.card.limits.min_uniform_buffer_offset_alignment.max(16);
            let uniforms = core::mem::take(&mut self.uniforms);
            // SAFETY: the same memory as bytes. A program without any still
            // gets a valid place.
            let bytes = unsafe { core::slice::from_raw_parts(uniforms.as_ptr().cast::<u8>(), uniforms.len() * 4) };
            let piece = self.send(bytes, align);
            self.uniforms = uniforms;
            let piece = piece?;
            let place = (piece.uniforms, piece.at as u32);
            unsafe {
                self.card.device.cmd_bind_descriptor_sets(list, vk::PipelineBindPoint::GRAPHICS, self.pipeline_layout, 0, &[place.0], &[place.1]);
            }
            self.bound.uniforms = Some(place);
        }
        let (d, bound) = (&self.card.device, &mut self.bound);
        // SAFETY: the list records inside a pass that fits the pipeline.
        unsafe {
            if bound.pipeline != pipeline {
                d.cmd_bind_pipeline(list, vk::PipelineBindPoint::GRAPHICS, pipeline);
                bound.pipeline = pipeline;
            }
            if textures > 0 && bound.textures != set {
                d.cmd_bind_descriptor_sets(list, vk::PipelineBindPoint::GRAPHICS, self.pipeline_layout, 1, &[set], &[]);
                bound.textures = set;
            }
            if bound.viewport != Some(self.viewport) {
                // Height below zero: up is up, as in OpenGL.
                d.cmd_set_viewport(list, 0, &[vk::Viewport { x: x as f32, y: (y + height) as f32, width: width as f32, height: -(height as f32),
                    min_depth: 0.0, max_depth: 1.0 }]);
                bound.viewport = Some(self.viewport);
            }
            if bound.vertices != vertices {
                d.cmd_bind_vertex_buffers(list, 0, &[vertices.0], &[vertices.1]);
                bound.vertices = vertices;
            }
        }
        Ok(true)
    }

    pub fn draw(&mut self, mode: u32, first: u32, count: u32, stride: u32, attribs: &[DrvAttrib], vertices: (vk::Buffer, u64)) -> Result<()> {
        if mode == LOOP {
            // Vulkan has no closed lines, so the first corner comes once more.
            let around: Vec<u8> = (first..first + count).chain([first]).flat_map(u32::to_le_bytes).collect();
            let piece = self.send(&around, 4)?;
            let indices = Indices { buffer: piece.buffer, at: piece.at, size: 4 };
            return self.draw_indexed(3, count + 1, stride, attribs, vertices, indices);
        }
        if self.prepare(mode, stride, attribs, vertices)? {
            let list = self.list()?;
            unsafe { self.card.device.cmd_draw(list, count, 1, first, 0) };
        }
        Ok(())
    }

    pub fn draw_indexed(&mut self, mode: u32, count: u32, stride: u32, attribs: &[DrvAttrib], vertices: (vk::Buffer, u64), indices: Indices) -> Result<()> {
        if self.prepare(mode, stride, attribs, vertices)? {
            let list = self.list()?;
            let d = &self.card.device;
            let place = (indices.buffer, indices.at, indices.size);
            unsafe {
                if self.bound.indices != place {
                    let kind = if indices.size == 4 { vk::IndexType::UINT32 } else { vk::IndexType::UINT16 };
                    d.cmd_bind_index_buffer(list, indices.buffer, indices.at, kind);
                    self.bound.indices = place;
                }
                d.cmd_draw_indexed(list, count, 1, 0, 0, 0);
            }
        }
        Ok(())
    }

    /// Indices for this turn only, `size` bytes each.
    pub fn send_indices(&mut self, data: &[u8], size: u32) -> Result<Indices> {
        let (wide, size) = if size == 1 { (Some(widen(data)), 2) } else { (None, size) };
        let piece = self.send(wide.as_deref().unwrap_or(data), 4)?;
        Ok(Indices { buffer: piece.buffer, at: piece.at, size })
    }

    /// The indices of a closed line with the first one at the end again.
    pub fn close_loop(&mut self, data: &[u8], size: u32, count: u32) -> Result<Indices> {
        let size = size as usize;
        let around: Vec<u8> = (0..count as usize).chain([0]).flat_map(|i| index_at(data, size, i).to_le_bytes()).collect();
        self.send_indices(&around, 4)
    }

    pub fn mesh(&mut self, data: &[u8], widen_it: bool) -> Result<u32> {
        let wide = if widen_it { widen(data) } else { vec![] };
        let data = if widen_it { &wide[..] } else { data };
        let span = self.mesh_memory.mesh(&self.card, data.len() as u64)?;
        let (_, map) = self.mesh_memory.buffer(span);
        // SAFETY: the span is mapped, new and as long as the data.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), map, data.len()) };
        let mesh = Some(Mesh { span, widened: widen_it });
        let index = match self.free_meshes.pop() {
            Some(index) => {
                self.meshes[index as usize] = mesh;
                index
            }
            None => {
                self.meshes.push(mesh);
                self.meshes.len() as u32 - 1
            }
        };
        Ok(index + 1)
    }

    pub fn drop_mesh(&mut self, id: u32) {
        let index = id.wrapping_sub(1);
        if let Some(mesh) = self.meshes.get_mut(index as usize).and_then(Option::take) {
            self.free_meshes.push(index);
            self.throw(Trash::Mesh(mesh.span));
        }
    }

    pub fn mesh_at(&self, id: u32) -> Option<(&Mesh, vk::Buffer, *mut u8)> {
        let mesh = self.meshes.get(id.wrapping_sub(1) as usize)?.as_ref()?;
        let (buffer, map) = self.mesh_memory.buffer(mesh.span);
        Some((mesh, buffer, map))
    }
}

fn factor(gl: u32) -> vk::BlendFactor {
    use vk::BlendFactor as F;
    match gl {
        1 => F::ONE,
        0x300 => F::SRC_COLOR,
        0x301 => F::ONE_MINUS_SRC_COLOR,
        0x302 => F::SRC_ALPHA,
        0x303 => F::ONE_MINUS_SRC_ALPHA,
        0x304 => F::DST_ALPHA,
        0x305 => F::ONE_MINUS_DST_ALPHA,
        0x306 => F::DST_COLOR,
        0x307 => F::ONE_MINUS_DST_COLOR,
        0x308 => F::SRC_ALPHA_SATURATE,
        _ => F::ZERO,
    }
}
