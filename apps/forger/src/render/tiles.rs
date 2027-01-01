//! The pictures of the materials: coarse ones first, the large ones follow.

use libgl_client as gl;
use super::program::tiles;
use super::{Renderer, layers};

impl Renderer {
    /// Are the large pictures of the materials still on their way?
    pub fn refining(&self) -> bool {
        self.reader.is_some() || self.upload.is_some()
    }

    /// Take over the large pictures of the materials, at most one per frame.
    pub fn refine(&mut self) {
        if let Some(mut upload) = self.upload.take() {
            if !upload.step() {
                self.upload = Some(upload);
                return;
            }
            let error = gl::get_error();
            anyos_std::println!("forger: layers {} on the card, {} points, error {}", upload.kind, upload.side(), error);
            if error == gl::GL_NO_ERROR {
                self.replace_tiles(upload.kind, upload.id);
            } else {
                // The coarse ones stay.
                gl::delete_textures(&[upload.id]);
            }
            return;
        }
        use crate::textures::{store::HEAD, HIGH, WIDE};
        let Some(reader) = &mut self.reader else { return };
        let Some((i, file)) = reader.next() else {
            if reader.done() {
                self.reader = None;
            }
            return;
        };
        if self.layered {
            self.upload = Some(layers::Upload::new(i, file));
            return;
        }
        let begin = anyos_std::sys::uptime_ms();
        self.replace_tiles(i, tiles(WIDE, HIGH, &file[HEAD..], 5));
        anyos_std::println!("forger: large picture {} taken over in {} ms", i, anyos_std::sys::uptime_ms().wrapping_sub(begin));
    }

    pub(super) fn replace_tiles(&mut self, kind: usize, fresh: u32) {
        let place = match kind {
            0 => &mut self.terrain_tex,
            1 => &mut self.normal_tex,
            _ => &mut self.stuff_tex,
        };
        let old = core::mem::replace(place, fresh);
        gl::delete_textures(&[old]);
    }

    pub(super) fn kind_of_tiles(&self) -> u32 {
        if self.layered { gl::GL_TEXTURE_2D_ARRAY } else { gl::GL_TEXTURE_2D }
    }
}
