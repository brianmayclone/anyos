//! Software renderer for the HUD look: alpha blending, additive glow,
//! antialiased shapes via signed distances, and a small math kit
//! (no libm in no_std, so sqrt/sin/atan2 are implemented here).

use crate::tr::t;
use anyos_std::{String, Vec};

// ── Math ────────────────────────────────────────────────────────────────────

pub const PI: f32 = 3.141_592_7;
pub const TAU: f32 = 6.283_185_3;

/// Square root via bit-level estimate plus Newton steps (rel. error ~1e-6).
pub fn sqrt(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1FBD_1DF5);
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    0.5 * (y + x / y)
}

pub fn abs(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

pub fn clamp01(x: f32) -> f32 {
    if x < 0.0 { 0.0 } else if x > 1.0 { 1.0 } else { x }
}

pub fn floor(x: f32) -> f32 {
    let i = x as i32 as f32;
    if i > x { i - 1.0 } else { i }
}

const TRIG_N: usize = 4096;
static mut SIN_TAB: [f32; TRIG_N] = [0.0; TRIG_N];

/// Build the sine table. Call once at startup.
pub fn init_math() {
    for i in 0..TRIG_N {
        let mut x = i as f32 * TAU / TRIG_N as f32;
        if x > PI {
            x -= TAU;
        }
        // Taylor series to x^11 is accurate on [-pi, pi] to ~1e-6.
        let x2 = x * x;
        let mut term = x;
        let mut sum = x;
        let mut k = 1.0;
        for _ in 0..6 {
            term *= -x2 / ((k + 1.0) * (k + 2.0));
            sum += term;
            k += 2.0;
        }
        unsafe { SIN_TAB[i] = sum };
    }
}

pub fn sin(a: f32) -> f32 {
    let t = a * (TRIG_N as f32 / TAU);
    let i = (floor(t) as i64).rem_euclid(TRIG_N as i64) as usize;
    unsafe { SIN_TAB[i] }
}

pub fn cos(a: f32) -> f32 {
    sin(a + PI / 2.0)
}

/// atan2 with max error ~0.005 rad; result in (-pi, pi].
pub fn atan2(y: f32, x: f32) -> f32 {
    let ax = abs(x);
    let ay = abs(y);
    if ax < 1e-9 && ay < 1e-9 {
        return 0.0;
    }
    let (a, swap) = if ay > ax { (ax / ay, true) } else { (ay / ax, false) };
    let s = a * a;
    let mut r = ((-0.046_496_47 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if swap {
        r = PI / 2.0 - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    if y < 0.0 { -r } else { r }
}

/// Deterministic pseudo random generator (xorshift).
pub struct Rng(pub u32);

impl Rng {
    pub fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    pub fn f(&mut self) -> f32 {
        (self.next() % 10000) as f32 / 10000.0
    }
}

// ── Colors ──────────────────────────────────────────────────────────────────

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = clamp01(t);
    let ch = |s: u32| {
        let ca = ((a >> s) & 0xFF) as f32;
        let cb = ((b >> s) & 0xFF) as f32;
        ((ca + (cb - ca) * t) as u32).min(255)
    };
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

#[inline]
fn blend(dst: u32, src: u32, a: u32) -> u32 {
    if a >= 255 {
        return src | 0xFF00_0000;
    }
    let ia = 255 - a;
    let rb = ((src & 0x00FF_00FF) * a + (dst & 0x00FF_00FF) * ia) >> 8;
    let g = ((src & 0x0000_FF00) * a + (dst & 0x0000_FF00) * ia) >> 8;
    0xFF00_0000 | (rb & 0x00FF_00FF) | (g & 0x0000_FF00)
}

#[inline]
fn add(dst: u32, src: u32, a: u32) -> u32 {
    let r = (((dst >> 16) & 0xFF) + ((((src >> 16) & 0xFF) * a) >> 8)).min(255);
    let g = (((dst >> 8) & 0xFF) + ((((src >> 8) & 0xFF) * a) >> 8)).min(255);
    let b = ((dst & 0xFF) + (((src & 0xFF) * a) >> 8)).min(255);
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

// ── Text queue ──────────────────────────────────────────────────────────────

pub struct TextCmd {
    pub x: i32,
    pub y: i32,
    pub color: u32,
    pub font: u32,
    pub size: u16,
    pub text: String,
}

/// Width of the symbol that belongs to a state colour
fn state_width(size: u16, color: u32) -> i32 {
    if color == crate::ui::RED || color == crate::ui::ORANGE {
        size as i32 * 23 / 16
    } else {
        0
    }
}

pub const FONT_REG: u32 = 0;
pub const FONT_BOLD: u32 = 1;
pub const FONT_MONO: u32 = 4;

// ── Framebuffer ─────────────────────────────────────────────────────────────

pub struct Fb {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
    pub texts: Vec<TextCmd>,
    /// Clip rectangle (x0, y0, x1, y1), exclusive end.
    pub clip: (i32, i32, i32, i32),
    /// The visible part of a page that scrolls. No other clip reaches beyond it.
    pub page: Option<(i32, i32, i32, i32)>,
}

impl Fb {
    pub fn new() -> Self {
        Fb { w: 0, h: 0, px: Vec::new(), texts: Vec::new(), clip: (0, 0, 0, 0), page: None }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.w = w.max(1);
        self.h = h.max(1);
        self.px.clear();
        self.px.resize((self.w * self.h) as usize, 0xFF00_0000);
        self.reset_clip();
    }

    pub fn reset_clip(&mut self) {
        self.clip = self.page.unwrap_or((0, 0, self.w, self.h));
    }

    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let (left, top, right, bottom) = self.page.unwrap_or((0, 0, self.w, self.h));
        self.clip = (x.max(left), y.max(top), (x + w).min(right), (y + h).min(bottom));
    }

    // ── Text ────────────────────────────────────────────────────────────────

    /// Every text is looked up in the language of the system, here and in the
    /// helpers below, so measuring and drawing agree.
    /// Text in a state colour stays in the normal text colour. A symbol in
    /// front of it says that something failed (red) or needs a look (orange).
    /// Returns the text colour and the width of the symbol.
    fn state(&mut self, x: i32, y: i32, size: u16, color: u32) -> (u32, i32) {
        let failed = match color {
            crate::ui::RED => true,
            crate::ui::ORANGE => false,
            crate::ui::GREEN | crate::ui::YELLOW => return (crate::ui::TEXT, 0),
            _ => return (color, 0),
        };
        let r = size as f32 * 0.46;
        let cx = x as f32 + r + 0.5;
        let cy = y as f32 + size as f32 * 0.6;
        let line = (r * 0.24).max(1.2);
        if failed {
            self.ring(cx, cy, r, line, color, 255);
            let k = r * 0.38;
            self.line(cx - k, cy - k, cx + k, cy + k, line, color, 255, false);
            self.line(cx - k, cy + k, cx + k, cy - k, line, color, 255, false);
        } else {
            let (top, low) = (cy - r, cy + r * 0.78);
            self.line(cx, top, cx + r, low, line, color, 255, false);
            self.line(cx + r, low, cx - r, low, line, color, 255, false);
            self.line(cx - r, low, cx, top, line, color, 255, false);
            self.line(cx, cy - r * 0.3, cx, cy + r * 0.15, line, color, 255, false);
            self.disc(cx, cy + r * 0.48, line * 0.6, color, 255);
        }
        (crate::ui::TEXT, state_width(size, color))
    }

    pub fn text(&mut self, x: i32, y: i32, size: u16, font: u32, color: u32, s: &str) {
        if s.is_empty() {
            return;
        }
        let (color, lead) = self.state(x, y, size, color);
        let x = x + lead;
        self.text_as_is(x, y, size, font, color, t(s));
    }

    fn text_as_is(&mut self, x: i32, y: i32, size: u16, font: u32, color: u32, s: &str) {
        if s.is_empty() || y > self.clip.3 || y + size as i32 <= self.clip.1 {
            return;
        }
        self.texts.push(TextCmd { x, y, color, font, size, text: String::from(s) });
    }

    /// Drop already queued text that overlaps the rectangle. Text is drawn above all pixels,
    /// so an opaque popup has to remove the text underneath it explicitly.
    pub fn cover_texts(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.texts.retain(|t| {
            let tw = Fb::width_as_is(&t.text, t.size, t.font);
            let th = t.size as i32 + 4;
            t.x + tw <= x || t.x >= x + w || t.y + th <= y || t.y >= y + h
        });
    }

    pub fn text_w(s: &str, size: u16, font: u32) -> i32 {
        Self::width_as_is(t(s), size, font)
    }

    /// Width `text` takes, with the symbol it draws in front of a state color.
    pub fn state_text_w(s: &str, size: u16, font: u32, color: u32) -> i32 {
        Self::text_w(s, size, font) + state_width(size, color)
    }

    fn width_as_is(s: &str, size: u16, font: u32) -> i32 {
        if s.is_empty() {
            return 0;
        }
        libanyui_client::measure_text(s, font as u16, size).0 as i32
    }

    pub fn text_center(&mut self, cx: i32, y: i32, size: u16, font: u32, color: u32, s: &str) {
        let w = Self::text_w(s, size, font) + state_width(size, color);
        self.text(cx - w / 2, y, size, font, color, s);
    }

    pub fn text_right(&mut self, rx: i32, y: i32, size: u16, font: u32, color: u32, s: &str) {
        let w = Self::text_w(s, size, font) + state_width(size, color);
        self.text(rx - w, y, size, font, color, s);
    }

    /// Draw text truncated with an ellipsis to fit `max_w` pixels.
    pub fn text_fit(&mut self, x: i32, y: i32, size: u16, font: u32, color: u32, s: &str, max_w: i32) {
        if max_w <= 8 || s.is_empty() {
            return;
        }
        let s = t(s);
        let (color, lead) = self.state(x, y, size, color);
        let (x, max_w) = (x + lead, max_w - lead);
        // Cheap estimate first: most strings fit and need no measuring.
        let est = s.chars().count() as i32 * size as i32 * 6 / 10;
        if est <= max_w * 8 / 10 || Self::width_as_is(s, size, font) <= max_w {
            self.text_as_is(x, y, size, font, color, s);
            return;
        }
        let chars: Vec<char> = s.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let mut t: String = chars[..mid].iter().collect();
            t.push('…');
            if Self::width_as_is(&t, size, font) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let mut t: String = chars[..lo].iter().collect();
        t.push('…');
        self.text_as_is(x, y, size, font, color, &t);
    }

    // ── Pixels ──────────────────────────────────────────────────────────────

    #[inline]
    pub fn blend_px(&mut self, x: i32, y: i32, c: u32, a: u32) {
        let (x0, y0, x1, y1) = self.clip;
        if x < x0 || y < y0 || x >= x1 || y >= y1 || a == 0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        self.px[i] = blend(self.px[i], c, a.min(255));
    }

    #[inline]
    pub fn add_px(&mut self, x: i32, y: i32, c: u32, a: u32) {
        let (x0, y0, x1, y1) = self.clip;
        if x < x0 || y < y0 || x >= x1 || y >= y1 || a == 0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        self.px[i] = add(self.px[i], c, a.min(255));
    }

    /// Opaque fill.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let x0 = x.max(cx0);
        let y0 = y.max(cy0);
        let x1 = (x + w).min(cx1);
        let y1 = (y + h).min(cy1);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = (yy * self.w) as usize;
            self.px[row + x0 as usize..row + x1 as usize].fill(c | 0xFF00_0000);
        }
    }

    /// Alpha-blended fill; `a` 0..255.
    pub fn blend_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: u32) {
        if a >= 255 {
            return self.fill_rect(x, y, w, h, c);
        }
        let (cx0, cy0, cx1, cy1) = self.clip;
        let x0 = x.max(cx0);
        let y0 = y.max(cy0);
        let x1 = (x + w).min(cx1);
        let y1 = (y + h).min(cy1);
        for yy in y0..y1 {
            let row = (yy * self.w) as usize;
            for p in &mut self.px[row + x0 as usize..row + x1.max(x0) as usize] {
                *p = blend(*p, c, a);
            }
        }
    }

    pub fn add_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: u32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let x0 = x.max(cx0);
        let y0 = y.max(cy0);
        let x1 = (x + w).min(cx1);
        let y1 = (y + h).min(cy1);
        for yy in y0..y1 {
            let row = (yy * self.w) as usize;
            for p in &mut self.px[row + x0 as usize..row + x1.max(x0) as usize] {
                *p = add(*p, c, a);
            }
        }
    }

    /// Vertical gradient, opaque.
    pub fn vgradient(&mut self, x: i32, y: i32, w: i32, h: i32, top: u32, bottom: u32) {
        for yy in 0..h {
            let c = mix(top, bottom, yy as f32 / h.max(1) as f32);
            self.fill_rect(x, y + yy, w, 1, c);
        }
    }

    pub fn hline(&mut self, x: i32, y: i32, w: i32, c: u32, a: u32) {
        self.blend_rect(x, y, w, 1, c, a);
    }

    pub fn vline(&mut self, x: i32, y: i32, h: i32, c: u32, a: u32) {
        self.blend_rect(x, y, 1, h, c, a);
    }

    // ── Rounded rectangles ──────────────────────────────────────────────────

    /// Coverage of pixel (px,py) for a rounded rect, 0..1.
    fn rr_cov(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
        let cx = if px < x + r { x + r } else if px > x + w - r { x + w - r } else { px };
        let cy = if py < y + r { y + r } else if py > y + h - r { y + h - r } else { py };
        let dx = px - cx;
        let dy = py - cy;
        if dx == 0.0 && dy == 0.0 {
            // Inside the straight part: edge distance only.
            let d = (px - x).min(x + w - px).min(py - y).min(y + h - py);
            return clamp01(d + 0.5);
        }
        clamp01(r - sqrt(dx * dx + dy * dy) + 0.5)
    }

    /// Filled rounded rect blended with alpha `a`.
    pub fn rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32, a: u32) {
        let r = r.min(w / 2).min(h / 2).max(0);
        if w <= 0 || h <= 0 {
            return;
        }
        // Middle band: plain spans.
        self.blend_rect(x, y + r, w, h - 2 * r, c, a);
        // Top/bottom bands: plain middle spans plus antialiased corners.
        self.blend_rect(x + r, y, w - 2 * r, r, c, a);
        self.blend_rect(x + r, y + h - r, w - 2 * r, r, c, a);
        let (fx, fy, fw, fh, fr) = (x as f32, y as f32, w as f32, h as f32, r as f32);
        for (ox, oy) in [(x, y), (x + w - r, y), (x, y + h - r), (x + w - r, y + h - r)] {
            for yy in oy..oy + r {
                for xx in ox..ox + r {
                    let cov = Self::rr_cov(xx as f32 + 0.5, yy as f32 + 0.5, fx, fy, fw, fh, fr);
                    if cov > 0.0 {
                        self.blend_px(xx, yy, c, (cov * a as f32) as u32);
                    }
                }
            }
        }
    }

    /// Rounded rect outline of thickness `t`.
    pub fn rrect_stroke(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, t: i32, c: u32, a: u32) {
        let r = r.min(w / 2).min(h / 2).max(t);
        if w <= 0 || h <= 0 {
            return;
        }
        self.blend_rect(x + r, y, w - 2 * r, t, c, a);
        self.blend_rect(x + r, y + h - t, w - 2 * r, t, c, a);
        self.blend_rect(x, y + r, t, h - 2 * r, c, a);
        self.blend_rect(x + w - t, y + r, t, h - 2 * r, c, a);
        let (fx, fy, fw, fh, fr, ft) = (x as f32, y as f32, w as f32, h as f32, r as f32, t as f32);
        for (ox, oy) in [(x, y), (x + w - r, y), (x, y + h - r), (x + w - r, y + h - r)] {
            for yy in oy..oy + r {
                for xx in ox..ox + r {
                    let px = xx as f32 + 0.5;
                    let py = yy as f32 + 0.5;
                    let outer = Self::rr_cov(px, py, fx, fy, fw, fh, fr);
                    let inner = Self::rr_cov(px, py, fx + ft, fy + ft, fw - 2.0 * ft, fh - 2.0 * ft, (fr - ft).max(0.0));
                    let cov = outer - inner;
                    if cov > 0.0 {
                        self.blend_px(xx, yy, c, (cov * a as f32) as u32);
                    }
                }
            }
        }
    }

    /// Soft outer glow around a rounded rect (additive).
    pub fn rrect_glow(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, spread: i32, c: u32, a: u32) {
        let sp = spread.max(1);
        let fr = r as f32;
        for i in 1..=sp {
            let fall = 1.0 - i as f32 / (sp + 1) as f32;
            let aa = (a as f32 * fall * fall / sp as f32 * 2.0) as u32;
            if aa == 0 {
                continue;
            }
            self.rrect_stroke(x - i, y - i, w + 2 * i, h + 2 * i, (fr + i as f32) as i32, 1, c, aa);
        }
    }

    // ── Circles ─────────────────────────────────────────────────────────────

    /// Antialiased filled disc.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: u32, a: u32) {
        let x0 = floor(cx - r - 1.0) as i32;
        let x1 = (cx + r + 1.0) as i32 + 1;
        let y0 = floor(cy - r - 1.0) as i32;
        let y1 = (cy + r + 1.0) as i32 + 1;
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let cov = clamp01(r - sqrt(dx * dx + dy * dy) + 0.5);
                if cov > 0.0 {
                    self.blend_px(x, y, c, (cov * a as f32) as u32);
                }
            }
        }
    }

    /// Antialiased ring of width `t` centered on radius `r`.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, t: f32, c: u32, a: u32) {
        self.arc(cx, cy, r, t, 0.0, TAU, c, a, false);
    }

    /// Ring segment from angle `a0` spanning `span` radians (clockwise,
    /// 0 = east). `additive` selects glow-style blending.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, t: f32, a0: f32, span: f32, c: u32, a: u32, additive: bool) {
        let ro = r + t / 2.0 + 1.0;
        let x0 = floor(cx - ro) as i32;
        let x1 = (cx + ro) as i32 + 1;
        let y0 = floor(cy - ro) as i32;
        let y1 = (cy + ro) as i32 + 1;
        let full = span >= TAU - 0.001;
        let (cx0, cy0, cx1, cy1) = self.clip;
        let ri = (r - t / 2.0 - 1.0).max(0.0);
        let ri2 = ri * ri;
        let ro2 = ro * ro;
        for y in y0.max(cy0)..y1.min(cy1) {
            let dy = y as f32 + 0.5 - cy;
            for x in x0.max(cx0)..x1.min(cx1) {
                let dx = x as f32 + 0.5 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 < ri2 || d2 > ro2 {
                    continue;
                }
                let d = sqrt(d2);
                let cov = clamp01(t / 2.0 + 0.5 - abs(d - r));
                if cov <= 0.0 {
                    continue;
                }
                if !full {
                    let mut ang = atan2(dy, dx) - a0;
                    while ang < 0.0 {
                        ang += TAU;
                    }
                    while ang >= TAU {
                        ang -= TAU;
                    }
                    if ang > span {
                        continue;
                    }
                }
                let aa = (cov * a as f32) as u32;
                if additive {
                    self.add_px(x, y, c, aa);
                } else {
                    self.blend_px(x, y, c, aa);
                }
            }
        }
    }

    /// Additive radial glow with quadratic falloff.
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, c: u32, intensity: f32) {
        if intensity <= 0.0 || r <= 0.5 {
            return;
        }
        let x0 = floor(cx - r) as i32;
        let x1 = (cx + r) as i32 + 1;
        let y0 = floor(cy - r) as i32;
        let y1 = (cy + r) as i32 + 1;
        let inv = 1.0 / (r * r);
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in y0.max(cy0)..y1.min(cy1) {
            let dy = y as f32 + 0.5 - cy;
            for x in x0.max(cx0)..x1.min(cx1) {
                let dx = x as f32 + 0.5 - cx;
                let q = 1.0 - (dx * dx + dy * dy) * inv;
                if q <= 0.0 {
                    continue;
                }
                let a = (q * q * intensity * 255.0) as u32;
                if a > 0 {
                    self.add_px(x, y, c, a);
                }
            }
        }
    }

    // ── Lines ───────────────────────────────────────────────────────────────

    /// Antialiased thick line via distance to segment. `additive` for glow.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: u32, a: u32, additive: bool) {
        let hw = width / 2.0;
        let pad = hw + 1.5;
        let bx0 = floor(x0.min(x1) - pad) as i32;
        let bx1 = (x0.max(x1) + pad) as i32 + 1;
        let by0 = floor(y0.min(y1) - pad) as i32;
        let by1 = (y0.max(y1) + pad) as i32 + 1;
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len2 = dx * dx + dy * dy;
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in by0.max(cy0)..by1.min(cy1) {
            for x in bx0.max(cx0)..bx1.min(cx1) {
                let px = x as f32 + 0.5 - x0;
                let py = y as f32 + 0.5 - y0;
                let t = if len2 > 0.0 { clamp01((px * dx + py * dy) / len2) } else { 0.0 };
                let ex = px - dx * t;
                let ey = py - dy * t;
                let d = sqrt(ex * ex + ey * ey);
                let cov = clamp01(hw + 0.5 - d);
                if cov <= 0.0 {
                    continue;
                }
                let aa = (cov * a as f32) as u32;
                if additive {
                    self.add_px(x, y, c, aa);
                } else {
                    self.blend_px(x, y, c, aa);
                }
            }
        }
    }

    /// Line with a soft additive halo around a crisp core.
    pub fn glow_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, core: f32, c: u32, a: u32) {
        self.line(x0, y0, x1, y1, core * 4.0, c, a / 6, true);
        self.line(x0, y0, x1, y1, core * 2.0, c, a / 4, true);
        self.line(x0, y0, x1, y1, core, c, a, false);
    }

    /// Thin 1px line (fast path for grids), blended.
    pub fn line1(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: u32, a: u32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = abs(dx).max(abs(dy)).max(1.0) as i32;
        let sx = dx / steps as f32;
        let sy = dy / steps as f32;
        let mut x = x0;
        let mut y = y0;
        for _ in 0..=steps {
            self.blend_px(x as i32, y as i32, c, a);
            x += sx;
            y += sy;
        }
    }

    // ── Composite ───────────────────────────────────────────────────────────

    /// Blend a packed RGB image (`w*h*3` bytes) with alpha `a` at (x, y).
    pub fn blit_rgb(&mut self, x: i32, y: i32, w: i32, h: i32, rgb_px: &[u8], a: u32) {
        if rgb_px.len() < (w * h * 3) as usize {
            return;
        }
        for yy in 0..h {
            for xx in 0..w {
                let i = ((yy * w + xx) * 3) as usize;
                let c = rgb(rgb_px[i] as u32, rgb_px[i + 1] as u32, rgb_px[i + 2] as u32);
                self.blend_px(x + xx, y + yy, c, a);
            }
        }
    }

    /// Copy a same-sized layer into this framebuffer.
    pub fn copy_from(&mut self, src: &[u32]) {
        if src.len() == self.px.len() {
            self.px.copy_from_slice(src);
        }
    }
}
