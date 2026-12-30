//! Canvas — pixel drawing surface with software rendering primitives.
//!
//! The Canvas owns an ARGB pixel buffer. Clients draw into it using
//! functions like `clear`, `fill_rect`, `draw_line`, `draw_circle`, etc.
//! The buffer is blitted to the window's SHM surface during rendering.
//!
//! When `interactive` is true, mouse move events are tracked and fire
//! EVENT_CHANGE callbacks, enabling drag-to-draw behavior.

use crate::control::{Control, ControlBase, ControlKind, EventResponse};
use alloc::vec::Vec;

#[derive(Clone, Copy)]
pub(crate) struct PointerSample {
    pub x: i32,
    pub y: i32,
    pub button: u32,
    pub wheel: i32,
}

pub struct Canvas {
    /// Input visible to the current callback, independent of later events.
    pub(crate) callback_input: Option<PointerSample>,
    pub(crate) base: ControlBase,
    pub pixels: Vec<u32>,
    // Pixel coordinates are independent of logical positions and pointer
    // events. Normally the buffer tracks the control's logical dimensions.
    pixel_width: u32,
    pixel_height: u32,
    fixed_pixels: bool,
    /// Last known mouse position (local coordinates).
    pub last_mouse_x: i32,
    pub last_mouse_y: i32,
    /// Mouse button state from last mouse_down (0 = none, 1 = left, 2 = right).
    pub mouse_button: u32,
    /// Last wheel delta (positive = up, negative = down). Set on every
    /// EVENT_SCROLL fired against this canvas; readable via the
    /// `anyui_canvas_get_wheel` export so apps can react to scroll
    /// direction without rolling their own ScrollView.
    pub last_wheel_dz: i32,
    /// When true, handle_mouse_move fires EVENT_CHANGE for drag-drawing.
    pub interactive: bool,
    /// Keep Tab and Shift+Tab in a focused guest or remote console.
    pub capture_tab: bool,
    /// Changed pixels while the rest of the control is up to date.
    changed: Option<(u32, u32, u32, u32)>,
}

impl Canvas {
    pub(crate) fn pointer_sample(&self) -> PointerSample {
        PointerSample {
            x: self.last_mouse_x,
            y: self.last_mouse_y,
            button: self.mouse_button,
            wheel: self.last_wheel_dz,
        }
    }

    pub fn new(base: ControlBase) -> Self {
        let mut canvas = Self {
            pixels: Vec::new(),
            pixel_width: 0,
            pixel_height: 0,
            fixed_pixels: false,
            base,
            callback_input: None,
            last_mouse_x: 0,
            last_mouse_y: 0,
            mouse_button: 0,
            last_wheel_dz: 0,
            interactive: false,
            capture_tab: false,
            changed: None,
        };
        canvas.resize_pixels(canvas.base.w, canvas.base.h);
        canvas
    }

    // ── Drawing primitives ───────────────────────────────────────────

    #[inline]
    pub(crate) fn stride(&self) -> u32 {
        self.pixel_width
    }

    #[inline]
    pub(crate) fn height(&self) -> u32 {
        self.pixel_height
    }

    pub fn set_pixel_size(&mut self, w: u32, h: u32) -> bool {
        let fixed = (w, h) != (0, 0);
        if fixed && (w == 0 || h == 0 || w > 16384 || h > 16384) {
            return false;
        }
        let (w, h) = if fixed {
            (w, h)
        } else {
            (self.base.w, self.base.h)
        };
        if self.fixed_pixels == fixed && (w, h) == (self.pixel_width, self.pixel_height) {
            return true;
        }
        if !self.resize_pixels(w, h) {
            return false;
        }
        self.fixed_pixels = fixed;
        self.base.mark_dirty();
        true
    }

