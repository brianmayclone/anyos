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

    /// Blit a 16×16 ARGB icon at the given position.
    pub fn blit_icon_16(&mut self, icon: &[u32; 256], dst_x: i32, dst_y: i32) {
        let stride = self.width as usize;
        for row in 0..16i32 {
            let py = dst_y + row;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for col in 0..16i32 {
                let px = dst_x + col;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let src = icon[(row * 16 + col) as usize];
                let a = (src >> 24) & 0xFF;
                if a == 0 {
                    continue;
                }
                let idx = py as usize * stride + px as usize;
                if a >= 255 {
                    self.pixels[idx] = src;
                } else {
                    self.pixels[idx] = alpha_blend(src, self.pixels[idx]);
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
