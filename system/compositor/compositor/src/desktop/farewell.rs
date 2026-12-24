//! The screen while the computer switches off or restarts: the desktop fades,
//! then the logo and the ring stand where the start shows them.
use super::{cursors::CursorShape, theme, Desktop};
use crate::compositor::{alpha_blend, Rect};
use alloc::{vec, vec::Vec};
use anyos_std::ui::window::{font_measure, font_render_buf};

const BLACK: u32 = 0xFF00_0000;
const QUIET: u32 = 0xFF9A_9AA0;
/// As in kernel/src/drivers/boot_console.rs, here in logical pixels
const RING_BELOW: u32 = 40;
const RING_RADIUS: i32 = 18;
const DOT: i32 = 2;
const DOTS: usize = 12;
const TAIL: [u32; 5] = [255, 190, 130, 70, 30];
const TURN: [i32; DOTS] = [0, 512, 887, 1024, 887, 512, 0, -512, -887, -1024, -887, -512];

pub(crate) struct Farewell {
    /// One per display
    layers: Vec<u32>,
    /// Centre of the ring on the first display
    ring: (i32, i32),
    phase: usize,
}

/// Straight ARGB pixels with their width and height
type Picture = (Vec<u32>, u32, u32);

fn logo() -> Option<Picture> {
    let data = super::read_file_bounded("/System/media/anyos_w.png", 64 * 1024)?;
    let info = libimage_client::probe(&data)?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w.checked_mul(h)? > 64 * 1024 {
        return None;
    }
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut pixels, &mut scratch).ok()?;
    Some((pixels, w, h))
}

/// A white picture on black, enlarged without steps
fn enlarge(coverage: &dyn Fn(u32, u32) -> u32, (w, h): (u32, u32), (x, y): (u32, u32), size: (u32, u32)) -> u32 {
    let at = |v: u32, from: u32, to: u32| {
        let p = ((2 * v + 1) * from * 128 / to).saturating_sub(128);
        (p >> 8, p & 255)
    };
    let ((x, fx), (y, fy)) = (at(x, w, size.0), at(y, h, size.1));
    let row = |y: u32| coverage(x, y) * (256 - fx) + coverage((x + 1).min(w - 1), y) * fx;
    (row(y) * (256 - fy) + row((y + 1).min(h - 1)) * fy) >> 16
}

impl Farewell {
    /// Invisible at first, see `show`. The caller holds the desktop.
    pub(crate) fn new(desktop: &mut Desktop, text: &str) -> Self {
        let screens: Vec<_> = desktop.compositor.outputs.iter().filter(|o| o.mirror_of.is_none())
            .map(|o| (o.primary, o.virtual_x, o.virtual_y, o.fb_width, o.fb_height)).collect();
        let mut layers = Vec::new();
        let mut ring = (0, 0);
        for (primary, x, y, w, h) in screens {
            let (w, h) = if primary { (desktop.screen_width, desktop.screen_height) } else { (w, h) };
            let mut pixels = vec![BLACK; (w * h) as usize];
            if primary {
                ring = draw(&mut pixels, w, h, text);
            }
            let id = desktop.compositor.add_layer_with_pixels(x, y, w, h, false, pixels);
            desktop.compositor.set_layer_opacity(id, 0);
            // The first one is the one with the ring.
            layers.insert(if primary { 0 } else { layers.len() }, id);
        }
        desktop.set_cursor_shape(CursorShape::Hidden);
        Self { layers, ring, phase: 0 }
    }

    pub(crate) fn show(&self, desktop: &mut Desktop, opacity: u8) {
        for &id in &self.layers {
            desktop.compositor.raise_layer(id);
            desktop.compositor.set_layer_opacity(id, opacity);
        }
    }

    /// The next position of the ring
    pub(crate) fn turn(&mut self, desktop: &mut Desktop) {
        let Some(&id) = self.layers.first() else { return };
        let Some(layer) = desktop.compositor.get_layer(id) else { return };
        let (w, h) = (layer.width as i32, layer.height as i32);
        let (cx, cy) = self.ring;
        let (radius, dot) = (theme::scale_i32(RING_RADIUS), theme::scale_i32(DOT));
        let reach = radius + dot + 2;
        if cx < reach || cy < reach || cx + reach >= w || cy + reach >= h {
            return;
        }
        self.phase = (self.phase + 1) % DOTS;
        desktop.compositor.raise_layer(id);
        // The mouse may have moved over a window.
        desktop.set_cursor_shape(CursorShape::Hidden);
        let Some(pixels) = desktop.compositor.layer_pixels(id) else { return };
        for y in cy - reach..=cy + reach {
            pixels[(y * w + cx - reach) as usize..=(y * w + cx + reach) as usize].fill(BLACK);
        }
        for (n, light) in TAIL.into_iter().enumerate().rev() {
            let at = (self.phase + DOTS - n) % DOTS;
            // Sixteenths of a pixel, so the dots are round at every scale
            let x = cx * 16 + TURN[at] * radius / 64;
            let y = cy * 16 - TURN[(at + 3) % DOTS] * radius / 64;
            for py in (y / 16 - dot - 1)..=(y / 16 + dot + 1) {
                for px in (x / 16 - dot - 1)..=(x / 16 + dot + 1) {
                    let (dx, dy) = (px * 16 - x, py * 16 - y);
                    let edge = dot * 16 + 8;
                    let inside = (edge * edge - dx * dx - dy * dy) / (2 * edge);
                    let cover = inside.clamp(0, 16) as u32 * light / 16;
                    let old = &mut pixels[(py * w + px) as usize];
                    *old = alpha_blend(cover << 24 | 0xFF_FFFF, *old);
                }
            }
        }
        let side = (2 * reach + 1) as u32;
        desktop.compositor.mark_layer_dirty(id);
        desktop.compositor.add_layer_damage(id, Rect::new(cx - reach, cy - reach, side, side));
    }
}

/// Logo and text. Returns the centre of the ring between them.
fn draw(pixels: &mut [u32], w: u32, h: u32, text: &str) -> (i32, i32) {
    let mut below = h / 2;
    if let Some((logo, lw, lh)) = logo() {
        let (bw, bh) = (theme::scale(lw), theme::scale(lh));
        if bw <= w && bh <= h {
            let (left, top) = ((w - bw) / 2, (h - bh) / 2);
            let coverage = |x: u32, y: u32| {
                let p = logo[(y * lw + x) as usize];
                (p >> 24) * (p >> 8 & 255) / 255
            };
            for y in 0..bh {
                for x in 0..bw {
                    let light = enlarge(&coverage, (lw, lh), (x, y), (bw, bh));
                    pixels[((top + y) * w + left + x) as usize] = BLACK | light * 0x01_0101;
                }
            }
            below = top + bh;
        }
    }
    let ring = below + theme::scale(RING_BELOW);
    let size = theme::scale_font(14);
    let (tw, _) = font_measure(theme::FONT_ID, size, text);
    let y = ring + theme::scale(RING_RADIUS as u32 + 24);
    font_render_buf(theme::FONT_ID, size, pixels, w, h, (w.saturating_sub(tw) / 2) as i32, y as i32, QUIET, text);
    ((w / 2) as i32, ring as i32)
}
