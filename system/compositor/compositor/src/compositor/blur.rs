//! Soft pictures for frosted glass: a box filter over a part of a picture.

use alloc::vec::Vec;

/// Sums of the three colours of each column
type Sum = [u32; 4];

#[inline(always)]
fn split(p: u32) -> Sum {
    [p & 0xff, p >> 8 & 0xff, p >> 16 & 0xff, 0]
}

#[inline(always)]
fn join(s: Sum, average: impl Fn(u32) -> u32) -> u32 {
    0xff00_0000 | average(s[2]) << 16 | average(s[1]) << 8 | average(s[0])
}

#[inline(always)]
fn slide(sum: &mut Sum, add: u32, remove: u32) {
    let (a, r) = (split(add), split(remove));
    for c in 0..4 {
        sum[c] = sum[c] + a[c] - r[c];
    }
}

/// Blur the area `rx, ry, rw, rh` of a picture with rows of `fb_w` pixels.
/// Pixels beside the area count, the border of the picture is repeated.
/// Two passes come close to a Gaussian. `temp` only saves allocations.
pub(crate) fn blur_back_buffer_region(
    bb: &mut [u32], fb_w: u32, fb_h: u32,
    rx: i32, ry: i32, rw: u32, rh: u32,
    radius: u32, passes: u32, temp: &mut Vec<u32>,
) {
    let (x0, y0) = (rx.max(0) as usize, ry.max(0) as usize);
    let x1 = (rx.saturating_add_unsigned(rw).max(0) as usize).min(fb_w as usize);
    let y1 = (ry.saturating_add_unsigned(rh).max(0) as usize).min(fb_h as usize);
    if x0 >= x1 || y0 >= y1 || radius == 0 {
        return;
    }
    let r = (radius as usize).min((x1 - x0).max(y1 - y0));
    let kernel = 2 * r as u32 + 1;
    let area = Area { x0, x1, y0, y1, stride: fb_w as usize, height: fb_h as usize, r };
    for _ in 0..passes {
        if kernel < 256 {
            area.short_pass(bb, temp, Divide::new(kernel));
        } else {
            let n = (1u64 << 40).div_ceil(kernel as u64);
            area.pass(bb, temp, |sum| ((sum as u64 * n) >> 40) as u32);
        }
    }
}

/// Exact division of 16-bit numbers by the same odd number, eight at a time
#[derive(Clone, Copy)]
struct Divide { factor: u16, shift: u32 }

impl Divide {
    fn new(by: u32) -> Self {
        let bits = by.ilog2() + 1;
        Self { factor: ((1u32 << (16 + bits)).div_ceil(by) - (1 << 16)) as u16, shift: bits - 1 }
    }
    #[inline(always)]
    fn of(self, n: u16) -> u16 {
        let high = (n as u32 * self.factor as u32 >> 16) as u16;
        ((n - high) / 2 + high) >> self.shift
    }
}

struct Area { x0: usize, x1: usize, y0: usize, y1: usize, stride: usize, height: usize, r: usize }

impl Area {
    #[inline(always)]
    fn pass(&self, bb: &mut [u32], temp: &mut Vec<u32>, average: impl Fn(u32) -> u32 + Copy) {
        let &Self { x0, x1, y0, y1, stride, height, r } = self;
        let w = x1 - x0;
        // Rows first
        temp.clear();
        temp.resize(w * (r + 5), 0);
        for y in y0..y1 {
            let row = &mut bb[y * stride..][..stride];
            let at = |x: isize| x.clamp(0, stride as isize - 1) as usize;
            let mut sum = [0; 4];
            for x in x0 as isize - r as isize..=(x0 + r) as isize {
                slide(&mut sum, row[at(x)], 0);
            }
            for (x, out) in (x0 as isize..).zip(&mut temp[..w]) {
                *out = join(sum, average);
                slide(&mut sum, row[at(x + r as isize + 1)], row[at(x - r as isize)]);
            }
            row[x0..x1].copy_from_slice(&temp[..w]);
        }
        // Then all columns at once, line by line. `kept` holds the lines above
        // as they were before.
        let (sums, kept) = temp.split_at_mut(4 * w);
        sums.fill(0);
        let sums = sums.as_chunks_mut::<4>().0;
        let line = |y: isize| y.clamp(0, height as isize - 1) as usize;
        for y in y0 as isize - r as isize..=(y0 + r) as isize {
            for (sum, &p) in sums.iter_mut().zip(&bb[line(y) * stride + x0..][..w]) {
                slide(sum, p, 0);
            }
        }
        for y in y0..y1 {
            let slot = (y % (r + 1)) * w;
            kept[slot..slot + w].copy_from_slice(&bb[y * stride + x0..][..w]);
            for (out, &sum) in bb[y * stride + x0..][..w].iter_mut().zip(sums.iter()) {
                *out = join(sum, average);
            }
            let add = line((y + r + 1) as isize);
            let remove = line(y as isize - r as isize);
            // The last line may be this one, when the area ends with the picture.
            let old = |line: usize| if line >= y0 && line <= y { Some((line % (r + 1)) * w) } else { None };
            let add = match old(add) { Some(at) => &kept[at..at + w], None => &bb[add * stride + x0..][..w] };
            let remove = match old(remove) { Some(at) => &kept[at..at + w], None => &bb[remove * stride + x0..][..w] };
            for ((sum, &a), &b) in sums.iter_mut().zip(add).zip(remove) {
                slide(sum, a, b);
            }
        }
    }

