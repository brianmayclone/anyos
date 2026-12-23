//! Local ARGB framebuffer with 2D drawing primitives.
//!
//! Optimised for the dock's hot path: clear → shadow → pill → scaled icons.

use alloc::vec;
use libanyui_client::{dpi, Canvas, theme};
use alloc::vec::Vec;

use crate::theme::COLOR_TRANSPARENT;
use crate::types::Icon;
use crate::sampling::{sample, Span};
use crate::raster::{alpha_blend, coverage};
use crate::fan_layout::Edge;

/// Colours of a floating surface. The shadow uses only its alpha.
pub struct Panel {
    pub fill: u32,
    pub inner: u32,
    pub outer: u32,
    pub shadow: u32,
    pub spread: i32,
    /// Leads to what the surface belongs to.
    pub pointer: Option<Pointer>,
}

/// A curved tip at the side that faces the Dock. `at` is the distance of its
/// centre from the left or upper corner.
#[derive(Clone, Copy)]
pub struct Pointer { pub edge: Edge, pub at: i32 }

pub const POINTER_REACH: i32 = 15;
pub const POINTER_HALF: i32 = 24;

/// How an icon reacts to the pointer.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone { Normal, Pressed, Ghost }

/// Sum of two straight colours that cover different parts of one pixel.
fn add(a: u32, b: u32) -> u32 {
    let (x, y) = (a >> 24, b >> 24);
    let total = x + y;
    if total == 0 { return 0; }
    let mix = |s: u32| ((((a >> s) & 255) * x + ((b >> s) & 255) * y + total / 2) / total) << s;
    total.min(255) << 24 | mix(16) | mix(8) | mix(0)
}

pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    scale: u32,
    stride: u32,
    rows: u32,
}

impl Framebuffer {
    /// Keep hit testing logical but rasterize at display resolution, including
    /// on fractional scales. Older UI libraries use a logical canvas.
    pub fn new(canvas: &Canvas, width: u32, height: u32) -> Self {
        let mut scale = theme::get_scale_factor();
        let stride = dpi::scale_size(width, scale);
        let rows = dpi::scale_size(height, scale);
        if !canvas.set_pixel_size(stride, rows) {
            canvas.set_pixel_size(0, 0);
            scale = 100;
        }
        let stride = dpi::scale_size(width, scale);
        let rows = dpi::scale_size(height, scale);
        Framebuffer {
            width, height, stride, rows, scale,
            pixels: vec![COLOR_TRANSPARENT; (stride * rows) as usize],
        }
    }

    /// A surface of the same resolution that clips what is drawn on it.
    pub fn layer(&self, width: u32, height: u32) -> Self {
        let (stride, rows) = (self.device(width), self.device(height));
        Framebuffer { width, height, stride, rows, scale: self.scale, pixels: vec![COLOR_TRANSPARENT; (stride * rows) as usize] }
    }

    /// Lay a layer on top. Its first and last rows can fade out softly.
    pub fn overlay(&mut self, layer: &Framebuffer, x: i32, y: i32, soft_top: i32, soft_end: i32) {
        use crate::raster::weaken;
        let (x, y) = (dpi::edge(x, self.scale), dpi::edge(y, self.scale));
        let (top, end) = (dpi::edge(soft_top, self.scale), dpi::edge(soft_end, self.scale));
        let columns = (-x).max(0)..(layer.stride as i32).min(self.stride as i32 - x);
        if columns.is_empty() { return; }
        for row in (-y).max(0)..(layer.rows as i32).min(self.rows as i32 - y) {
            let part = |distance: i32, over: i32| if distance < over { distance * 16 / over } else { 16 };
            let share = part(row, top).min(part(layer.rows as i32 - 1 - row, end));
            let from = row as usize * layer.stride as usize;
            let to = (y + row) as usize * self.stride as usize + (x + columns.start) as usize;
            let source = &layer.pixels[from + columns.start as usize..from + columns.end as usize];
            for (dst, src) in self.pixels[to..].iter_mut().zip(source) {
                if *src >> 24 != 0 { *dst = alpha_blend(weaken(*src, share as u32), *dst); }
            }
        }
    }

