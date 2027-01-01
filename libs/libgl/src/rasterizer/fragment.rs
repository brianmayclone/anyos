//! Fragment processing: depth test and blending.

use crate::simd::Vec4;
use crate::types::*;

/// Perform the depth test. Returns true if the fragment passes.
pub fn depth_test(frag_depth: f32, buffer_depth: f32, func: GLenum) -> bool {
    match func {
        GL_NEVER => false,
        GL_LESS => frag_depth < buffer_depth,
        GL_EQUAL => (frag_depth - buffer_depth).abs() < 1e-6,
        GL_LEQUAL => frag_depth <= buffer_depth,
        GL_GREATER => frag_depth > buffer_depth,
        GL_NOTEQUAL => (frag_depth - buffer_depth).abs() >= 1e-6,
        GL_GEQUAL => frag_depth >= buffer_depth,
        GL_ALWAYS => true,
        _ => true,
    }
}

/// Alpha blending: combine source (new fragment) with destination (framebuffer).
///
/// Both colors are ARGB u32. Returns blended ARGB u32.
pub fn blend(src: u32, dst: u32, src_factor: GLenum, dst_factor: GLenum) -> u32 {
    // What the sums below give for clear and for solid pixels.
    if (src_factor, dst_factor) == (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA) {
        match src >> 24 {
            0 => return dst,
            255 => return src,
            _ => {}
        }
    }
    let (s, d) = (Vec4::from_argb(src), Vec4::from_argb(dst));
    let (sa, da) = (s.lane(3), d.lane(3));
    let sf = Vec4::splat(blend_factor(src_factor, sa, da));
    let df = Vec4::splat(blend_factor(dst_factor, sa, da));
    s.mul(sf).add(d.mul(df)).to_argb()
}

/// Compute blend factor.
fn blend_factor(factor: GLenum, src_alpha: f32, dst_alpha: f32) -> f32 {
    match factor {
        GL_ZERO => 0.0,
        GL_ONE => 1.0,
        GL_SRC_ALPHA => src_alpha,
        GL_ONE_MINUS_SRC_ALPHA => 1.0 - src_alpha,
        GL_DST_ALPHA => dst_alpha,
        GL_ONE_MINUS_DST_ALPHA => 1.0 - dst_alpha,
        _ => 1.0,
    }
}
