//! Draw command dispatch.
//!
//! Dispatches draw calls to either a loaded hardware driver (.drv) or the
//! software rasterizer, depending on whether a driver is active.

use crate::state::GlContext;
use crate::types::*;
use crate::rasterizer;
use crate::drv_loader::{self, DrvAttrib, GpuDrv};

fn mapped_inputs(ctx: &GlContext, indexed: bool) -> bool {
    let busy = |id| ctx.buffers.get(id).is_some_and(|b| b.busy());
    (indexed && busy(ctx.bound_element_buffer))
        || ctx.attribs.iter().any(|a| a.enabled && busy(a.buffer_id))
}

/// Execute glDrawArrays.
pub fn draw_arrays(ctx: &mut GlContext, mode: GLenum, first: GLint, count: GLsizei) {
    if mapped_inputs(ctx, false) { return ctx.set_error(GL_INVALID_OPERATION); }
    if !crate::targets::sync(ctx) { return ctx.set_error(0x0506); }
    if unsafe { crate::USE_HW_BACKEND } {
        draw_arrays_hw(ctx, mode, first, count);
    } else {
        rasterizer::draw(ctx, mode, first, count);
    }
}

/// Execute glDrawElements.
pub fn draw_elements(
    ctx: &mut GlContext,
    mode: GLenum,
    count: GLsizei,
    type_: GLenum,
    offset: usize,
) {
    if mapped_inputs(ctx, true) { return ctx.set_error(GL_INVALID_OPERATION); }
    if !crate::targets::sync(ctx) { return ctx.set_error(0x0506); }
    if unsafe { crate::USE_HW_BACKEND } {
        draw_elements_hw(ctx, mode, count, type_, offset);
    } else {
        rasterizer::draw_elements(ctx, mode, count, type_, offset);
    }
}

// ── Hardware draw path via drv_loader ──────────────────────────────────

/// Hand over all levels of a texture that has them. `None` leaves it to the
/// upload of a single level.
fn upload_levels(drv: &GpuDrv, id: u32, t: &crate::texture::GlTexture) -> Option<u32> {
    let upload = drv.drv_upload_mips?;
    drv.drv_bind_sampler_v2?;
    let count = t.mip_count.min(t.max_level + 1);
    if count < 2 || t.internal_format == GL_DEPTH_COMPONENT { return None; }
    let mut levels = [core::ptr::null(); crate::texture::MAX_MIP_LEVELS];
    levels[0] = t.data.as_ptr();
    for i in 1..count {
        let (w, h) = ((t.width >> i).max(1), (t.height >> i).max(1));
        if (t.mip_widths[i - 1], t.mip_heights[i - 1]) != (w, h)
            || t.mip_data[i - 1].len() != (w * h) as usize { return None; }
        levels[i] = t.mip_data[i - 1].as_ptr();
    }
    let resource = upload(id, levels.as_ptr(), count as u32, t.width, t.height);
    (resource != 0).then_some(resource)
}