    fn resize_pixels(&mut self, w: u32, h: u32) -> bool {
        if (w, h) == (self.pixel_width, self.pixel_height) {
            return true;
        }
        let count = (w as usize).saturating_mul(h as usize);
        let mut pixels = Vec::new();
        if count > 16384 * 16384 || pixels.try_reserve_exact(count).is_err() {
            return false;
        }
        pixels.resize(count, 0);
        // Keep the intersection row by row, even across stride changes.
        let cols = self.pixel_width.min(w) as usize;
        if cols > 0 {
            for (dst, src) in pixels
                .chunks_exact_mut(w as usize)
                .zip(self.pixels.chunks_exact(self.pixel_width as usize))
            {
                dst[..cols].copy_from_slice(&src[..cols]);
            }
        }
        self.pixels = pixels;
        self.pixel_width = w;
        self.pixel_height = h;
        true
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: u32) {
        let w = self.stride();
        let h = self.height();
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            self.pixels[y as usize * w as usize + x as usize] = color;
        }
    }

    /// Read a single pixel. Returns 0 if out of bounds.
    pub fn get_pixel(&self, x: i32, y: i32) -> u32 {
        let w = self.stride();
        let h = self.height();
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            self.pixels[y as usize * w as usize + x as usize]
        } else {
            0
        }
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: u32) {
        let stride = self.stride() as i32;
        let buf_h = self.height() as i32;
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add_unsigned(w).min(stride);
        let y1 = y.saturating_add_unsigned(h).min(buf_h);
        if x0 >= x1 {
            return; // Beside the canvas
        }

        for row in y0..y1 {
            let start = row as usize * stride as usize + x0 as usize;
            let end = start + (x1 - x0) as usize;
            if end <= self.pixels.len() {
                self.pixels[start..end].fill(color);
            }
        }
    }

    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        // Bresenham's line algorithm
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx: i32 = if x0 < x1 { 1 } else { -1 };
        let sy: i32 = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut cx = x0;
        let mut cy = y0;

        loop {
            self.set_pixel(cx, cy, color);
            if cx == x1 && cy == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                cx += sx;
            }
            if e2 <= dx {
                err += dx;
                cy += sy;
            }
        }
    }

    /// Draw a line with configurable thickness using filled circles at each point.
    pub fn draw_thick_line(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        thickness: u32,
    ) {
        if thickness <= 1 {
            self.draw_line(x0, y0, x1, y1, color);
            return;
        }
        let radius = (thickness as i32) / 2;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx: i32 = if x0 < x1 { 1 } else { -1 };
        let sy: i32 = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut cx = x0;
        let mut cy = y0;

        loop {
            self.fill_circle(cx, cy, radius, color);
            if cx == x1 && cy == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                cx += sx;
            }
            if e2 <= dx {
                err += dx;
                cy += sy;
            }
        }
    }

    pub fn draw_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: u32, thickness: u32) {
        let t = thickness as i32;
        // Top edge
        self.fill_rect(x, y, w, thickness, color);
        // Bottom edge
        self.fill_rect(x, y + h as i32 - t, w, thickness, color);
        // Left edge
        self.fill_rect(x, y + t, thickness, h.saturating_sub(2 * thickness), color);
        // Right edge
        self.fill_rect(
            x + w as i32 - t,
            y + t,
            thickness,
            h.saturating_sub(2 * thickness),
            color,
        );
    }

    pub fn draw_circle(&mut self, cx: i32, cy: i32, radius: i32, color: u32) {
        let stride = self.stride();
        crate::draw::canvas_circle(&mut self.pixels, stride, cx, cy, radius, color, false);
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, color: u32) {
        let stride = self.stride();
        crate::draw::canvas_circle(&mut self.pixels, stride, cx, cy, radius, color, true);
    }

    /// Draw an ellipse outline using midpoint ellipse algorithm.
    pub fn draw_ellipse(&mut self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32) {
        if rx == ry && rx > 0 { return self.draw_circle(cx, cy, rx, color); }
        if rx <= 0 || ry <= 0 {
            return;
        }
        let rx2 = (rx as i64) * (rx as i64);
        let ry2 = (ry as i64) * (ry as i64);
        let mut x = 0i32;
        let mut y = ry;
        let mut px = 0i64;
        let mut py = 2 * rx2 * (y as i64);

        // Region 1
        let mut p = ry2 - rx2 * (ry as i64) + rx2 / 4;
        while px < py {
            self.set_pixel(cx + x, cy + y, color);
            self.set_pixel(cx - x, cy + y, color);
            self.set_pixel(cx + x, cy - y, color);
            self.set_pixel(cx - x, cy - y, color);
            x += 1;
            px += 2 * ry2;
            if p < 0 {
                p += ry2 + px;
            } else {
                y -= 1;
                py -= 2 * rx2;
                p += ry2 + px - py;
            }
        }

        // Region 2
        p = ry2 * ((x as i64) * (x as i64) + (x as i64)) + rx2 * ((y as i64 - 1) * (y as i64 - 1))
            - rx2 * ry2;
        while y >= 0 {
            self.set_pixel(cx + x, cy + y, color);
            self.set_pixel(cx - x, cy + y, color);
            self.set_pixel(cx + x, cy - y, color);
            self.set_pixel(cx - x, cy - y, color);
            y -= 1;
            py -= 2 * rx2;
            if p > 0 {
                p += rx2 - py;
            } else {
                x += 1;
                px += 2 * ry2;
                p += rx2 - py + px;
            }
        }
    }

    /// Draw a filled ellipse using horizontal scanlines.
    pub fn fill_ellipse(&mut self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32) {
        if rx == ry && rx > 0 { return self.fill_circle(cx, cy, rx, color); }
        if rx <= 0 || ry <= 0 {
            return;
        }
        let rx2 = (rx as i64) * (rx as i64);
        let ry2 = (ry as i64) * (ry as i64);
        let mut x = 0i32;
        let mut y = ry;
        let mut px = 0i64;
        let mut py = 2 * rx2 * (y as i64);

        // Region 1
        let mut p = ry2 - rx2 * (ry as i64) + rx2 / 4;
        let mut last_y = y + 1;
        while px < py {
            if y != last_y {
                self.draw_hline(cx - x, cx + x, cy + y, color);
                self.draw_hline(cx - x, cx + x, cy - y, color);
                last_y = y;
            }
            x += 1;
            px += 2 * ry2;
            if p < 0 {
                p += ry2 + px;
            } else {
                self.draw_hline(cx - x, cx + x, cy + y, color);
                self.draw_hline(cx - x, cx + x, cy - y, color);
                y -= 1;
                py -= 2 * rx2;
                p += ry2 + px - py;
                last_y = y;
            }
        }

        // Region 2
        p = ry2 * ((x as i64) * (x as i64) + (x as i64)) + rx2 * ((y as i64 - 1) * (y as i64 - 1))
            - rx2 * ry2;
        while y >= 0 {
            self.draw_hline(cx - x, cx + x, cy + y, color);
            self.draw_hline(cx - x, cx + x, cy - y, color);
            y -= 1;
            py -= 2 * rx2;
            if p > 0 {
                p += rx2 - py;
            } else {
                x += 1;
                px += 2 * ry2;
                p += rx2 - py + px;
            }
        }
    }

    /// Iterative scanline flood fill. Replaces `target_color` with `fill_color`.
    pub fn flood_fill(&mut self, x: i32, y: i32, fill_color: u32) {
        let w = self.stride() as i32;
        let h = self.height() as i32;
        if x < 0 || y < 0 || x >= w || y >= h {
            return;
        }

        let target_color = self.get_pixel(x, y);
        if target_color == fill_color {
            return;
        }

        let mut stack: Vec<(i32, i32)> = Vec::new();
        stack.push((x, y));

        while let Some((sx, sy)) = stack.pop() {
            let mut lx = sx;
            while lx > 0 && self.get_pixel(lx - 1, sy) == target_color {
                lx -= 1;
            }
            let mut cx = lx;
            let mut above = false;
            let mut below = false;
            while cx < w && self.get_pixel(cx, sy) == target_color {
                self.set_pixel(cx, sy, fill_color);
                if sy > 0 {
                    let c = self.get_pixel(cx, sy - 1) == target_color;
                    if c && !above {
                        stack.push((cx, sy - 1));
                    }
                    above = c;
                }
                if sy < h - 1 {
                    let c = self.get_pixel(cx, sy + 1) == target_color;
                    if c && !below {
                        stack.push((cx, sy + 1));
                    }
                    below = c;
                }
                cx += 1;
            }
        }
    }

    /// Copy pixel data from a source slice into the canvas buffer.
    pub fn copy_pixels_from(&mut self, src: &[u32]) {
        let len = src.len().min(self.pixels.len());
        self.pixels[..len].copy_from_slice(&src[..len]);
        self.base.mark_dirty();
    }

    /// Take the pixels of one part from a picture as large as the canvas. Only
    /// this part is drawn again.
    pub fn update_rect(&mut self, src: &[u32], x: u32, y: u32, w: u32, h: u32) {
        let (stride, height) = (self.pixel_width, self.pixel_height);
        let (right, bottom) = (x.saturating_add(w).min(stride), y.saturating_add(h).min(height));
        if x >= right || y >= bottom || src.len() < self.pixels.len() {
            return;
        }
        for row in y as usize..bottom as usize {
            let line = row * stride as usize + x as usize..row * stride as usize + right as usize;
            self.pixels[line.clone()].copy_from_slice(&src[line]);
        }
        let (x0, y0, x1, y1) = self.changed.unwrap_or((x, y, right, bottom));
        self.changed = Some((x0.min(x), y0.min(y), x1.max(right), y1.max(bottom)));
        crate::mark_needs_repaint();
    }

    /// The changed part in logical coordinates of the control.
    pub(crate) fn changed_part(&self) -> Option<(i32, i32, u32, u32)> {
        let (x0, y0, x1, y1) = self.changed?;
        let map = |at: u32, size: u32, pixels: u32| at as u64 * size as u64 / pixels.max(1) as u64;
        // Scaling mixes neighbours, and a pixel can lie on two logical ones.
        let start = |at: u32, size, pixels| map(at.saturating_sub(1), size, pixels) as u32;
        let end = |at: u32, size: u32, pixels| (map(at + 1, size, pixels) as u32 + 1).min(size);
        let exact = (self.pixel_width, self.pixel_height) == (self.base.w, self.base.h);
        let (x0, y0, x1, y1) = if exact { (x0, y0, x1, y1) } else {
            (start(x0, self.base.w, self.pixel_width), start(y0, self.base.h, self.pixel_height),
             end(x1, self.base.w, self.pixel_width), end(y1, self.base.h, self.pixel_height))
        };
        Some((x0 as i32, y0 as i32, x1.saturating_sub(x0), y1.saturating_sub(y0)))
    }

    pub(crate) fn drawn(&mut self) {
        self.changed = None;
    }

    /// Copy canvas pixel data into a destination slice. Returns count copied.
    pub fn copy_pixels_to(&self, dst: &mut [u32]) -> usize {
        let len = dst.len().min(self.pixels.len());
        dst[..len].copy_from_slice(&self.pixels[..len]);
        len
    }

    #[inline]
    fn draw_hline(&mut self, x0: i32, x1: i32, y: i32, color: u32) {
        let stride = self.stride() as i32;
        let buf_h = self.height() as i32;
        if y < 0 || y >= buf_h {
            return;
        }
        let lx = x0.max(0);
        let rx = x1.min(stride - 1);
        for x in lx..=rx {
            self.pixels[y as usize * stride as usize + x as usize] = color;
        }
    }
}

