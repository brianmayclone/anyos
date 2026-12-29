//! Native-density charts. Coordinates are logical until a shape is painted.
use crate::types::*;
use libanyui_client as ui;
use ui::dpi;
use libpixel::coverage;

pub fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let c = |shift: u32| {
        (((a >> shift & 255) * (256 - amount) + (b >> shift & 255) * amount + 128) >> 8) << shift
    };
    0xff000000 | c(16) | c(8) | c(0)
}

pub fn accent(view: ResourceView) -> u32 {
    let pair = match view {
        ResourceView::Overview | ResourceView::Processes => (0xff68acff, 0xff0861c3),
        ResourceView::Cpu => (0xff62acff, 0xff1166d5),
        ResourceView::Memory => (0xffbe98ff, 0xff7946cb),
        ResourceView::Disk => (0xffffb455, 0xffb55900),
        ResourceView::Network => (0xff4bd7b0, 0xff007e62),
        ResourceView::Graphics => (0xff7ddbd2, 0xff007e75),
        ResourceView::Sensors => (0xffff9f8a, 0xffb8432b),
        ResourceView::System => (0xff7acdea, 0xff167496),
    };
    if ui::theme::is_light() {
        pair.1
    } else {
        pair.0
    }
}

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn inset(self, x: i32, y: i32) -> Self {
        Self::new(self.x + x, self.y + y, self.w - 2 * x, self.h - 2 * y)
    }
}

pub struct Surface<'a> {
    canvas: &'a ui::Canvas,
    scale: u32,
    pub w: i32,
    pub h: i32,
    pub theme: &'static ui::theme::ThemeColors,
}

impl<'a> Surface<'a> {
    pub fn begin(canvas: &'a ui::Canvas, bg: u32) -> Self {
        let (w, h) = canvas.get_size();
        let mut scale = ui::theme::get_scale_factor();
        let px = dpi::scale_size(w, scale);
        let py = dpi::scale_size(h, scale);
        if (canvas.get_stride(), canvas.get_height()) != (px, py) && !canvas.set_pixel_size(px, py)
        {
            canvas.set_pixel_size(0, 0);
            scale = 100;
        }
        canvas.clear(bg);
        Self {
            canvas,
            scale,
            w: w as i32,
            h: h as i32,
            theme: ui::theme::colors(),
        }
    }

    fn physical(&self, r: Rect) -> Rect {
        let edge = |x| dpi::edge(x, self.scale);
        let (x, y) = (edge(r.x), edge(r.y));
        Rect::new(x, y, edge(r.x + r.w) - x, edge(r.y + r.h) - y)
    }

    // No calls to the canvas or layout are allowed inside the closure.
    fn raster(&self, draw: impl FnOnce(&mut Pixels)) {
        let ptr = self.canvas.get_buffer();
        let w = self.canvas.get_stride() as i32;
        let h = self.canvas.get_height() as i32;
        if ptr.is_null() || w <= 0 || h <= 0 {
            return;
        }
        // SAFETY: this synchronous paint owns the canvas until the next
        // AnyUI call. All writes are bounded by the current pixel size.
        let data = unsafe { core::slice::from_raw_parts_mut(ptr, (w * h) as usize) };
        draw(&mut Pixels { data, w, h });
    }

    pub fn round(&self, rect: Rect, radius: i32, color: u32) {
        self.round_pixels(self.physical(rect), dpi::edge(radius, self.scale), color);
    }

    fn round_pixels(&self, b: Rect, radius: i32, color: u32) {
        let r = radius.min(b.w / 2).min(b.h / 2).max(0);
        self.raster(|p| {
            p.fill(Rect::new(b.x, b.y + r, b.w, b.h - r * 2), color);
            for y in 0..r {
                let (start, solid) = coverage::span(y, r);
                for yy in [b.y + y, b.y + b.h - 1 - y] {
                    p.fill(Rect::new(b.x + solid, yy, b.w - 2 * solid, 1), color);
                    for x in start..solid {
                        let amount = coverage::samples(x, y, r) * 4;
                        p.blend(b.x + x, yy, color, amount);
                        p.blend(b.x + b.w - x - 1, yy, color, amount);
                    }
                }
            }
        });
    }