/// Bind every input the fragment program can sample. A predicated texture
/// fetch may still execute when its result is discarded, so an incomplete
/// binding must never inherit the previous draw's view (possibly a depth map).
fn bind_textures_hw(ctx: &GlContext, drv: &GpuDrv) -> Result<(), GLenum> {
    let prog = ctx.shaders.get_program(ctx.current_program).ok_or(GL_INVALID_OPERATION)?;
    let Some(fs_ir) = &prog.fs_ir else { return Ok(()); };
    let (slots, count) = crate::compiler::backend_tgsi::sampler_uniforms(fs_ir);
    let arrays = crate::compiler::backend_tgsi::sampler_arrays(fs_ir);
    if count == 0 { return Ok(()); }
    let upload = drv.drv_upload_texture.ok_or(GL_INVALID_OPERATION)?;

    for (slot, &uniform) in slots[..count].iter().enumerate() {
        let tgsi_slot = slot as u32;
        // A depth sampler bound to GL unit 7 may occupy TGSI slot 1 or 0.
        let mut base = 0;
        let tex_id = prog.uniforms.iter().find_map(|u| {
            let at = base;
            base += match u.size { 16 => 4, 9 => 3, _ => 1 };
            (Some(at) == uniform).then_some(u.sampler_unit as usize)
        }).and_then(|unit| {
            let table = if arrays[slot] { &ctx.bound_arrays } else { &ctx.bound_textures };
            table.get(unit).copied()
        }).unwrap_or(0);
        let shadow = tex_id != 0 && tex_id == ctx.shadow_depth_tex_id;
        if shadow && ctx.shadow_map_ready && !ctx.shadow_pass_active {
            if let Some(bind_shadow) = drv.drv_shadow_bind {
                bind_shadow(tgsi_slot);
                continue;
            }
        }

        let mut wrap = None;
        let texture = ctx.textures.get(tex_id)
            .filter(|t| !shadow && (t.stored != 0 || !t.data.is_empty()) && t.width > 0 && t.height > 0)
            .filter(|t| arrays[slot] == (t.layers != 0));
        // There is no replacement for a missing array.
        if arrays[slot] && texture.is_none() { return Err(GL_INVALID_OPERATION); }
        let (res_id, min, mag) = if let Some(t) = texture {
            let id = if t.stored != 0 {
                t.stored
            } else if t.rendered && drv.drv_target_create.is_some() {
                crate::targets::resource(drv, tex_id, t)
            } else {
                upload_levels(drv, tex_id, t).unwrap_or_else(|| {
                    upload(tex_id, t.data.as_ptr().cast(), (t.data.len() * 4) as u32, t.width, t.height)
                })
            };
            wrap = Some((t.wrap_s, t.wrap_t));
            (id, t.min_filter, t.mag_filter)
        } else {
            // TextureStore names index an allocated Vec. Reserve two private
            // cache keys for opaque black and a fully lit depth of one.
            let pixel: u32 = if shadow { 0xffff_ffff } else { 0xff00_0000 };
            let key = u32::MAX - shadow as u32;
            (upload(key, (&pixel as *const u32).cast(), 4, 1, 1), GL_NEAREST, GL_NEAREST)
        };
        if res_id == 0 || res_id == u32::MAX { return Err(GL_OUT_OF_MEMORY); }
        if let (Some((s, t)), Some(bind)) = (wrap, drv.drv_bind_sampler_v2) {
            // Sampling the texture that is being drawn has no defined result.
            if bind(tgsi_slot, res_id, min, mag, s, t) == 0 { return Err(GL_INVALID_OPERATION); }
        } else if let Some(filtered) = drv.drv_bind_sampler_filtered {
            filtered(tgsi_slot, res_id, min, mag);
        } else {
            drv.drv_bind_sampler_view.ok_or(GL_INVALID_OPERATION)?(tgsi_slot, res_id);
        }
    }
    Ok(())
}

/// Upload all uniform values to the hardware driver as a constant buffer.
///
/// Packs uniforms into a contiguous vec4 array matching the TGSI slot layout:
/// mat4 = 4 consecutive vec4 slots, mat3 = 3 slots, everything else = 1 slot.
/// Slot offsets are cumulative (same order as the compiler assigns LoadUniform indices).
fn upload_uniforms(ctx: &GlContext, drv: &GpuDrv) {
    let prog_id = ctx.current_program;
    let program = match ctx.shaders.get_program(prog_id) {
        Some(p) if p.linked => p,
        _ => return,
    };
    if program.uniforms.is_empty() { return; }

    // Compute cumulative slot offsets matching the TGSI backend assignment.
    // mat4 = 4 vec4 slots, mat3 = 3 vec4 slots (padded), all others = 1 slot.
    let mut slot_offsets: alloc::vec::Vec<u32> = alloc::vec::Vec::with_capacity(program.uniforms.len());
    let mut total_slots = 0u32;
    for u in &program.uniforms {
        slot_offsets.push(total_slots);
        total_slots += match u.size {
            16 => 4,
            9  => 3,
            _  => 1,
        };
    }

    // Build contiguous float buffer (total_slots * 4 floats)
    let mut buf: alloc::vec::Vec<f32> = alloc::vec![0.0; total_slots as usize * 4];
    for (i, u) in program.uniforms.iter().enumerate() {
        let base = slot_offsets[i] as usize * 4;
        match u.size {
            16 => {
                for j in 0..16 {
                    if base + j < buf.len() { buf[base + j] = u.value[j]; }
                }
            }
            9 => {
                for row in 0..3 {
                    for col in 0..3 {
                        let idx = base + row * 4 + col;
                        if idx < buf.len() { buf[idx] = u.value[row * 3 + col]; }
                    }
                }
            }
            _ => {
                for j in 0..4 {
                    if base + j < buf.len() { buf[base + j] = u.value[j]; }
                }
            }
        }
    }

    (drv.drv_set_uniform_f32)(0, total_slots, buf.as_ptr());
}

