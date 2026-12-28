//! Drawing on top of the finished picture: panels with round corners, soft
//! shadows and images, all blended. Canvas itself only replaces pixels.

use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client::{measure_text, Canvas};

/// The warm tone of the logo marks what is chosen.
pub const ACCENT: u32 = 0xFFF0A338;
pub const TEXT: u32 = 0xFFFFFFFF;
pub const QUIET: u32 = 0xFFB9C1C8;

pub struct Painter<'a> {
    pub canvas: &'a Canvas,
    to: *mut u32,
    pub w: i32,
    pub h: i32,
    /// Whether the canvas is laid over the picture and may be seen through.
    clear: bool,
}

fn alpha(color: u32) -> f32 {
    (color >> 24) as f32
}

/// Mix two colours with their alpha, `k` from 0 to 1.
pub fn mix(a: u32, b: u32, k: f32) -> u32 {
    [24, 16, 8, 0].into_iter().fold(0, |out, s| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        out | ((x + (y - x) * k + 0.5) as u32) << s
    })
}

impl<'a> Painter<'a> {
    pub fn new(canvas: &'a Canvas) -> Self {
        let to = canvas.get_buffer();
        let (w, h) = if to.is_null() { (0, 0) } else { (canvas.get_stride() as i32, canvas.get_height() as i32) };
        Self { canvas, to, w, h, clear: libgl_client::picture_stays() }
    }

    fn blend(&self, x: i32, y: i32, color: u32, a: u32) {
        if a == 0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        // SAFETY: the position lies inside of the canvas' pixels.
        unsafe {
            let at = self.to.add((y * self.w + x) as usize);
            let old = *at;
            let part = |s: u32| ((color >> s & 255) * a + (old >> s & 255) * (255 - a)) / 255 << s;
            // On clear ground the colours are weakened already, their cover adds up.
            let cover = if self.clear { a + (old >> 24) * (255 - a) / 255 } else { 255 };
            *at = cover << 24 | part(16) | part(8) | part(0);
        }
    }

