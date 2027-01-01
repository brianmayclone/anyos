//! Mixing of colours and the short way for pictures with a colour in the
//! processor renderer of libgl, against plain arithmetic.
//! Run: rustc +stable --edition 2021 -O --test tests/graphics/gl_tinted.rs -o build/gl_tinted && build/gl_tinted
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/compiler/ir.rs"]
pub mod ir;
#[path = "../../libs/libgl/src/rasterizer/fragment.rs"]
mod fragment;
#[path = "../../libs/libgl/src/simd.rs"]
mod simd;
#[path = "../../libs/libgl/src/rasterizer/tinted.rs"]
mod tinted;
#[path = "../../libs/libgl/src/types.rs"]
mod types;
mod compiler {
    pub use crate::ir;
}
mod state {
    pub const MAX_TEXTURE_UNITS: usize = 8;
}

use ir::{Inst::*, Program};
use tinted::Tinted;
use types::*;

fn parts(pixel: u32) -> [f32; 4] {
    [16, 8, 0, 24].map(|shift| (pixel >> shift & 0xFF) as f32 / 255.0)
}

/// One channel after the other, as the formula of OpenGL says.
fn plain(src: u32, dst: u32, [sf, df]: [fn(f32) -> f32; 2]) -> u32 {
    let (s, d) = (parts(src), parts(dst));
    let c: Vec<u32> = (0..4).map(|i| ((s[i] * sf(s[3]) + d[i] * df(s[3])).clamp(0.0, 1.0) * 255.0) as u32).collect();
    c[3] << 24 | c[0] << 16 | c[1] << 8 | c[2]
}

#[test]
fn mixing_gives_the_same_bits_as_plain_arithmetic() {
    let mut seed = 1u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed ^ seed >> 15
    };
    for n in 0..400_000u32 {
        let (src, dst) = (next() & 0xFF_FFFF | n << 24, next());
        assert_eq!(fragment::blend(src, dst, GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA), plain(src, dst, [|a| a, |a| 1.0 - a]), "{src:08x} over {dst:08x}");
        assert_eq!(fragment::blend(src, dst, GL_SRC_ALPHA, GL_ONE), plain(src, dst, [|a| a, |_| 1.0]), "{src:08x} on {dst:08x}");
    }
}

#[test]
fn every_pixel_survives_the_way_through_the_registers() {
    for byte in 0..256u32 {
        let pixel = byte | (255 - byte) << 8 | (byte ^ 0x5A) << 16 | byte.reverse_bits() & 0xFF00_0000;
        assert_eq!(simd::Vec4::from_argb(pixel).to_argb(), pixel);
        assert_eq!(simd::Vec4::bytes_of(pixel).to_bytes(), pixel);
    }
    assert_eq!(simd::Vec4::load(&[-1.0, 2.0, f32::NAN, 1e9]).to_argb(), 0xFF00_FF00);
}

/// `vec4(c.rgb * color.rgb, c.a * color.a)` as the compiler writes it.
fn picture() -> Program {
    Program {
        instructions: vec![
            LoadUniform(2, 1), LoadVarying(0, 0), LoadVarying(1, 1), TexSample(5, 2, 0), Mov(4, 5), Swizzle(5, 4, [0, 1, 2, 0], 3),
            Swizzle(7, 1, [0, 1, 2, 0], 3), Mul(8, 5, 7), Swizzle(9, 4, [3, 0, 0, 0], 1), Swizzle(10, 1, [3, 0, 0, 0], 1), Mul(11, 9, 10),
            Mov(6, 8), Swizzle(12, 11, [0; 4], 4), WriteMask(6, 12, 8), Mov(3, 6), StoreFragColor(3),
        ],
        guards: vec![], num_regs: 13, attributes: vec![], varyings: vec![], uniforms: vec![], arrays: vec![], locals: vec![],
    }
}

#[test]
fn only_a_picture_times_a_colour_takes_the_short_way() {
    let uniforms = [[0.0; 4], [3.0, 0.0, 0.0, 0.0]];
    let mut bound = [0; state::MAX_TEXTURE_UNITS];
    bound[3] = 42;
    let of = |p: &Program| Tinted::of(p, &uniforms, &bound);
    assert_eq!(of(&picture()), Some(Tinted { texture: 42, place: 0, color: 1 }));
    assert_eq!(Tinted::of(&picture(), &uniforms, &[0; state::MAX_TEXTURE_UNITS]), None, "no picture");
    let changes: [(usize, ir::Inst); 6] = [
        (7, Add(8, 5, 7)),
        (5, Swizzle(5, 4, [1, 0, 2, 0], 3)),
        (8, Swizzle(9, 4, [0; 4], 1)),
        (13, WriteMask(6, 12, 4)),
        (3, TexSample(5, 2, 2)),
        (15, Discard),
    ];
    for (at, step) in changes {
        let mut p = picture();
        p.instructions[at] = step;
        assert_eq!(of(&p), None, "step {at}");
    }
}