    /// The finished image, displaced and faded. `share` counts in thousandths.
    pub fn moved(&self, dx: i32, dy: i32, share: i32) -> Vec<u32> {
        let (dx, dy) = (dpi::edge(dx, self.scale), dpi::edge(dy, self.scale));
        let share = share.clamp(0, 1000) as u32 * 256 / 1000;
        let (stride, rows) = (self.stride as i32, self.rows as i32);
        let mut out = vec![COLOR_TRANSPARENT; self.pixels.len()];
        let (first, last) = (dx.max(0), stride + dx.min(0));
        if first >= last { return out; }
        for y in dy.max(0)..rows + dy.min(0) {
            let to = (y * stride) as usize;
            let from = (y - dy) * stride - dx;
            let range = first as usize..last as usize;
            let source = &self.pixels[(from + first) as usize..][..range.len()];
            for (dst, p) in out[to + range.start..to + range.end].iter_mut().zip(source) {
                *dst = *p & 0xffffff | ((*p >> 24) * share >> 8) << 24;
            }
        }
        out
    }

    /// Clear the entire framebuffer to transparent (0x00000000).
    pub fn clear(&mut self) {
        // COLOR_TRANSPARENT is 0 — use write_bytes for fast memset
        unsafe {
            core::ptr::write_bytes(self.pixels.as_mut_ptr(), 0, self.pixels.len());
        }
    }

    /// Floating surface: fill, a light line inside its edge, a dark hairline
    /// around it and a soft shadow. Resolve every pixel once, so that the
    /// translucent parts never add up where they meet.
    pub fn panel(&mut self, x: i32, y: i32, w: u32, h: u32, r: i32, look: &Panel) {
        use crate::raster::{distance, inside, shade, weaken};
        let (x, w) = dpi::span(x, w, self.scale);
        let (y, h) = dpi::span(y, h, self.scale);
        let (w, h) = (w as i32, h as i32);
        let r = dpi::edge(r, self.scale);
        let line = dpi::edge(1, self.scale).max(1) * 16;
        let spread = dpi::edge(look.spread, self.scale);
        let drop = dpi::edge(look.spread / 4, self.scale);
        // Beyond this inset neither the corner nor the lines are visible.
        let core = r.max(line / 16 + 1);
        let reach = dpi::edge(POINTER_REACH, self.scale);
        let half = dpi::edge(POINTER_HALF, self.scale);
        let distance = |lx: i32, ly: i32, w: i32, h: i32, r: i32| {
            let d = distance(lx, ly, w, h, r);
            let Some(p) = look.pointer else { return d };
            let at = dpi::edge(p.at, self.scale);
            let (along, beyond) = match p.edge {
                Edge::Bottom => (lx - at, ly - h),
                Edge::Left => (ly - at, -1 - lx),
                Edge::Right => (ly - at, lx - w),
            };
            // Only next to its own side. Further inside the box decides.
            if along.abs() >= half || beyond < -core { return d; }
            d.min(crate::raster::pointer(along * 16 + 8, beyond * 16 + 8, half, reach))
        };
        let (left, right, low) = match look.pointer.map(|p| p.edge) {
            Some(Edge::Bottom) => (0, 0, reach),
            Some(Edge::Left) => (reach, 0, 0),
            Some(Edge::Right) => (0, reach, 0),
            None => (0, 0, 0),
        };
        for py in (y - spread).max(0)..(y + h + spread + drop + low).min(self.rows as i32) {
            let base = py as usize * self.stride as usize;
            let ly = py - y;
            let mut px = (x - spread - left).max(0);
            let end = (x + w + spread + right).min(self.stride as i32);
            while px < end {
                let lx = px - x;
                if lx == core && ly >= line / 16 + 1 && ly < h - line / 16 - 1 && w > 2 * core {
                    let stop = (x + w - core).min(end);
                    for p in &mut self.pixels[base + px as usize..base + stop as usize] {
                        *p = alpha_blend(look.fill, *p);
                    }
                    px = stop;
                    continue;
                }
                let d = distance(lx, ly, w, h, r);
                let cover = inside(d);
                let mut out = 0;
                if cover < 16 {
                    let shadow = shade(distance(lx, ly - drop, w, h, r), spread, look.shadow >> 24);
                    let ring = weaken(look.outer, inside(d - line));
                    out = weaken(alpha_blend(ring, shadow << 24), 16 - cover);
                }
                if cover > 0 {
                    let edge = weaken(look.inner, 16 - inside(d + line));
                    let body = weaken(alpha_blend(edge, look.fill), cover);
                    // Both parts share the pixel; their coverage adds up.
                    out = add(out, body);
                }
                let dst = &mut self.pixels[base + px as usize];
                *dst = alpha_blend(out, *dst);
                px += 1;
            }
        }
    }