    pub fn card(&self, r: Rect) {
        // Use the same border thickness on every side at fractional DPI.
        let b = self.physical(r);
        let radius = dpi::edge(11, self.scale);
        let border = dpi::edge(1, self.scale).max(1);
        self.round_pixels(b, radius, self.theme.card_border);
        self.round_pixels(b.inset(border, border), radius - border, self.theme.card_bg);
    }

    pub fn symbol(&self, x: i32, y: i32, name: &str, color: u32) {
        let size = dpi::scale_size(19, self.scale);
        let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, size) else {
            self.round(Rect::new(x + 6, y + 6, 7, 7), 4, color);
            return;
        };
        let x = dpi::edge(x, self.scale);
        let y = dpi::edge(y, self.scale);
        self.raster(|p| {
            for (i, &c) in icon.pixels.iter().enumerate() {
                let w = icon.width.max(1) as usize;
                if c >> 24 != 0 {
                    p.blend(x + (i % w) as i32, y + (i / w) as i32, c, c >> 24);
                }
            }
        });
    }

    pub fn text(&self, x: i32, y: i32, w: i32, size: u16, color: u32, text: &str) {
        self.draw(x, y, w, size, color, text, false, 0)
    }
    pub fn title(&self, x: i32, y: i32, w: i32, size: u16, color: u32, text: &str) {
        self.draw(x, y, w, size, color, text, false, 1)
    }
    pub fn right(&self, x: i32, y: i32, w: i32, size: u16, color: u32, text: &str) {
        self.draw(x, y, w, size, color, text, true, 0)
    }
    fn draw(
        &self,
        x: i32,
        y: i32,
        w: i32,
        size: u16,
        color: u32,
        mut text: &str,
        right: bool,
        font: u32,
    ) {
        if w <= 0 || text.is_empty() {
            return;
        }
        let size = dpi::scale_size(size as u32, self.scale) as u16;
        let left = dpi::edge(x, self.scale);
        let limit = dpi::edge(x + w, self.scale) - left;
        let measure = |s| ui::measure_text(s, font as u16, size).0 as i32;
        let mut width = measure(text);
        let clipped = width > limit;
        let ellipsis = if clipped { measure("…") } else { 0 };
        if ellipsis > limit {
            return;
        }
        while !text.is_empty() && width + ellipsis > limit {
            text = &text[..text.char_indices().next_back().unwrap().0];
            width = measure(text);
        }
        let x = if right {
            left + limit - width - ellipsis
        } else {
            left
        };
        let y = dpi::edge(y, self.scale);
        self.canvas.draw_text(x, y, color, font, size, text);
        if clipped {
            self.canvas.draw_text(x + width, y, color, font, size, "…");
        }
    }

    /// The newest sample is always on the right. Do not invent a decay
    /// after a traffic burst. Interpolate only between actual samples.
    pub fn series(
        &self,
        rect: Rect,
        max: u64,
        n: usize,
        value: impl Fn(usize) -> u64,
        color: u32,
        area: bool,
    ) {
        let r = self.physical(rect);
        if r.w < 2 || r.h < 2 || max == 0 || n == 0 {
            return;
        }
        let thickness = if rect.h < 30 {
            dpi::edge(1, self.scale)
        } else {
            (self.scale as i32 * 16 + 500) / 1000
        }
        .max(1);
        let baseline = r.y + r.h - 1;
        let point = |i: usize| {
            let x = r.x + ((r.w - 1) as usize * i / (n - 1).max(1)) as i32;
            let y = baseline
                - ((value(n - 1 - i).min(max) as u128 * (r.h - 1) as u128) / max as u128) as i32;
            (x, y)
        };
        self.raster(|p| {
            if n == 1 {
                let (_, y) = point(0);
                p.fill(
                    Rect::new(r.x + r.w - thickness, y, thickness, thickness),
                    color,
                );
                return;
            }
            let (mut x0, mut y0) = point(0);
            for i in 1..n {
                let (x1, y1) = point(i);
                if area && x1 > x0 {
                    for x in x0..x1 {
                        let y = y0 + (y1 - y0) * (x - x0) / (x1 - x0);
                        // Alpha falls quadratically away from the actual
                        // trace. Small values retain contrast near zero.
                        let height = (baseline - y).max(1);
                        for yy in y..baseline {
                            let t = 128 * (baseline - yy) / height;
                            p.blend(x, yy, color, (4 + t * t / 220) as u32);
                        }
                    }
                }
                if x0 != x1 || y0 != y1 {
                    p.line(x0, y0, x1, y1, color, thickness);
                }
                (x0, y0) = (x1, y1);
            }
        });
    }

    pub fn plot(
        &self,
        r: Rect,
        max: u64,
        history: &MetricHistory,
        color: u32,
        other: Option<(&MetricHistory, u32)>,
    ) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let bounds = self.physical(r);
        self.raster(|p| {
            let tc = self.theme;
            let grid = mix(tc.card_bg, tc.text, 16);
            let steps = if r.h < 58 { 2 } else { 4 };
            for i in 0..=steps {
                p.fill(
                    Rect::new(bounds.x, bounds.y + (bounds.h - 1) * i / steps, bounds.w, 1),
                    grid,
                );
            }
        });
        if let Some((line, c)) = other {
            if line.max() > 0 {
                self.series(r, max, line.count, |age| line.get(age), c, true);
            }
        }
        self.series(r, max, history.count, |age| history.get(age), color, true);
        if history.count > 1 && r.h >= 58 {
            let y =
                r.y + r.h - 1 - ((history.get(0) as u128 * (r.h - 1) as u128) / max as u128) as i32;
            self.round(Rect::new(r.x + r.w - 6, y - 3, 7, 7), 4, color);
        }
    }
}