    /// A panel with corners of radius `r`, its colour runs from top to bottom.
    pub fn panel(&self, x: i32, y: i32, w: i32, h: i32, r: i32, top: u32, bottom: u32) {
        for row in y.max(0)..(y + h).min(self.h) {
            let color = if top == bottom { top } else { mix(top, bottom, (row - y) as f32 / h as f32) };
            let up = (row - y).min(y + h - 1 - row);
            for col in x.max(0)..(x + w).min(self.w) {
                let side = (col - x).min(x + w - 1 - col);
                let mut a = alpha(color);
                if up < r && side < r {
                    let (dx, dy) = (r as f32 - side as f32 - 0.5, r as f32 - up as f32 - 0.5);
                    a *= (r as f32 + 0.5 - crate::math::sqrt(dx * dx + dy * dy)).clamp(0.0, 1.0);
                }
                self.blend(col, row, color, a as u32);
            }
        }
    }

    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        self.panel(x, y, w, h, r, color, color);
    }

    /// A line around a panel.
    pub fn frame(&self, x: i32, y: i32, w: i32, h: i32, r: i32, wide: f32, color: u32) {
        let (rf, half) = (r as f32, [w as f32 * 0.5, h as f32 * 0.5]);
        for row in y..y + h {
            for col in x..x + w {
                if row - y > r && y + h - 1 - row > r && col - x > 3 && x + w - 1 - col > 3 {
                    continue;
                }
                let qx = ((col - x) as f32 + 0.5 - half[0]).abs() - half[0] + rf;
                let qy = ((row - y) as f32 + 0.5 - half[1]).abs() - half[1] + rf;
                let (ox, oy) = (qx.max(0.0), qy.max(0.0));
                let far = crate::math::sqrt(ox * ox + oy * oy) + qx.max(qy).min(0.0) - rf;
                let k = (0.5 - far).clamp(0.0, 1.0) * (far + wide + 0.5).clamp(0.0, 1.0);
                self.blend(col, row, color, (alpha(color) * k) as u32);
            }
        }
    }

    /// Darken from the left edge until `reach`.
    pub fn curtain(&self, reach: i32, strength: f32) {
        for x in 0..reach.min(self.w) {
            let k = 1.0 - x as f32 / reach as f32;
            let a = (strength * k * k * (3.0 - 2.0 * k) * 255.0) as u32;
            for y in 0..self.h {
                self.blend(x, y, 0xFF0A0E13, a);
            }
        }
    }

    /// An image with straight alpha, `dim` weakens it.
    pub fn image(&self, x: i32, y: i32, wide: usize, pixels: &[u32], dim: bool) {
        for (i, &p) in pixels.iter().enumerate() {
            let a = p >> 24;
            self.blend(x + (i % wide) as i32, y + (i / wide) as i32, p, if dim { a * 90 / 255 } else { a });
        }
    }

    pub fn text(&self, x: i32, y: i32, size: u16, color: u32, text: &str) {
        self.canvas.draw_text(x + 1, y + 1, 0xFF14181C, 1, size, text);
        self.canvas.draw_text(x, y, color, 1, size, text);
    }

    /// Text that keeps inside of `room` and runs through if it is longer. `age`
    /// tells how long it has been there.
    pub fn running(&self, x: i32, y: i32, room: i32, size: u16, color: u32, text: &str, age: u32) {
        let (wide, high) = measure_text(text, 1, size);
        let (wide, high) = (wide as i32, high as i32);
        if wide <= room {
            return self.canvas.draw_text(x, y, color, 1, size, text);
        }
        // The canvas cannot cut text off, so what lies beside is put back.
        const RIM: i32 = 4;
        let left = x - crate::ui::seek::glide(age, wide - room);
        let sides = [(left - RIM, x), (x + room, left + wide + RIM)];
        let kept = sides.map(|(from, to)| self.part(from, y - RIM, to, y + high + RIM));
        self.canvas.draw_text(left, y, color, 1, size, text);
        for ((from, to), old) in sides.into_iter().zip(kept) {
            self.put_back(from, y - RIM, to, y + high + RIM, &old);
        }
    }

    /// The rows of a part that lies inside of the picture, as places in it.
    fn rows(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> impl Iterator<Item = (usize, usize)> {
        let (w, x0, x1) = (self.w, x0.clamp(0, self.w), x1.clamp(0, self.w));
        let rows = if x0 < x1 { y0.clamp(0, self.h)..y1.clamp(0, self.h) } else { 0..0 };
        rows.map(move |y| ((y * w + x0) as usize, (x1 - x0) as usize))
    }

    fn part(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<u32> {
        let mut out = Vec::new();
        for (at, count) in self.rows(x0, y0, x1, y1) {
            // SAFETY: `rows` only gives places inside of the canvas' pixels.
            out.extend((at..at + count).map(|i| unsafe { *self.to.add(i) }));
        }
        out
    }

    fn put_back(&self, x0: i32, y0: i32, x1: i32, y1: i32, old: &[u32]) {
        let places = self.rows(x0, y0, x1, y1).flat_map(|(at, count)| at..at + count);
        for (i, &pixel) in places.zip(old) {
            // SAFETY: as above.
            unsafe { *self.to.add(i) = pixel };
        }
    }

    pub fn key_width(&self, name: &str) -> i32 {
        (width(name, 12) + 14).max(22)
    }

    /// A key with its name, 22 high. Returns its width.
    pub fn key(&self, x: i32, y: i32, name: &str) -> i32 {
        let w = self.key_width(name);
        self.fill(x, y + 2, w, 22, 5, 0xFF0E1216);
        self.panel(x, y, w, 22, 5, 0xFF4A545D, 0xFF343C44);
        self.frame(x, y, w, 22, 5, 1.0, 0x38FFFFFF);
        self.canvas.draw_text(x + (w - width(name, 12)) / 2, y + 4, TEXT, 1, 12, name);
        w
    }

    pub fn text_right(&self, x: i32, y: i32, size: u16, color: u32, text: &str) {
        self.text(x - width(text, size), y, size, color, text);
    }

    pub fn text_middle(&self, x: i32, y: i32, size: u16, color: u32, text: &str) {
        self.text(x - width(text, size) / 2, y, size, color, text);
    }
}

pub fn width(text: &str, size: u16) -> i32 {
    measure_text(text, 1, size).0 as i32
}

/// `text` in lines that are at most `wide`.
pub fn wrap(text: &str, size: u16, wide: i32) -> Vec<String> {
    let mut lines = alloc::vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().unwrap();
        let longer = if line.is_empty() { String::from(word) } else { alloc::format!("{} {}", line, word) };
        if line.is_empty() || width(&longer, size) <= wide {
            *line = longer;
        } else {
            lines.push(String::from(word));
        }
    }
    lines
}
