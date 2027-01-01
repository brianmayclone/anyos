//! The little that anySky needs from OpenGL. The program around the game
//! implements it, once for anyOS and once for other systems.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    Off,
    /// Covers by its alpha.
    Over,
    /// Only makes brighter.
    Glow,
}

/// Uniforms that name a texture unit.
pub const SAMPLERS: [&str; 6] = ["uShade", "uSigns", "uCloud", "uMask", "uSkin", "uPicture"];

pub trait Gl {
    /// Start a picture of this size, everything cleared.
    fn begin(&mut self, width: i32, height: i32);
    /// Vertices are floats in the order of `inputs`: name and count.
    fn program(&mut self, vertex: &str, fragment: &str, inputs: &'static [(&'static str, i32)]) -> u32;
    /// Load floats into this buffer or into a new one.
    fn mesh(&mut self, old: Option<u32>, data: &[f32], often: bool) -> u32;
    /// Load red, green, blue, alpha into this texture or into a new one.
    fn texture(&mut self, old: Option<u32>, size: [i32; 2], pixels: &[u8], repeat: bool) -> u32;
    /// Replace only a part of a texture.
    fn patch(&mut self, texture: u32, at: [i32; 2], size: [i32; 2], pixels: &[u8]);
    fn bind(&mut self, unit: u32, texture: u32);
    /// 1, 2, 3 or 4 numbers, or a matrix of 16.
    fn set(&mut self, program: u32, name: &'static str, value: &[f32]);
    fn state(&mut self, blend: Blend, depth_test: bool, depth_write: bool, cull: bool);
    /// Triangles.
    fn draw(&mut self, program: u32, mesh: u32, first: i32, count: i32);
}