/// Recognize a single interleaved FLOAT stream, including depth-only draws
/// which select a subset of a larger vertex layout.
fn float_stream(
    ctx: &GlContext, program: &crate::shader::GlProgram,
) -> Option<(u32, u32, alloc::vec::Vec<DrvAttrib>)> {
    let first = ctx.attribs.get(program.attributes.first()?.location as usize)?;
    if first.buffer_id == 0 || first.stride <= 0 { return None; }
    let stride = first.stride as u32;
    let mut attrs = alloc::vec::Vec::with_capacity(program.attributes.len());
    for attr in &program.attributes {
        let a = ctx.attribs.get(attr.location as usize)?;
        if !a.enabled || a.buffer_id != first.buffer_id || a.stride != first.stride
            || a.typ != GL_FLOAT || !(1..=4).contains(&a.size) || a.offset % 4 != 0
            || a.offset.checked_add(a.size as usize * 4)? > stride as usize
        {
            return None;
        }
        attrs.push(DrvAttrib {
            location: attr.location as u32,
            components: a.size as u32,
            attr_type: a.typ,
            offset: a.offset as u32,
            normalized: 0,
        });
    }
    Some((first.buffer_id, stride, attrs))
}

/// Hardware-accelerated draw arrays via loaded .drv.
fn draw_arrays_hw(ctx: &mut GlContext, mode: GLenum, first: GLint, count: GLsizei) {
    if first < 0 || count <= 0 || first.checked_add(count).is_none() { return; }

    let drv = match drv_loader::drv() {
        Some(d) => d,
        None => {
            rasterizer::draw(ctx, mode, first, count);
            return;
        }
    };

    let prog_id = ctx.current_program;
    let program = match ctx.shaders.get_program(prog_id) {
        Some(p) if p.linked => p,
        _ => return,
    };

    // Upload state
    if let Err(err) = bind_textures_hw(ctx, drv) { ctx.set_error(err); return; }
    upload_uniforms(ctx, drv);

    let attrib_count = program.attributes.len();
    if let Some((id, stride, attrs)) = float_stream(ctx, program) {
        let Some(buf) = ctx.buffers.get_mut(id) else { return; };
        let start = first as usize * stride as usize;
        let end = start + count as usize * stride as usize;
        if end > buf.data.len() { return; }
        if let (Some(upload), Some(draw), Some(_)) =
            (drv.drv_upload_vbo, drv.drv_draw_vbo, drv.drv_destroy_vbo)
        {
            let resource = buf.resident(false, stride, upload);
            if resource != 0 {
                draw(mode, first as u32, count as u32, resource, stride,
                    attrs.as_ptr(), attrib_count as u32);
                return;
            }
        }
        // The transient path receives only the selected vertex range.
        // Non-VirGL drivers still require the original packed vec4 layout.
        if drv.drv_draw_vbo.is_some() || attrs.iter().all(|a| a.components == 4) {
            (drv.drv_draw_arrays)(mode, 0, count as u32, buf.data[start..end].as_ptr(),
                stride, attrs.as_ptr(), attrib_count as u32);
            return;
        }
    }

    // Slow fallback: collect vertex data per-attribute (for multi-VBO or non-interleaved)
    let vertex_stride = (attrib_count * 4 * 4) as u32;

    let mut vertex_data: alloc::vec::Vec<f32> = alloc::vec::Vec::with_capacity(
        (count as usize) * attrib_count * 4
    );
    for vi in first..(first + count) {
        for attr in &program.attributes {
            let loc = attr.location as usize;
            if loc < ctx.attribs.len() && ctx.attribs[loc].enabled {
                let va = &ctx.attribs[loc];
                let fetched = crate::rasterizer::vertex::fetch_single_attribute(
                    ctx, va.size, va.typ, va.stride, va.offset, va.buffer_id, vi as u32,
                );
                vertex_data.extend_from_slice(&fetched);
            } else {
                vertex_data.extend_from_slice(&[0.0, 0.0, 0.0, 1.0]);
            }
        }
    }

    let mut attribs: alloc::vec::Vec<DrvAttrib> = alloc::vec::Vec::with_capacity(attrib_count);
    for (ai, attr) in program.attributes.iter().enumerate() {
        attribs.push(DrvAttrib {
            location: attr.location as u32,
            components: 4,
            attr_type: GL_FLOAT,
            offset: (ai * 16) as u32,
            normalized: 0,
        });
    }

    let vb_bytes = unsafe {
        core::slice::from_raw_parts(vertex_data.as_ptr() as *const u8, vertex_data.len() * 4)
    };

    (drv.drv_draw_arrays)(
        mode, 0, count as u32,
        vb_bytes.as_ptr(), vertex_stride,
        attribs.as_ptr(), attribs.len() as u32,
    );
}

