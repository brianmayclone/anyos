//! Rows of pixels for CoreGraphics. Pixels are 0xAARRGGBB with multiplied
//! colours, as in `system/mxe/graphics/cg.h`.
#[cfg(target_arch = "aarch64")]
#[path = "pixels/scalar.rs"]
mod scalar;
#[cfg(target_arch = "aarch64")]
pub use scalar::*;
#[cfg(target_arch = "x86_64")]
include!("pixels/sse.rs");

#[repr(C)]
pub struct Over {
    /// Without a source `solid` is painted.
    source: *const u32,
    cover: *const u8,
    mask: *const u8,
    solid: u32,
    alpha: u32,
}

#[repr(C)]
pub struct Block {
    cover: *const u8,
    mask: *const u8,
    cover_row: usize,
    mask_row: usize,
    solid: u32,
}

fn scaled_byte(v: u32, a: u32) -> u32 {
    let t = v * a + 128;
    (t + (t >> 8)) >> 8
}
fn scaled_pixel(p: u32, a: u32) -> u32 {
    let two = |v: u32| {
        let t = v * a + 0x0080_0080;
        (t + (t >> 8 & 0x00FF_00FF)) >> 8 & 0x00FF_00FF
    };
    two(p & 0x00FF_00FF) | two(p >> 8 & 0x00FF_00FF) << 8
}

#[repr(C)]
pub struct Image {
    pixels: *const u32,
    width: i32,
    height: i32,
    tiled: i32,
    smooth: i32,
    /// Where the first pixel of the row lies in the picture, and the step to the next.
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

#[inline(always)]
fn floor(v: f64) -> i32 {
    let t = v as i32;
    t - (t as f64 > v) as i32
}

impl Image {
    #[inline(always)]
    fn place(&self, v: i32, size: i32) -> usize {
        (if self.tiled != 0 { v.rem_euclid(size) } else { v.clamp(0, size - 1) }) as usize
    }
    #[inline(always)]
    unsafe fn row(&self, y: i32) -> *const u32 {
        self.pixels.add(self.place(y, self.height) * self.width as usize)
    }
}

/// The number of colours in a ramp, as in `cg.h`.
const RAMP: usize = 1024;
/// Colours along a line across a ramp: the first pixel lies at `t`, each further one
/// `step` on. Bit 0 of `ends`: also before the ramp, bit 1: also behind it.
pub unsafe extern "C" fn mxe_pixels_ramp(o: *mut u32, n: usize, ramp: *const u32, t: f64, step: f64, ends: u32) {
    let at = |t: f64| {
        if t < 0.0 && ends & 1 == 0 || t > 1.0 && ends & 2 == 0 {
            return 0;
        }
        let v = t.clamp(0.0, 1.0) * (RAMP - 1) as f64;
        // Rounds as `lrint` does. NaN becomes a number outside.
        #[cfg(target_arch = "x86_64")]
        let index = _mm_cvtsd_si32(_mm_set_sd(v)) as usize;
        #[cfg(target_arch = "aarch64")]
        let index = if v.is_nan() { RAMP - 1 } else { v.round_ties_even() as usize };
        *ramp.add(index.min(RAMP - 1))
    };
    let o = std::slice::from_raw_parts_mut(o, n);
    if step == 0.0 {
        return o.fill(at(t));
    }
    o.iter_mut().enumerate().for_each(|(i, o)| *o = at(t + step * i as f64));
}

/// Softens the alpha of black pixels with three averages over `2r + 1` along the
/// rows and three down the columns, which comes close to a normal distribution.
pub unsafe extern "C" fn mxe_pixels_blur(px: *mut u32, w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || r == 0 || r > 2000 {
        return;
    }
    let px = std::slice::from_raw_parts_mut(px, w * h);
    let k = 2 * r as u32 + 1;
    // Dividing by `k` for sums of `k` numbers of 16 bits.
    let part = (1u64 << 40) / k as u64 + 1;
    let mean = move |sum: u32| ((sum + k / 2) as u64 * part >> 40) as u32;
    let mut other = vec![0u32; w];
    for row in px.chunks_exact_mut(w) {
        row.iter_mut().for_each(|p| *p = *p >> 24 << 8);
        for _ in 0..3 {
            let mut sum: u32 = row[..r.min(w)].iter().sum();
            for x in 0..w {
                if x + r < w {
                    sum += row[x + r];
                }
                other[x] = mean(sum);
                if x >= r {
                    sum -= row[x - r];
                }
            }
            row.copy_from_slice(&other);
        }
    }
    // Whole rows at a time, with the rows that are still needed kept aside.
    let mut kept = vec![0u32; w * (r + 1)];
    let mut sums = vec![0u32; w];
    for _ in 0..3 {
        sums.fill(0);
        for row in px.chunks_exact(w).take(r) {
            sums.iter_mut().zip(row).for_each(|(s, v)| *s += v);
        }
        for y in 0..h {
            if y + r < h {
                sums.iter_mut().zip(&px[(y + r) * w..][..w]).for_each(|(s, v)| *s += v);
            }
            let row = &mut px[y * w..][..w];
            kept[y % (r + 1) * w..][..w].copy_from_slice(row);
            row.iter_mut().zip(&sums).for_each(|(o, s)| *o = mean(*s));
            if y >= r {
                sums.iter_mut().zip(&kept[(y - r) % (r + 1) * w..][..w]).for_each(|(s, v)| *s -= v);
            }
        }
    }
    px.iter_mut().for_each(|p| *p = ((*p + 128) >> 8).min(255) << 24);
}

const SWAPPED: u32 = 1;
const ALPHA_FIRST: u32 = 2;
const HAS_ALPHA: u32 = 4;
const MULTIPLIED: u32 = 8;

/// Turns `n` pixels of 32 bits into those of CoreGraphics. SWAPPED: the bytes of
/// each number lie in the other order than its places are named.
pub unsafe extern "C" fn mxe_pixels_read(o: *mut u32, p: *const u32, n: usize, kind: u32) {
    let named = |i: usize| {
        let v = p.add(i).read_unaligned();
        let v = if kind & SWAPPED != 0 { v } else { v.swap_bytes() };
        if kind & ALPHA_FIRST != 0 { v } else { v.rotate_right(8) }
    };
    #[cfg(target_arch = "x86_64")]
    if kind == SWAPPED | ALPHA_FIRST {
        // Each frame of a film comes this way.
        let solid = _mm_set1_epi32(0xFF00_0000u32 as i32);
        for i in (0..n & !3).step_by(4) {
            _mm_storeu_si128(o.add(i) as _, _mm_or_si128(_mm_loadu_si128(p.add(i) as _), solid));
        }
        return (n & !3..n).for_each(|i| *o.add(i) = named(i) | 0xFF00_0000);
    }
    if kind & HAS_ALPHA == 0 {
        return (0..n).for_each(|i| *o.add(i) = named(i) | 0xFF00_0000);
    }
    for i in 0..n {
        let v = named(i);
        let a = v >> 24;
        *o.add(i) = if a == 255 {
            v
        } else if kind & MULTIPLIED != 0 {
            a << 24 | (v >> 16 & 255).min(a) << 16 | (v >> 8 & 255).min(a) << 8 | (v & 255).min(a)
        } else {
            let part = |c: u32| {
                let t = c * a + 128;
                (t + (t >> 8)) >> 8
            };
            a << 24 | part(v >> 16 & 255) << 16 | part(v >> 8 & 255) << 8 | part(v & 255)
        };
    }
}

/// The same written out for one number at a time. `rustc --test` runs this file alone.
#[cfg(test)]
#[path = "pixels/tests.rs"]
mod tests;
