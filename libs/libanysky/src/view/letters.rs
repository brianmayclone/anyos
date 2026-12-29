//! One picture with all letters, a soft dot for smoke and light and a white
//! corner for plain areas, and one with the signs of the signal view.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::math::{hash, smooth, sqrt};

/// Draws text of the system, white on black.
pub trait Pen {
    /// Width and height in pixels.
    fn measure(&mut self, bold: bool, size: u16, text: &str) -> [i32; 2];
    /// Into a picture of this width, one number a pixel, only the lowest eight bits count.
    fn draw(&mut self, bold: bool, size: u16, text: &str, picture: &mut [u32], width: usize, at: [i32; 2]);
}

pub const PAGE: usize = 1024;
const OTHER: &str = "äöüÄÖÜß·×–„“…→";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Font {
    Small,
    Text,
    Title,
}

#[derive(Clone, Copy, Default)]
pub struct Glyph {
    pub uv: [f32; 4],
    pub size: [f32; 2],
    pub step: f32,
}

pub struct Letters {
    glyphs: BTreeMap<(Font, char), Glyph>,
    pub height: [f32; 3],
    pub pixels: Vec<u8>,
}

/// Where the white corner and the dot are, as parts of the picture.
pub const WHITE: [f32; 4] = [2.0 / PAGE as f32; 4];
pub const DOT: [f32; 4] = [8.0 / PAGE as f32, 8.0 / PAGE as f32, 72.0 / PAGE as f32, 72.0 / PAGE as f32];

impl Letters {
    pub fn new(pen: &mut dyn Pen, scale: f32) -> Letters {
        // Opaque, so that the edges of letters are mixed into the colour.
        let mut page = vec![0xFF00_0000u32; PAGE * PAGE];
        for y in 0..5 {
            page[y * PAGE..y * PAGE + 5].fill(255);
        }
        for y in 0..64 {
            for x in 0..64 {
                let (a, b) = (x as f32 - 31.5, y as f32 - 31.5);
                let k = 1.0 - smooth(0.0, 31.0, sqrt(a * a + b * b));
                page[(y + 8) * PAGE + x + 8] = (k * 255.0) as u32;
            }
        }
        let mut glyphs = BTreeMap::new();
        let mut height = [0.0; 3];
        let (mut x, mut y, mut row) = (80, 0, 74);
        for (font, bold, size) in [(Font::Small, false, 12.0), (Font::Text, false, 14.0), (Font::Title, true, 18.0)] {
            let size = (size * scale + 0.5) as u16;
            let mut high = 0;
            for c in (' '..='~').chain(OTHER.chars()) {
                let mut one = String::new();
                one.push(c);
                let [w, h] = pen.measure(bold, size, &one);
                // The exact step shows only over a longer distance.
                let ten: String = core::iter::once('|').chain(core::iter::repeat_n(c, 10)).chain(core::iter::once('|')).collect();
                let step = (pen.measure(bold, size, &ten)[0] - pen.measure(bold, size, "||")[0]) as f32 / 10.0;
                let (w, h) = (w.clamp(1, 120) + 2, h.clamp(1, 160) + 1);
                high = high.max(h - 1);
                if x + w >= PAGE as i32 {
                    (x, y, row) = (0, y + row + 1, 0);
                }
                if y + h >= PAGE as i32 {
                    break;
                }
                pen.draw(bold, size, &one, &mut page, PAGE, [x + 1, y]);
                let k = 1.0 / PAGE as f32;
                glyphs.insert((font, c), Glyph { uv: [x as f32 * k, y as f32 * k, (x + w) as f32 * k, (y + h) as f32 * k], size: [w as f32, h as f32], step });
                x += w + 1;
                row = row.max(h);
            }
            height[font as usize] = high as f32;
        }
        let pixels = page.iter().flat_map(|p| [*p as u8, *p as u8, *p as u8, 255]).collect();
        Letters { glyphs, height, pixels }
    }
    pub fn glyph(&self, font: Font, c: char) -> Glyph {
        self.glyphs.get(&(font, c)).or_else(|| self.glyphs.get(&(font, '?'))).copied().unwrap_or_default()
    }
    pub fn width(&self, font: Font, text: &str) -> f32 {
        text.chars().map(|c| self.glyph(font, c).step).sum()
    }
}

/// Signs of our own: gears, tubes, coils, valves and switches, eight by eight.
const SIGNS: [u64; 24] = [
    0x5A7E_42DB_DB42_7E5A, 0x1818_FF00_00FF_1818, 0x3C42_9999_9942_3C00, 0x0814_22C1_2214_0800, 0x6699_9966_6699_9966,
    0x1010_FE92_9210_1038, 0x7E42_5A5A_425A_7E18, 0x1824_4281_8142_2418, 0x00FF_8181_BDA5_E700, 0x10FE_10FE_1010_1000,
    0x8142_2418_1824_4281, 0x3C24_2424_FF24_2424, 0x7010_1E12_1210_7010, 0x183C_7EFF_1818_1818, 0x4444_FE44_44FE_4444,
    0xF090_90F1_0F09_090F, 0x0018_3C66_663C_1800, 0x1F11_11F1_1F11_11F0, 0x1028_4482_FE10_1010, 0x7C82_BAAA_BA82_7C00,
    0x9292_9292_FE10_1010, 0x0066_6600_4242_3C00, 0x80C0_A090_90A0_C080, 0x3844_8292_9282_4438,
];
pub const SIGN_PAGE: usize = 256;

pub fn signs() -> Vec<u8> {
    let mut out = vec![0u8; SIGN_PAGE * SIGN_PAGE * 4];
    for y in 0..SIGN_PAGE {
        for x in 0..SIGN_PAGE {
            let h = hash((x / 16 + y / 16 * 16) as u32 + 7000);
            let sign = SIGNS[h as usize % SIGNS.len()];
            let (a, b) = ((x % 16) as i32 / 2, (y % 16) as i32 / 2);
            // A gap between the signs, also below and beside.
            let on = x % 16 < 14 && y % 16 < 14 && sign >> (63 - (b * 8 + a)) & 1 == 1;
            let v = if on { 255 } else { 0 };
            out[(y * SIGN_PAGE + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    out
}

/// Clouds that fit together at every edge.
pub fn clouds() -> Vec<u8> {
    let n = 256usize;
    let value = |x: f32, y: f32, cells: i32, seed: u32| {
        let (ix, iy) = (x as i32, y as i32);
        let (tx, ty) = (smooth(0.0, 1.0, x - ix as f32), smooth(0.0, 1.0, y - iy as f32));
        let at = |a: i32, b: i32| crate::math::unit(crate::math::hash2((ix + a) % cells, (iy + b) % cells, seed));
        let (p, q) = (at(0, 0) + (at(1, 0) - at(0, 0)) * tx, at(0, 1) + (at(1, 1) - at(0, 1)) * tx);
        p + (q - p) * ty
    };
    let mut out = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let (mut sum, mut part, mut cells) = (0.0, 0.5, 5);
            for k in 0..5 {
                // Folded noise looks like heaps, not like fog.
                let a = value(u * cells as f32, v * cells as f32, cells, k);
                sum += (1.0 - (2.0 * a - 1.0).abs()) * part;
                part *= 0.5;
                cells *= 2;
            }
            let c = (sum.clamp(0.0, 1.0) * 255.0) as u8;
            out.extend_from_slice(&[c, c, c, 255]);
        }
    }
    out
}
