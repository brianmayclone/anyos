//! The picture of a tile: a small view that fills it, or a symbol in its middle.

use alloc::vec::Vec;
use core::cell::RefCell;

/// Logical size of a symbol.
const SYMBOL: u32 = 40;

pub struct Picture {
    pixels: Vec<u32>,
    w: u32,
    h: u32,
    fills: bool,
    /// The pixels as they were drawn last, with their size.
    drawn: RefCell<(u32, u32, Vec<u32>)>,
}

impl Picture {
    /// None unless there are enough pixels for the size.
    pub fn new(pixels: &[u32], w: u32, h: u32, fills: bool) -> Option<Self> {
        let len = (w as usize).checked_mul(h as usize).filter(|&len| len > 0)?;
        Some(Self { pixels: pixels.get(..len)?.to_vec(), w, h, fills, drawn: RefCell::default() })
    }

    pub fn draw(&self, surface: &crate::draw::Surface, x: i32, y: i32, w: u32, h: u32, corner: u32) {
        let symbol = crate::theme::scale(SYMBOL);
        let (dw, dh) = if self.fills { (w, h) } else { (symbol, symbol) };
        let mut drawn = self.drawn.borrow_mut();
        if (drawn.0, drawn.1) != (dw, dh) {
            let mut pixels = scaled(&self.pixels, (self.w, self.h), (dw, dh), self.fills);
            if self.fills {
                round(&mut pixels, dw, dh, corner);
            }
            *drawn = (dw, dh, pixels);
        }
        crate::draw::blit_argb(surface, x + (w - dw) as i32 / 2, y + (h - dh) as i32 / 2, dw, dh, &drawn.2);
    }
}

/// The average of all source pixels behind each new one. A picture that fills
/// its tile keeps its upper part, a symbol is shown completely.
pub fn scaled(src: &[u32], (sw, sh): (u32, u32), (dw, dh): (u32, u32), fills: bool) -> Vec<u32> {
    let (sw64, sh64, dw64, dh64) = (sw as u64, sh as u64, dw as u64, dh as u64);
    // Source width and height that are shown, and what stays free around them.
    let wide = sw64 * dh64 > sh64 * dw64;
    let (used_w, used_h, left) = match (fills, wide) {
        (true, true) => ((sh64 * dw64 / dh64).max(1), sh64, (sw64 - (sh64 * dw64 / dh64).max(1)) / 2),
        (true, false) => (sw64, (sw64 * dh64 / dw64).max(1), 0),
        _ => (sw64, sh64, 0),
    };
    let mut out = Vec::with_capacity((dw64 * dh64) as usize);
    for y in 0..dh64 {
        let top = y * used_h / dh64;
        let bottom = ((y + 1) * used_h).div_ceil(dh64).clamp(top + 1, sh64);
        for x in 0..dw64 {
            let from = left + x * used_w / dw64;
            let to = (left + ((x + 1) * used_w).div_ceil(dw64)).clamp(from + 1, sw64);
            let (mut alpha, mut sums, mut count) = (0u64, [0u64; 3], 0u64);
            for row in top..bottom {
                for &pixel in &src[(row * sw64 + from) as usize..(row * sw64 + to) as usize] {
                    let a = (pixel >> 24) as u64;
                    alpha += a;
                    count += 1;
                    for (sum, shift) in sums.iter_mut().zip([16, 8, 0]) {
                        *sum += a * (pixel >> shift & 255) as u64;
                    }
                }
            }
            let part = |sum: u64| if alpha == 0 { 0 } else { (sum / alpha) as u32 };
            out.push((alpha / count) as u32 * 0x100_0000 | part(sums[0]) << 16 | part(sums[1]) << 8 | part(sums[2]));
        }
    }
    out
}

/// Take the corners off, with soft edges.
pub fn round(pixels: &mut [u32], w: u32, h: u32, corner: u32) {
    let r = corner.min(w / 2).min(h / 2) as i32;
    for y in 0..r {
        for x in 0..r {
            // Sixteen samples in each pixel, in units of an eighth.
            let inside = (0..16).filter(|n| {
                let (dx, dy) = (8 * (r - x) - 1 - 2 * (n % 4), 8 * (r - y) - 1 - 2 * (n / 4));
                dx * dx + dy * dy <= 64 * r * r
            }).count() as u32;
            for (px, py) in [(x, y), (w as i32 - 1 - x, y), (x, h as i32 - 1 - y), (w as i32 - 1 - x, h as i32 - 1 - y)] {
                let pixel = &mut pixels[(py as u32 * w + px as u32) as usize];
                *pixel = *pixel & 0xff_ffff | (*pixel >> 24) * inside / 16 << 24;
            }
        }
    }
}
