//! High-level 2D renderer providing geometric primitives on top of a RenderSurface.

#[path = "coverage.rs"]
mod coverage;

use crate::color::Color;
use crate::rect::Rect;
use crate::surface::RenderSurface;

/// Integer square root (no floating point needed).
fn isqrt(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// 2D renderer that draws primitives onto a surface.
pub struct Renderer<'a> {
    surface: &'a mut RenderSurface,
}

impl<'a> Renderer<'a> {
    pub fn new(surface: &'a mut RenderSurface) -> Self {
        Renderer { surface }
    }

    pub fn clear(&mut self, color: Color) {
        self.surface.fill(color);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.surface.fill_rect(rect, color);
    }

    pub fn draw_rect(&mut self, rect: Rect, color: Color, thickness: u32) {
        let t = thickness as i32;
        self.surface.fill_rect(Rect::new(rect.x, rect.y, rect.width, thickness), color);
        self.surface.fill_rect(
            Rect::new(rect.x, rect.bottom() - t, rect.width, thickness),
            color,
        );
        self.surface.fill_rect(Rect::new(rect.x, rect.y, thickness, rect.height), color);
        self.surface.fill_rect(
            Rect::new(rect.right() - t, rect.y, thickness, rect.height),
            color,
        );
    }

    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0;
        let mut y = y0;

        loop {
            self.surface.put_pixel(x, y, color);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    pub fn draw_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        let mut x = radius;
        let mut y = 0;
        let mut err = 1 - radius;

        while x >= y {
            self.surface.put_pixel(cx + x, cy + y, color);
            self.surface.put_pixel(cx - x, cy + y, color);
            self.surface.put_pixel(cx + x, cy - y, color);
            self.surface.put_pixel(cx - x, cy - y, color);
            self.surface.put_pixel(cx + y, cy + x, color);
            self.surface.put_pixel(cx - y, cy + x, color);
            self.surface.put_pixel(cx + y, cy - x, color);
            self.surface.put_pixel(cx - y, cy - x, color);

            y += 1;
            if err < 0 {
                err += 2 * y + 1;
            } else {
                x -= 1;
                err += 2 * (y - x) + 1;
            }
        }
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        for dy in -radius..=radius {
            let dx = isqrt(radius * radius - dy * dy);
            let y = cy + dy;
            self.surface.fill_rect(
                Rect::new(cx - dx, y, (dx * 2 + 1) as u32, 1),
                color,
            );
        }
    }

    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        let r = radius.min(rect.width as i32 / 2).min(rect.height as i32 / 2);
        if r <= 0 {
            self.surface.fill_rect(rect, color);
            return;
        }
        let ru = r as u32;

        if rect.height > ru * 2 {
            self.surface.fill_rect(
                Rect::new(rect.x, rect.y + r, rect.width, rect.height - ru * 2),
                color,
            );
        }
        if rect.width > ru * 2 {
            self.surface.fill_rect(
                Rect::new(rect.x + r, rect.y, rect.width - ru * 2, ru),
                color,
            );
            self.surface.fill_rect(
                Rect::new(rect.x + r, rect.bottom() - r, rect.width - ru * 2, ru),
                color,
            );
        }

