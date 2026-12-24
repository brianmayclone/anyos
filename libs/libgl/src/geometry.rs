//! Vertex programs and triangle setup on all cores.
//!
//! An opaque glDrawArrays only notes where its vertices are. `thread_pool`
//! computes the triangles at the next flush, before it fills any strip. This
//! module knows how to turn three vertices into one entry of its list.

use crate::compiler::backend_jit::{JitContext, JitFn};
use crate::compiler::backend_sw::ShaderExec;
use crate::compiler::ir;
use crate::rasterizer::{to_screen, ClipVertex, Cull, MAX_VARYINGS};
use crate::state::GlContext;
use crate::thread_pool::ScreenTri;
use crate::types::*;

const MAX_FEEDS: usize = 16;

/// Floats of one attribute in a buffer. `size` 0 stands for a constant.
#[derive(Clone, Copy)]
struct Feed {
    data: *const u8,
    stride: usize,
    size: usize,
}

/// Everything the vertices of one draw call need.
#[derive(Clone, Copy)]
pub struct Stage {
    program: JitFn,
    feeds: [Feed; MAX_FEEDS],
    count: usize,
    pub first: usize,
    pub viewport: [i32; 4],
    pub cull: Cull,
    varyings: usize,
}

/// What became of a triangle.
#[derive(PartialEq)]
pub enum Fate {
    Visible,
    Gone,
    /// Reaches behind the camera or far beyond the picture.
    Clip,
}

/// Coordinates up to this multiple of the picture are drawn without cutting.
/// The fill loops stay inside the target by themselves.
pub const GUARD: f32 = 4.0;

impl Stage {
    /// None if this draw call has to run right away.
    pub fn new(ctx: &GlContext, first: i32, count: i32) -> Option<Stage> {
        let nearest = matches!(ctx.depth_func, GL_LESS | GL_LEQUAL);
        if first < 0 || ctx.blend || !ctx.depth_test || !ctx.depth_mask || !nearest {
            return None;
        }
        let program = ctx.shaders.get_program(ctx.current_program).filter(|p| p.linked)?;
        // Textures in a vertex program are looked up through the context.
        if program.vs_ir.as_ref()?.instructions.iter().any(|op| matches!(op, ir::Inst::TexSample(..))) {
            return None;
        }
        if program.attributes.len() > MAX_FEEDS {
            return None;
        }
        let last = first as usize + count as usize - 1;
        let mut feeds = [Feed { data: core::ptr::null(), stride: 0, size: 0 }; MAX_FEEDS];
        for (feed, attribute) in feeds.iter_mut().zip(&program.attributes) {
            let Some(at) = ctx.attribs.get(attribute.location as usize).filter(|a| a.enabled) else { continue };
            let buffer = ctx.buffers.get(at.buffer_id)?;
            if at.typ != GL_FLOAT || !(1..=4).contains(&at.size) || at.stride < 0 || buffer.mapping.is_some() {
                return None;
            }
            let size = at.size as usize;
            let stride = if at.stride == 0 { size * 4 } else { at.stride as usize };
            let end = last.checked_mul(stride)?.checked_add(at.offset)?.checked_add(size * 4)?;
            if end > buffer.data.len() {
                return None;
            }
            *feed = Feed { data: buffer.data[at.offset..].as_ptr(), stride, size };
        }
        Some(Stage {
            program: program.vs_jit.as_ref()?.as_fn(),
            feeds,
            count: program.attributes.len(),
            first: first as usize,
            viewport: [ctx.viewport_x, ctx.viewport_y, ctx.viewport_w, ctx.viewport_h],
            cull: Cull::of(ctx),
            varyings: program.varying_count.min(MAX_VARYINGS),
        })
    }

    fn vertex(&self, at: usize, uniforms: &[[f32; 4]], exec: &mut ShaderExec, out: &mut ClipVertex) {
        let mut attributes = [[0.0f32, 0.0, 0.0, 1.0]; MAX_FEEDS];
        for (value, feed) in attributes.iter_mut().zip(&self.feeds[..self.count]) {
            for c in 0..feed.size {
                // SAFETY: `new` checked the last vertex, and buffers do not
                // change before the flush.
                value[c] = unsafe { feed.data.add(at * feed.stride + c * 4).cast::<f32>().read_unaligned() };
            }
        }
        exec.reset_vertex();
        let mut ctx = JitContext {
            regs: exec.regs.as_mut_ptr() as *mut f32,
            uniforms: uniforms.as_ptr() as *const f32,
            attributes: attributes.as_ptr() as *const f32,
            varyings_in: core::ptr::null(),
            varyings_out: exec.varyings.as_mut_ptr() as *mut f32,
            position: exec.position.as_mut_ptr(),
            frag_color: exec.frag_color.as_mut_ptr(),
            point_size: &mut exec.point_size,
            tex_sample: crate::rasterizer::raster::real_tex_sample as usize,
            discarded: 0,
        };
        // SAFETY: compiled for this program, all pointers live long enough.
        unsafe { (self.program)(&mut ctx) };
        out.position = exec.position;
        out.varyings[..self.varyings].copy_from_slice(&exec.varyings[..self.varyings]);
        out.num_varyings = self.varyings;
    }

    /// Compute triangle number `n` of the draw call.
    pub fn triangle(&self, n: usize, uniforms: &[[f32; 4]], exec: &mut ShaderExec, out: &mut ScreenTri) -> Fate {
        let at = self.first + n * 3;
        self.vertex(at, uniforms, exec, &mut out.v0);
        self.vertex(at + 1, uniforms, exec, &mut out.v1);
        self.vertex(at + 2, uniforms, exec, &mut out.v2);
        let p = [out.v0.position, out.v1.position, out.v2.position];
        let outside = |beyond: fn(&[f32; 4]) -> bool| p.iter().all(beyond);
        if outside(|v| v[0] < -v[3])
            || outside(|v| v[0] > v[3])
            || outside(|v| v[1] < -v[3])
            || outside(|v| v[1] > v[3])
            || outside(|v| v[2] < -v[3])
            || outside(|v| v[2] > v[3])
        {
            return Fate::Gone;
        }
        let simple = |v: &[f32; 4]| {
            let w = v[3];
            w > 1e-5 && v[0].abs() <= GUARD * w && v[1].abs() <= GUARD * w && v[2].abs() <= w
        };
        if !p.iter().all(simple) {
            return Fate::Clip;
        }
        self.place(out)
    }

    /// Screen positions of a triangle in front of the camera.
    pub fn place(&self, tri: &mut ScreenTri) -> Fate {
        let [x, y, w, h] = self.viewport;
        tri.s0 = to_screen(&tri.v0.position, x, y, w, h);
        tri.s1 = to_screen(&tri.v1.position, x, y, w, h);
        tri.s2 = to_screen(&tri.v2.position, x, y, w, h);
        if self.cull.hides(&tri.s0, &tri.s1, &tri.s2) {
            Fate::Gone
        } else {
            Fate::Visible
        }
    }
}