struct Pixels<'a> {
    data: &'a mut [u32],
    w: i32,
    h: i32,
}
impl Pixels<'_> {
    fn blend(&mut self, x: i32, y: i32, color: u32, a: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let px = &mut self.data[(y * self.w + x) as usize];
            *px = mix(*px, color, a);
        }
    }
    fn fill(&mut self, r: Rect, c: u32) {
        let first = r.x.max(0);
        let last = (r.x + r.w).min(self.w);
        if first >= last {
            return;
        }
        for y in r.y.max(0)..(r.y + r.h).min(self.h) {
            let off = y * self.w;
            self.data[(off + first) as usize..(off + last) as usize].fill(c);
        }
    }
    fn line(&mut self, mut x0: i32, mut y0: i32, mut x1: i32, mut y1: i32, c: u32, thickness: i32) {
        let steep = (y1 - y0).abs() > (x1 - x0).abs();
        if steep {
            core::mem::swap(&mut x0, &mut y0);
            core::mem::swap(&mut x1, &mut y1);
        }
        if x0 > x1 {
            core::mem::swap(&mut x0, &mut x1);
            core::mem::swap(&mut y0, &mut y1);
        }
        let dx = (x1 - x0).max(1);
        // Shared endpoints are painted by the next segment. Painting
        // them twice makes a dotted line on an otherwise flat graph.
        for x in x0..x1 {
            let y = (y0 << 8) + ((y1 - y0) as i64 * 256 * (x - x0) as i64 / dx as i64) as i32
                - (thickness - 1) * 128;
            for k in 0..=thickness {
                let yy = (y >> 8) + k;
                let frac = (y & 255) as u32;
                let a = if k == 0 {
                    256 - frac
                } else if k == thickness {
                    frac
                } else {
                    256
                };
                if steep {
                    self.blend(yy, x, c, a);
                } else {
                    self.blend(x, yy, c, a);
                }
            }
        }
    }
}