impl Control for Canvas {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Canvas
    }

    fn set_size(&mut self, w: u32, h: u32) {
        if (self.base.w, self.base.h) == (w, h) {
            return;
        }
        if !self.fixed_pixels && !self.resize_pixels(w, h) {
            return;
        }
        self.base.w = w;
        self.base.h = h;
        self.base.mark_dirty();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        if self.pixels.is_empty() {
            return;
        }
        let b = self.base();
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (w, h) = (self.stride(), self.height());
        if w == p.w && h == p.h {
            crate::draw::blit_argb(surface, p.x, p.y, w, h, &self.pixels);
        } else {
            crate::draw::blit_argb_scaled(surface, p.x, p.y, p.w, p.h, w, h, &self.pixels);
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        self.last_mouse_x = lx;
        self.last_mouse_y = ly;
        self.mouse_button = button;
        self.base.mark_dirty();
        EventResponse::CLICK
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        self.last_mouse_x = lx;
        self.last_mouse_y = ly;
        if self.interactive {
            self.base.mark_dirty();
            EventResponse::CHANGED
        } else {
            EventResponse::IGNORED
        }
    }

    fn handle_mouse_up(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        self.last_mouse_x = lx;
        self.last_mouse_y = ly;
        self.mouse_button = 0;
        self.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        EventResponse::CLICK
    }
}
