//! Local ARGB framebuffer with 2D drawing primitives for notification banners.

use alloc::vec;
use alloc::vec::Vec;

/// Fully transparent pixel.
const COLOR_TRANSPARENT: u32 = 0x00000000;

pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Framebuffer {
            width,
            height,
            pixels: vec![COLOR_TRANSPARENT; (width as usize).saturating_mul(height as usize)],
        }
    }

    /// Start over with this size. Every pixel is transparent.
    pub fn reset(&mut self, width: u32, height: u32) {
        *self = Self::new(width, height);
    }

    /// Draw a square ARGB icon of any size as a square with this side.
    pub fn blit_icon(&mut self, icon: &[u32], x: i32, y: i32, side: u32) {
        let from = icon.len().isqrt() as u32;
        if from == 0 || x < 0 || y < 0 || x as u32 + side > self.width || y as u32 + side > self.height {
            return;
        }
        for row in 0..side {
            let start = ((y as u32 + row) * self.width + x as u32) as usize;
            let line = &icon[(row * from / side * from) as usize..][..from as usize];
            for (col, dst) in self.pixels[start..start + side as usize].iter_mut().enumerate() {
                let src = line[col * from as usize / side as usize];
                if src >> 24 != 0 {
                    *dst = alpha_blend(src, *dst);
                }
            }
        }
    }

    /// Render text into the framebuffer via the system font renderer.
    pub fn draw_text(
        &mut self,
        font_id: u16,
        font_size: u16,
        x: i32,
        y: i32,
        color: u32,
        text: &str,
    ) {
        anyos_std::ui::window::font_render_buf(
            font_id,
            font_size,
            &mut self.pixels,
            self.width,
            self.height,
            x,
            y,
            color,
            text,
        );
    }
}

/// Alpha-blend src over dst (ARGB format).
#[inline(always)]
pub fn alpha_blend(src: u32, dst: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let inv = 255 - sa;
    let or = (sr * sa + dr * inv) / 255;
    let og = (sg * sa + dg * inv) / 255;
    let ob = (sb * sa + db * inv) / 255;
    let oa = sa + ((dst >> 24) & 0xFF) * inv / 255;
    (oa << 24) | (or << 16) | (og << 8) | ob
}
