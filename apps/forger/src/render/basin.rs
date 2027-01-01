//! Hands the hollows around the camera to the shader of the land, see
//! `libforger::hollows`: where puddles stand, and how high the land is that
//! they mirror and that snow lies on. And where leaves lie below trees.

use crate::hollows::{Hollows, SIDE, WIDE};
use crate::weather::Weather;
use crate::world::World;
use libgl_client as gl;

/// Texture unit of the map.
const UNIT: u32 = 11;
/// Rows of blocks for one picture.
const ROWS: usize = 12;
/// Look again after so many milliseconds, somebody may have dug.
const AGAIN: u32 = 4000;

#[derive(Default)]
pub struct Basin {
    texture: u32,
    shown: Option<[i32; 2]>,
    next: Option<Hollows>,
    then: u32,
    /// Made while it was dry, without any depths.
    dry: bool,
}

impl Basin {
    pub fn look(&mut self, world: &World, w: &Weather, x: f32, z: f32, now: u32, leaves: bool) {
        let dry = w.wet <= 0.0 && w.snow <= 0.0;
        if dry && !leaves {
            return;
        }
        if let Some(mut next) = self.next.take() {
            if !next.look(world, ROWS) {
                self.next = Some(next);
                return;
            }
            let picture = next.picture(dry);
            self.dry = dry;
            if self.texture == 0 {
                self.texture = super::program::texture(SIDE as u32, SIDE as u32, &picture, gl::GL_LINEAR);
                gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
                for side in [gl::GL_TEXTURE_WRAP_S, gl::GL_TEXTURE_WRAP_T] {
                    gl::tex_parameteri(gl::GL_TEXTURE_2D, side, gl::GL_CLAMP_TO_EDGE as i32);
                }
            } else {
                gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
                gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, SIDE as i32, SIDE as i32, 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, &picture);
            }
            self.shown = Some(next.from);
            self.then = now;
            return;
        }
        let middle = |from: i32, at: f32| (at - (from + WIDE / 2) as f32).abs();
        let left = self.shown.is_none_or(|[a, b]| middle(a, x).max(middle(b, z)) > 14.0);
        if left || self.dry && !dry || now.wrapping_sub(self.then) > AGAIN {
            self.next = Some(Hollows::around(x, z));
        }
    }

    pub fn bind(&self, program: u32) {
        let at = |name| gl::get_uniform_location(program, name);
        let [x, z] = self.shown.unwrap_or_default();
        gl::uniform3f(at("uBasinFrom"), x as f32, z as f32, self.shown.is_some() as u8 as f32);
        gl::uniform1i(at("uBasin"), UNIT as i32);
        gl::active_texture(gl::GL_TEXTURE0 + UNIT);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
        gl::active_texture(gl::GL_TEXTURE0);
    }
}