    fn fill_pixels(&mut self, x: i32, y: i32, w: u32, h: u32, color: u32) {
        let a = (color >> 24) & 0xFF;
        if a == 0 { return; }

        let fb_w = self.stride as i32;
        let fb_h = self.rows as i32;

        // Clip to framebuffer
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = x.saturating_add(w as i32).clamp(0, fb_w) as usize;
        let y1 = y.saturating_add(h as i32).clamp(0, fb_h) as usize;
        if x0 >= x1 || y0 >= y1 { return; }

        let stride = self.stride as usize;

        if a >= 255 {
            // Opaque — fill rows directly (compiler can vectorise)
            for row in y0..y1 {
                let start = row * stride + x0;
                self.pixels[start..start + (x1 - x0)].fill(color);
            }
        } else {
            // Semi-transparent — alpha blend per pixel
            for row in y0..y1 {
                let start = row * stride + x0;
                let end = start + (x1 - x0);
                for p in &mut self.pixels[start..end] {
                    *p = alpha_blend(color, *p);
                }
            }
        }
    }

    /// Fill a rounded rectangle.
    pub fn fill_rounded_rect(&mut self, x: i32, y: i32, w: u32, h: u32, r: i32, color: u32) {
        let (x, w) = dpi::span(x, w, self.scale);
        let (y, h) = dpi::span(y, h, self.scale);
        let r = dpi::edge(r, self.scale).min((w.min(h) / 2) as i32);
        let ru = r as u32;
        if ru == 0 || w < ru * 2 || h < ru * 2 {
            self.fill_pixels(x, y, w, h, color);
            return;
        }
        // Centre body
        if h > ru * 2 {
            self.fill_pixels(x, y + r, w, h - ru * 2, color);
        }
        // Top/bottom strips between corners
        if w > ru * 2 {
            self.fill_pixels(x + r, y, w - ru * 2, ru, color);
            self.fill_pixels(x + r, y + h as i32 - r, w - ru * 2, ru, color);
        }
        // Blend partial edge pixels symmetrically. Solid runs stay contiguous.
        for dy in 0..r {
            let top = y + dy;
            let bottom = y + h as i32 - 1 - dy;
            for dx in 0..r {
                let c = coverage(dx, dy, r);
                if c == 0 { continue; }
                let right = x + w as i32 - 1 - dx;
                let width = if c == 64 { (r - dx) as u32 } else { 1 };
                let edge = (color & 0xFFFFFF) | ((((color >> 24) * c + 32) / 64) << 24);
                for yy in [top, bottom] {
                    self.fill_pixels(x + dx, yy, width, 1, edge);
                    self.fill_pixels(right + 1 - width as i32, yy, width, 1, edge);
                }
                if c == 64 { break; }
            }
        }
    }