    /// Like `pass`, for sums that fit into 16 bits: 255 * 255 at most
    fn short_pass(&self, bb: &mut [u32], temp: &mut Vec<u32>, by: Divide) {
        let &Self { x0, x1, y0, y1, stride, height, r } = self;
        let w = x1 - x0;
        temp.clear();
        temp.resize((w * (r + 3)).max(2 * (w + 2 * r + 1)), 0);
        let at = |x: isize| x.clamp(0, stride as isize - 1) as usize;
        // Two rows at once, the last one twice if their number is odd
        let pairs = &mut temp[..2 * (w + 2 * r + 1)].as_chunks_mut::<2>().0;
        for y in (y0..y1).step_by(2) {
            let below = if y + 1 < y1 { y + 1 } else { y };
            let (a, b) = (&bb[y * stride..][..stride], &bb[below * stride..][..stride]);
            // The border is repeated. Between it, the rows are only woven.
            let from = x0 as isize - r as isize;
            let left = (-from).max(0) as usize;
            let right = pairs.len().min((stride as isize - from) as usize);
            pairs[..left].fill([a[0], b[0]]);
            let inner = at(from)..at(from) + right - left;
            for ((pair, &a), &b) in pairs[left..right].iter_mut().zip(&a[inner.clone()]).zip(&b[inner]) {
                *pair = [a, b];
            }
            pairs[right..].fill([a[stride - 1], b[stride - 1]]);
            by.slide(pairs, 2 * r + 1);
            for (out, pair) in bb[y * stride + x0..][..w].iter_mut().zip(pairs.iter()) { *out = pair[0]; }
            for (out, pair) in bb[below * stride + x0..][..w].iter_mut().zip(pairs.iter()) { *out = pair[1]; }
        }
        let (sums, kept) = temp.split_at_mut(2 * w);
        sums.fill(0);
        let sums = halves(sums);
        let line = |y: isize| y.clamp(0, height as isize - 1) as usize;
        for y in y0 as isize - r as isize..=(y0 + r) as isize {
            for (sum, &add) in sums.iter_mut().zip(bytes(&bb[line(y) * stride + x0..][..w])) {
                *sum += add as u16;
            }
        }
        for y in y0..y1 {
            let slot = (y % (r + 1)) * w;
            kept[slot..slot + w].copy_from_slice(&bb[y * stride + x0..][..w]);
            let out = &mut bb[y * stride + x0..][..w];
            for (out, sum) in bytes_mut(out).iter_mut().zip(sums.iter()) {
                *out = by.of(*sum) as u8;
            }
            for p in out {
                *p |= 0xff00_0000;
            }
            let source = |line: usize| match line >= y0 && line <= y {
                true => &kept[(line % (r + 1)) * w..][..w],
                false => &bb[line * stride + x0..][..w],
            };
            let add = source(line((y + r + 1) as isize));
            let remove = source(line(y as isize - r as isize));
            for ((sum, &add), &remove) in sums.iter_mut().zip(bytes(add)).zip(bytes(remove)) {
                *sum = sum.wrapping_add(add as u16).wrapping_sub(remove as u16);
            }
        }
    }
}