        let r2x4 = (2 * r) * (2 * r);
        for dy in 0..r {
            let cy = 2 * dy + 1 - 2 * r;
            let cy2 = cy * cy;
            let mut fill_start = r;
            for dx in 0..r {
                let cx = 2 * dx + 1 - 2 * r;
                if cx * cx + cy2 <= r2x4 {
                    fill_start = dx;
                    break;
                }
            }
            let fill_width = (r - fill_start) as u32;
            if fill_width > 0 {
                self.surface.fill_rect(
                    Rect::new(rect.x + fill_start, rect.y + dy, fill_width, 1),
                    color,
                );
                self.surface.fill_rect(
                    Rect::new(rect.right() - r, rect.y + dy, fill_width, 1),
                    color,
                );
                self.surface.fill_rect(
                    Rect::new(rect.x + fill_start, rect.bottom() - 1 - dy, fill_width, 1),
                    color,
                );
                self.surface.fill_rect(
                    Rect::new(rect.right() - r, rect.bottom() - 1 - dy, fill_width, 1),
                    color,
                );
            }
        }
    }

    pub fn fill_rounded_rect_aa(&mut self, rect: Rect, radius: i32, color: Color) {
        self.fill_rounded_rect_aa_clipped(rect, radius, color, rect);
    }

    /// Like `fill_rounded_rect_aa` but clips all drawing to `clip`.
    pub fn fill_rounded_rect_aa_clipped(&mut self, rect: Rect, radius: i32, color: Color, clip: Rect) {
        // Intersect the surface bounds with the clip rect to get actual clip bounds.
        let cx0 = clip.x.max(0);
        let cy0 = clip.y.max(0);
        let cx1 = clip.right().min(self.surface.width as i32);
        let cy1 = clip.bottom().min(self.surface.height as i32);
        if cx0 >= cx1 || cy0 >= cy1 { return; }

        let r = radius.min(rect.width as i32 / 2).min(rect.height as i32 / 2);
        if r <= 0 {
            self.surface.fill_rect(Rect::clipped(rect, cx0, cy0, cx1, cy1), color);
            return;
        }
        let ru = r as u32;

        if rect.height > ru * 2 {
            self.surface.fill_rect(Rect::clipped(
                Rect::new(rect.x, rect.y + r, rect.width, rect.height - ru * 2),
                cx0, cy0, cx1, cy1,
            ), color);
        }
        if rect.width > ru * 2 {
            self.surface.fill_rect(Rect::clipped(
                Rect::new(rect.x + r, rect.y, rect.width - ru * 2, ru),
                cx0, cy0, cx1, cy1,
            ), color);
            self.surface.fill_rect(Rect::clipped(
                Rect::new(rect.x + r, rect.bottom() - r, rect.width - ru * 2, ru),
                cx0, cy0, cx1, cy1,
            ), color);
        }

        for dy in 0..r {
            let yt = rect.y + dy;
            let yb = rect.bottom() - 1 - dy;
            if (yt < cy0 || yt >= cy1) && (yb < cy0 || yb >= cy1) { continue; }
            let (start, fill_start) = coverage::span(dy, r);
            let fill_width = (r - fill_start) as u32;
            if fill_width > 0 {
                if yt >= cy0 && yt < cy1 {
                    self.surface.fill_rect(Rect::clipped(
                        Rect::new(rect.x + fill_start, yt, fill_width, 1), cx0, cy0, cx1, cy1), color);
                    self.surface.fill_rect(Rect::clipped(
                        Rect::new(rect.right() - r, yt, fill_width, 1), cx0, cy0, cx1, cy1), color);
                }
                if yb >= cy0 && yb < cy1 {
                    self.surface.fill_rect(Rect::clipped(
                        Rect::new(rect.x + fill_start, yb, fill_width, 1), cx0, cy0, cx1, cy1), color);
                    self.surface.fill_rect(Rect::clipped(
                        Rect::new(rect.right() - r, yb, fill_width, 1), cx0, cy0, cx1, cy1), color);
                }
            }

            for dx in start..fill_start {
                let samples = coverage::samples(dx, dy, r);
                let a = ((samples * color.a as u32 + 32) / 64) as u8;
                if a == 0 { continue; }
                let aa_color = Color::with_alpha(a, color.r, color.g, color.b);
                let xt = rect.x + dx;
                let xr = rect.right() - 1 - dx;
                if xt >= cx0 && xt < cx1 {
                    if yt >= cy0 && yt < cy1 { self.surface.put_pixel(xt, yt, aa_color); }
                    if yb >= cy0 && yb < cy1 { self.surface.put_pixel(xt, yb, aa_color); }
                }
                if xr >= cx0 && xr < cx1 {
                    if yt >= cy0 && yt < cy1 { self.surface.put_pixel(xr, yt, aa_color); }
                    if yb >= cy0 && yb < cy1 { self.surface.put_pixel(xr, yb, aa_color); }
                }
            }
        }
    }

    pub fn fill_circle_aa(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        if radius <= 0 { return; }
        let d = 2 * radius as u32;
        self.fill_rounded_rect_aa(Rect::new(cx - radius, cy - radius, d, d), radius, color);
    }

    pub fn draw_circle_aa(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        if radius <= 0 {
            self.surface.put_pixel(cx, cy, color);
            return;
        }
        let d = 2 * radius as u32;
        self.draw_rounded_rect_aa(Rect::new(cx - radius, cy - radius, d, d), radius, color);
    }

    pub fn draw_rounded_rect_aa(&mut self, rect: Rect, radius: i32, color: Color) {
        self.draw_rounded_rect_aa_clipped(rect, radius, color, rect);
    }

    /// Keep the original arc centers when painting only part of a border.
    pub fn draw_rounded_rect_aa_clipped(&mut self, rect: Rect, radius: i32, color: Color, clip: Rect) {
        let Some(clip) = rect.intersection(&clip) else { return };
        let w = rect.width as i32;
        let h = rect.height as i32;
        if w <= 0 || h <= 0 { return; }
        let r = radius.min(w / 2).min(h / 2).max(0);
        // A patch strictly inside the outline needs no border work.
        let margin = r.max(1);
        if clip.x >= rect.x + margin && clip.right() <= rect.right() - margin
            && clip.y >= rect.y + margin && clip.bottom() <= rect.bottom() - margin
        {
            return;
        }
        if r == 0 {
            self.surface.fill_rect(Rect::clipped(Rect::new(rect.x, rect.y, rect.width, 1),
                clip.x, clip.y, clip.right(), clip.bottom()), color);
            if h > 1 {
                self.surface.fill_rect(Rect::clipped(Rect::new(rect.x, rect.bottom() - 1, rect.width, 1),
                    clip.x, clip.y, clip.right(), clip.bottom()), color);
            }
            for y in (rect.y + 1).max(clip.y)..(rect.bottom() - 1).min(clip.bottom()) {
                if clip.contains(rect.x, y) { self.surface.put_pixel(rect.x, y, color); }
                if w > 1 && clip.contains(rect.right() - 1, y) {
                    self.surface.put_pixel(rect.right() - 1, y, color);
                }
            }
            return;
        }
        let mut put = |x, y, ink| {
            if clip.contains(x, y) {
                self.surface.put_pixel(x, y, ink);
            }
        };
        for px in (rect.x + r).max(clip.x)..(rect.right() - r).min(clip.right()) {
            put(px, rect.y, color);
            put(px, rect.bottom() - 1, color);
        }
        for py in (rect.y + r).max(clip.y)..(rect.bottom() - r).min(clip.bottom()) {
            put(rect.x, py, color);
            put(rect.right() - 1, py, color);
        }
        // A one-pixel stroke is the outer disc minus the concentric
        // inset disc. Their sampled grids coincide, even at small radii.
        for dy in 0..r {
            let (start, _) = coverage::span(dy, r);
            let end = if dy == 0 { r } else { 1 + coverage::span(dy - 1, r - 1).1 };
            for dx in start..end {
                let outer = coverage::samples(dx, dy, r);
                let inner = if dx == 0 || dy == 0 { 0 } else {
                    coverage::samples(dx - 1, dy - 1, r - 1)
                };
                let a = (((outer - inner) * color.a as u32 + 32) / 64) as u8;
                if a == 0 { continue; }
                let aa_color = Color::with_alpha(a, color.r, color.g, color.b);

                put(rect.x + dx, rect.y + dy, aa_color);
                put(rect.x + w - 1 - dx, rect.y + dy, aa_color);
                put(rect.x + dx, rect.y + h - 1 - dy, aa_color);
                put(rect.x + w - 1 - dx, rect.y + h - 1 - dy, aa_color);
            }
        }
    }

    pub fn fill_gradient_h(&mut self, rect: Rect, left: Color, right: Color) {
        let w = rect.width.max(1) as u32;
        // Fixed-point interpolation: compute r/g/b increments scaled by 16 bits,
        // avoiding per-pixel division entirely.
        let r0 = (left.r as u32) << 16;
        let g0 = (left.g as u32) << 16;
        let b0 = (left.b as u32) << 16;
        let r_step = (((right.r as i32 - left.r as i32) << 16) / w as i32) as u32;
        let g_step = (((right.g as i32 - left.g as i32) << 16) / w as i32) as u32;
        let b_step = (((right.b as i32 - left.b as i32) << 16) / w as i32) as u32;

        for x in 0..rect.width {
            let color = Color::new(
                (r0.wrapping_add(r_step.wrapping_mul(x as u32)) >> 16) as u8,
                (g0.wrapping_add(g_step.wrapping_mul(x as u32)) >> 16) as u8,
                (b0.wrapping_add(b_step.wrapping_mul(x as u32)) >> 16) as u8,
            );
            self.surface.fill_rect(
                Rect::new(rect.x + x as i32, rect.y, 1, rect.height),
                color,
            );
        }
    }

    pub fn fill_gradient_v(&mut self, rect: Rect, top: Color, bottom: Color) {
        let h = rect.height.max(1) as u32;
        // Fixed-point interpolation: single division outside loop.
        let r0 = (top.r as u32) << 16;
        let g0 = (top.g as u32) << 16;
        let b0 = (top.b as u32) << 16;
        let r_step = (((bottom.r as i32 - top.r as i32) << 16) / h as i32) as u32;
        let g_step = (((bottom.g as i32 - top.g as i32) << 16) / h as i32) as u32;
        let b_step = (((bottom.b as i32 - top.b as i32) << 16) / h as i32) as u32;

        for y in 0..rect.height {
            let color = Color::new(
                (r0.wrapping_add(r_step.wrapping_mul(y as u32)) >> 16) as u8,
                (g0.wrapping_add(g_step.wrapping_mul(y as u32)) >> 16) as u8,
                (b0.wrapping_add(b_step.wrapping_mul(y as u32)) >> 16) as u8,
            );
            self.surface.fill_rect(
                Rect::new(rect.x, rect.y + y as i32, rect.width, 1),
                color,
            );
        }
    }
}