/// Hardware-accelerated indexed draw via loaded .drv.
fn draw_elements_hw(
    ctx: &mut GlContext,
    mode: GLenum,
    count: GLsizei,
    type_: GLenum,
    offset: usize,
) {
    if count <= 0 { return; }

    let drv = match drv_loader::drv() {
        Some(d) => d,
        None => {
            rasterizer::draw_elements(ctx, mode, count, type_, offset);
            return;
        }
    };

    let prog_id = ctx.current_program;
    let program = match ctx.shaders.get_program(prog_id) {
        Some(p) if p.linked => p,
        _ => return,
    };

    let ebo_id = ctx.bound_element_buffer;
    let Some(ebo) = ctx.buffers.get(ebo_id) else { return; };
    let index_size = match type_ {
        GL_UNSIGNED_BYTE => 1,
        GL_UNSIGNED_SHORT => 2,
        GL_UNSIGNED_INT => 4,
        _ => return,
    };
    let Some(end) = offset.checked_add(count as usize * index_size) else { return; };
    if end > ebo.data.len() { return; }
    let index_data = &ebo.data;

    // Find max index to know how many vertices to fetch
    let mut max_index: u32 = 0;
    for i in 0..count as usize {
        let idx = crate::rasterizer::read_index(index_data, type_, offset, i);
        if idx > max_index { max_index = idx; }
    }

    let attrib_count = program.attributes.len();
    let vertex_stride = (attrib_count * 4 * 4) as u32;
    let num_verts = max_index as usize + 1;
    if let (Some(upload_v), Some(upload_i), Some(draw), Some(_)) =
        (drv.drv_upload_vbo, drv.drv_upload_ibo, drv.drv_draw_indexed_vbo, drv.drv_destroy_vbo)
    {
        if let Some((id, stride, attrs)) = float_stream(ctx, program) {
            let Some(vbo) = ctx.buffers.get(id) else { return; };
            if num_verts * stride as usize > vbo.data.len() { return; }
            if ebo_id != id && ebo.usage == GL_STATIC_DRAW && vbo.usage == GL_STATIC_DRAW
                && offset % index_size == 0 && end <= u32::MAX as usize
            {
                let v = ctx.buffers.get_mut(id).unwrap().resident(false, stride, upload_v);
                let i = ctx.buffers.get_mut(ebo_id).unwrap().resident(true, index_size as u32, upload_i);
                if v != 0 && i != 0 {
                    if let Err(err) = bind_textures_hw(ctx, drv) { ctx.set_error(err); return; }
                    upload_uniforms(ctx, drv);
                    draw(mode, count as u32, max_index, v, stride, i, index_size as u32,
                        offset as u32, attrs.as_ptr(), attrs.len() as u32);
                    return;
                }
            }
        }
    }

    // Fetch all referenced vertices
    let mut vertex_data: alloc::vec::Vec<f32> = alloc::vec::Vec::with_capacity(
        num_verts * attrib_count * 4
    );
    for vi in 0..num_verts {
        for attr in &program.attributes {
            let loc = attr.location as usize;
            if loc < ctx.attribs.len() && ctx.attribs[loc].enabled {
                let va = &ctx.attribs[loc];
                let fetched = crate::rasterizer::vertex::fetch_single_attribute(
                    ctx, va.size, va.typ, va.stride, va.offset, va.buffer_id, vi as u32,
                );
                vertex_data.extend_from_slice(&fetched);
            } else {
                vertex_data.extend_from_slice(&[0.0, 0.0, 0.0, 1.0]);
            }
        }
    }

    // Build DrvAttrib descriptors
    let mut attribs: alloc::vec::Vec<DrvAttrib> = alloc::vec::Vec::with_capacity(attrib_count);
    for (ai, attr) in program.attributes.iter().enumerate() {
        attribs.push(DrvAttrib {
            location: attr.location as u32,
            components: 4,
            attr_type: GL_FLOAT,
            offset: (ai * 16) as u32,
            normalized: 0,
        });
    }

    let vb_bytes = unsafe {
        core::slice::from_raw_parts(vertex_data.as_ptr() as *const u8, vertex_data.len() * 4)
    };

    // Pass index data starting at the offset
    let index_start = &ctx.buffers.get(ebo_id).unwrap().data[offset..end];

    if let Err(err) = bind_textures_hw(ctx, drv) { ctx.set_error(err); return; }
    upload_uniforms(ctx, drv);

    (drv.drv_draw_elements)(
        mode, count as u32, type_,
        index_start.as_ptr(),
        vb_bytes.as_ptr(), vertex_stride,
        attribs.as_ptr(), attribs.len() as u32,
    );
}