    /// Render clipped and scaled icons from the cached physical-resolution source.
    pub fn blit_icon(&mut self, icon: &Icon, x: i32, y: i32, size: u32, tone: Tone) {
        let (x, w) = dpi::span(x, size, self.scale);
        let (y, h) = dpi::span(y, size, self.scale);
        let (iw, ih) = crate::artwork::fit(icon.width, icon.height, w.min(h));
        if iw == 0 || ih == 0 {
            return;
        }
        let x = x + ((w - iw) / 2) as i32;
        let y = y + ((h - ih) / 2) as i32;
        let (w, h) = (iw, ih);
        let x0 = (-x).max(0) as u32;
        let x1 = w.min((self.stride as i32 - x).max(0) as u32);
        let y0 = (-y).max(0) as u32;
        let y1 = h.min((self.rows as i32 - y).max(0) as u32);
        let exact = w == icon.width && h == icon.height;
        for dy in y0..y1 {
            let row = Span::new(dy, icon.height, h);
            let to = (y + dy as i32) as u32 * self.stride;
            for dx in x0..x1 {
                let mut pixel = if exact {
                    icon.pixels[(dy * w + dx) as usize]
                } else {
                    sample(&icon.pixels, icon.width, Span::new(dx, icon.width, w), row)
                };
                match tone {
                    Tone::Normal => {}
                    Tone::Ghost => pixel = (pixel & 0xFFFFFF) | ((pixel >> 25) << 24),
                    Tone::Pressed => {
                        let dim = |s: u32| (((pixel >> s) & 255) * 11 / 16) << s;
                        pixel = pixel & 0xFF000000 | dim(16) | dim(8) | dim(0);
                    }
                }
                let dest = &mut self.pixels[(to + (x + dx as i32) as u32) as usize];
                *dest = alpha_blend(pixel, *dest);
            }
        }
    }

    /// Draw a picture over the whole rectangle and round its corners.
    pub fn draw_picture(&mut self, icon: &Icon, x: i32, y: i32, w: u32, h: u32, r: i32) {
        use crate::raster::{distance, inside, weaken};
        let (x, w) = dpi::span(x, w, self.scale);
        let (y, h) = dpi::span(y, h, self.scale);
        let r = dpi::edge(r, self.scale);
        let exact = w == icon.width && h == icon.height;
        for dy in (-y).max(0)..(h as i32).min(self.rows as i32 - y) {
            let row = Span::new(dy as u32, icon.height, h);
            let to = (y + dy) as usize * self.stride as usize;
            for dx in (-x).max(0)..(w as i32).min(self.stride as i32 - x) {
                let pixel = if exact {
                    icon.pixels[dy as usize * w as usize + dx as usize]
                } else {
                    sample(&icon.pixels, icon.width, Span::new(dx as u32, icon.width, w), row)
                };
                let pixel = weaken(pixel, inside(distance(dx, dy, w as i32, h as i32, r)));
                let dest = &mut self.pixels[to + (x + dx) as usize];
                *dest = alpha_blend(pixel, *dest);
            }
        }
    }

    /// Fade the finished image. `share` counts in thousandths.
    pub fn fade(&mut self, share: i32) {
        if share >= 1000 { return; }
        let share = share.max(0) as u32;
        for p in &mut self.pixels {
            *p = *p & 0xffffff | ((*p >> 24) * share / 1000) << 24;
        }
    }

    /// Logical pixels to device pixels of this surface.
    pub fn device(&self, v: u32) -> u32 { dpi::scale_size(v, self.scale) }
    pub fn logical(&self, v: u32) -> u32 { (v * 100 / self.scale).max(1) }

    /// Render text into the framebuffer via the system font renderer.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: u32) {
        self.draw_text_sized(x, y, text, crate::theme::FONT_SIZE, color);
    }

    pub fn draw_text_sized(&mut self, x: i32, y: i32, text: &str, size: u16, color: u32) {
        anyos_std::ui::window::font_render_buf(
            crate::theme::FONT_ID, dpi::scale_size(size as u32, self.scale) as u16,
            &mut self.pixels, self.stride, self.rows, dpi::edge(x, self.scale), dpi::edge(y, self.scale), color, text,
        );
    }
}