impl Divide {
    /// Replace each pair of pixels by the mean of the `kernel` pairs from it on.
    fn slide(self, pairs: &mut [[u32; 2]], kernel: usize) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use core::arch::x86_64::*;
            let zero = _mm_setzero_si128();
            let wide = |p: &[u32; 2]| _mm_unpacklo_epi8(_mm_loadl_epi64(p.as_ptr().cast()), zero);
            let factor = _mm_set1_epi16(self.factor as i16);
            let shift = _mm_cvtsi32_si128(self.shift as i32);
            let solid = _mm_set1_epi32(0xff00_0000u32 as i32);
            let mut sum = zero;
            for pair in &pairs[..kernel] {
                sum = _mm_add_epi16(sum, wide(pair));
            }
            for i in 0..pairs.len() - kernel {
                let high = _mm_mulhi_epu16(sum, factor);
                let mean = _mm_srl_epi16(_mm_add_epi16(_mm_srli_epi16::<1>(_mm_sub_epi16(sum, high)), high), shift);
                let next = wide(&pairs[i + kernel]);
                sum = _mm_sub_epi16(_mm_add_epi16(sum, next), wide(&pairs[i]));
                let out = _mm_or_si128(_mm_packus_epi16(mean, zero), solid);
                _mm_storel_epi64(pairs[i].as_mut_ptr().cast(), out);
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let wide = |p: [u32; 2]| (p[0] as u64 | (p[1] as u64) << 32).to_le_bytes().map(u16::from);
            let mut sum = [0u16; 8];
            for &pair in &pairs[..kernel] {
                let add = wide(pair);
                for c in 0..8 { sum[c] += add[c]; }
            }
            for i in 0..pairs.len() - kernel {
                let mean = u64::from_le_bytes(sum.map(|n| self.of(n) as u8));
                let (add, remove) = (wide(pairs[i + kernel]), wide(pairs[i]));
                for c in 0..8 { sum[c] = sum[c].wrapping_add(add[c]).wrapping_sub(remove[c]); }
                pairs[i] = [mean as u32 | 0xff00_0000, (mean >> 32) as u32 | 0xff00_0000];
            }
        }
    }
}

fn bytes(pixels: &[u32]) -> &[u8] {
    unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len() * 4) }
}
fn bytes_mut(pixels: &mut [u32]) -> &mut [u8] {
    unsafe { core::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), pixels.len() * 4) }
}
fn halves(words: &mut [u32]) -> &mut [u16] {
    unsafe { core::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), words.len() * 2) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition: the mean of all pixels within `r` of each one
    fn plain(bb: &mut [u32], w: i32, h: i32, [x0, y0, x1, y1]: [i32; 4], r: i32) {
        for down in [false, true] {
            let from = bb.to_vec();
            for (y, x) in (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y, x))) {
                let mut sum = [0u32; 3];
                for d in -r..=r {
                    let (px, py) = if down { (x, (y + d).clamp(0, h - 1)) } else { ((x + d).clamp(0, w - 1), y) };
                    let p = from[(py * w + px) as usize];
                    for c in 0..3 {
                        sum[c] += p >> (8 * c) & 255;
                    }
                }
                let mean = sum.map(|s| s / (2 * r as u32 + 1));
                bb[(y * w + x) as usize] = 0xff00_0000 | mean[2] << 16 | mean[1] << 8 | mean[0];
            }
        }
    }

    #[test]
    fn division_is_exact() {
        for by in (3..256).step_by(2) {
            let divide = Divide::new(by);
            assert!((0..=u16::MAX).all(|n| u32::from(divide.of(n)) == u32::from(n) / by), "{by}");
        }
    }

    #[test]
    fn blur_is_the_mean_of_the_neighbours() {
        let mut state = 1u32;
        let mut random = move |below: u32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) % below
        };
        let mut temp = Vec::new();
        for case in 0..300 {
            // Radii above 127 use wide sums.
            let limit = if case % 10 == 0 { 300 } else { 60 };
            let (w, h) = (1 + random(limit), 1 + random(limit / 2));
            let (x, y) = (random(w), random(h));
            let (rw, rh, r) = (1 + random(w), 1 + random(h), 1 + random(limit / 2));
            let mut fast: Vec<u32> = (0..w * h).map(|_| random(1 << 24) << 8 | random(256)).collect();
            let mut slow = fast.clone();
            let area = [x, y, (x + rw).min(w), (y + rh).min(h)].map(|v| v as i32);
            blur_back_buffer_region(&mut fast, w, h, x as i32, y as i32, rw, rh, r, 1, &mut temp);
            plain(&mut slow, w as i32, h as i32, area, r.min((area[2] - area[0]).max(area[3] - area[1]) as u32) as i32);
            assert!(fast == slow, "{w}x{h} {area:?} radius {r}");
        }
    }
}
