//! Rows of pixels for CoreGraphics. The loops run here, because with ARM64
//! programs those of the library are translated. Pixels are 0xAARRGGBB with
//! multiplied colours, as in `system/mxe/graphics/cg.h`.
use std::arch::x86_64::*;

/// `v * a / 255` rounded, for eight numbers.
#[inline(always)]
unsafe fn scale(v: __m128i, a: __m128i) -> __m128i {
    let t = _mm_add_epi16(_mm_mullo_epi16(v, a), _mm_set1_epi16(128));
    _mm_srli_epi16(_mm_add_epi16(t, _mm_srli_epi16(t, 8)), 8)
}

/// Four pixels, each multiplied by the number in all bytes of its place in `a`.
#[inline(always)]
unsafe fn scale4(p: __m128i, a: __m128i) -> __m128i {
    let z = _mm_setzero_si128();
    _mm_packus_epi16(scale(_mm_unpacklo_epi8(p, z), _mm_unpacklo_epi8(a, z)), scale(_mm_unpackhi_epi8(p, z), _mm_unpackhi_epi8(a, z)))
}

/// Four bytes, each repeated over a pixel.
#[inline(always)]
unsafe fn spread(p: *const u8) -> __m128i {
    let v = _mm_cvtsi32_si128((p as *const i32).read_unaligned());
    let v = _mm_unpacklo_epi8(v, v);
    _mm_unpacklo_epi16(v, v)
}

/// The alpha of each pixel in all of its bytes.
#[inline(always)]
unsafe fn alphas(p: __m128i) -> __m128i {
    let a = _mm_srli_epi32(p, 24);
    let a = _mm_or_si128(a, _mm_slli_epi32(a, 8));
    _mm_or_si128(a, _mm_slli_epi32(a, 16))
}

#[repr(C)]
pub struct Over {
    /// Without a source `solid` is painted.
    source: *const u32,
    cover: *const u8,
    mask: *const u8,
    solid: u32,
    alpha: u32,
}

#[inline(always)]
unsafe fn over4(o: &Over, i: usize, d: __m128i, s: *const u32, cover: *const u8, mask: *const u8) -> __m128i {
    let mut q = if s.is_null() { _mm_set1_epi32(o.solid as i32) } else { _mm_loadu_si128(s.add(i).cast()) };
    if o.alpha < 255 && !s.is_null() {
        q = scale4(q, _mm_set1_epi8(o.alpha as i8));
    }
    let v = match (cover.is_null(), mask.is_null()) {
        (true, true) => None,
        (false, true) => Some(spread(cover.add(i))),
        (true, false) => Some(spread(mask.add(i))),
        _ => Some(scale4(spread(cover.add(i)), spread(mask.add(i)))),
    };
    if let Some(v) = v {
        q = scale4(q, v);
    }
    let rest = _mm_xor_si128(alphas(q), _mm_set1_epi8(-1));
    _mm_add_epi32(q, scale4(d, rest))
}

/// Full groups of four. What takes part is known outside of the loop. Most groups
/// of real pictures are opaque or empty, and then the one below or above stays.
#[inline(always)]
unsafe fn groups<const SOURCE: bool, const FADED: bool, const COVER: bool, const MASK: bool>(d: *mut u32, n: usize, o: &Over) {
    let (source, cover, mask) = (o.source, o.cover, o.mask);
    let (solid, faded) = (_mm_set1_epi32(o.solid as i32), _mm_set1_epi8(o.alpha as i8));
    let (none, full) = (_mm_setzero_si128(), _mm_set1_epi8(-1));
    let four = |p: *const u8| (p as *const u32).read_unaligned();
    let mut i = 0;
    while i + 4 <= n {
        let at = d.add(i).cast();
        let k = i;
        i += 4;
        if COVER && four(cover.add(k)) == 0 || MASK && four(mask.add(k)) == 0 {
            continue;
        }
        let mut q = if SOURCE { _mm_loadu_si128(source.add(k).cast()) } else { solid };
        if FADED {
            q = scale4(q, faded);
        }
        if COVER && MASK {
            q = scale4(q, scale4(spread(cover.add(k)), spread(mask.add(k))));
        } else if COVER {
            q = scale4(q, spread(cover.add(k)));
        } else if MASK {
            q = scale4(q, spread(mask.add(k)));
        }
        let rest = _mm_xor_si128(alphas(q), full);
        if _mm_movemask_epi8(_mm_cmpeq_epi8(rest, none)) == 0xFFFF {
            _mm_storeu_si128(at, q);
        } else if _mm_movemask_epi8(_mm_cmpeq_epi8(q, none)) != 0xFFFF {
            _mm_storeu_si128(at, _mm_add_epi32(q, scale4(_mm_loadu_si128(at), rest)));
        }
    }
}

/// Paints a row over `n` pixels at `d`.
pub unsafe extern "C" fn mxe_pixels_over(d: *mut u32, n: usize, o: *const Over) {
    let o = &*o;
    let (cover, mask) = (!o.cover.is_null(), !o.mask.is_null());
    match (!o.source.is_null(), o.alpha < 255, cover, mask) {
        (false, _, false, false) if o.solid >> 24 == 255 => return std::slice::from_raw_parts_mut(d, n).fill(o.solid),
        (false, _, false, false) => {
            let (solid, rest) = (_mm_set1_epi32(o.solid as i32), _mm_set1_epi8(!(o.solid >> 24) as i8));
            for i in (0..n & !3).step_by(4) {
                let at = d.add(i).cast();
                _mm_storeu_si128(at, _mm_add_epi32(solid, scale4(_mm_loadu_si128(at), rest)));
            }
        }
        (false, _, true, false) => groups::<false, false, true, false>(d, n, o),
        (false, _, false, true) => groups::<false, false, false, true>(d, n, o),
        (false, _, true, true) => groups::<false, false, true, true>(d, n, o),
        (true, false, false, false) => groups::<true, false, false, false>(d, n, o),
        (true, false, true, false) => groups::<true, false, true, false>(d, n, o),
        (true, false, false, true) => groups::<true, false, false, true>(d, n, o),
        (true, false, true, true) => groups::<true, false, true, true>(d, n, o),
        (true, true, false, false) => groups::<true, true, false, false>(d, n, o),
        (true, true, true, false) => groups::<true, true, true, false>(d, n, o),
        (true, true, false, true) => groups::<true, true, false, true>(d, n, o),
        (true, true, true, true) => groups::<true, true, true, true>(d, n, o),
    }
    let i = n & !3;
    let left = n - i;
    if left > 0 {
        // The last ones go through a full group.
        let (mut under, mut from, mut cover, mut mask) = ([0u32; 4], [0u32; 4], [0u8; 4], [0u8; 4]);
        std::ptr::copy_nonoverlapping(d.add(i), under.as_mut_ptr(), left);
        let take = |p: *const u8, to: &mut [u8; 4]| {
            if p.is_null() {
                return p;
            }
            std::ptr::copy_nonoverlapping(p.add(i), to.as_mut_ptr(), left);
            to.as_ptr()
        };
        let (c, m) = (take(o.cover, &mut cover), take(o.mask, &mut mask));
        let s = if o.source.is_null() {
            o.source
        } else {
            std::ptr::copy_nonoverlapping(o.source.add(i), from.as_mut_ptr(), left);
            from.as_ptr()
        };
        let r = over4(o, 0, _mm_loadu_si128(under.as_ptr().cast()), s, c, m);
        _mm_storeu_si128(under.as_mut_ptr().cast(), r);
        std::ptr::copy_nonoverlapping(under.as_ptr(), d.add(i), left);
    }
}

#[repr(C)]
pub struct Block {
    cover: *const u8,
    mask: *const u8,
    cover_row: usize,
    mask_row: usize,
    solid: u32,
}

/// Paints a colour over `h` rows of `w` pixels, for letters. The rows of `d` lie `row` pixels apart.
pub unsafe extern "C" fn mxe_pixels_block(d: *mut u32, row: usize, w: usize, h: usize, b: *const Block) {
    let b = &*b;
    for y in 0..h {
        let mask = if b.mask.is_null() { b.mask } else { b.mask.add(y * b.mask_row) };
        let o = Over { source: std::ptr::null(), cover: b.cover.add(y * b.cover_row), mask, solid: b.solid, alpha: 255 };
        if mask.is_null() {
            groups::<false, false, true, false>(d.add(y * row), w, &o);
        } else {
            groups::<false, false, true, true>(d.add(y * row), w, &o);
        }
        for i in w & !3..w {
            let v = *o.cover.add(i) as u32;
            let v = if mask.is_null() { v } else { scaled_byte(v, *mask.add(i) as u32) };
            if v != 0 {
                let p = d.add(y * row + i);
                let q = scaled_pixel(b.solid, v);
                *p = q.wrapping_add(scaled_pixel(*p, 255 - (q >> 24)));
            }
        }
    }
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

/// A smooth row of a picture that is not turned. All pixels lie between the same two
/// rows, and those are mixed first; the sums are exact, so the order does not matter.
unsafe fn stretched(s: &Image, n: usize, o: *mut u32) {
    let v = s.y - 0.5;
    let b = floor(v);
    let fy = ((v - b as f64) * 256.0) as i32;
    let (upper, lower, w) = (s.row(b), s.row(b.wrapping_add(1)), s.width);
    let (z, up, down) = (_mm_setzero_si128(), _mm_set1_epi16(256 - fy as i16), _mm_set1_epi16(fy as i16));
    // The sums need 17 bits with a sign, so they are moved by half their range.
    let (half, back) = (_mm_set1_epi16(i16::MIN), _mm_set1_epi32(32768 * 256 + 32768));
    let one = |i: usize| {
        let u = s.x + s.dx * i as f64 - 0.5;
        let a = floor(u);
        let fx = ((u - a as f64) * 256.0) as i32;
        let (t, l) = if a >= 0 && a < w - 1 {
            (_mm_loadl_epi64(upper.add(a as usize).cast()), _mm_loadl_epi64(lower.add(a as usize).cast()))
        } else {
            let (l, r) = (s.place(a, w), s.place(a.wrapping_add(1), w));
            let two = |row: *const u32| _mm_unpacklo_epi32(_mm_cvtsi32_si128(*row.add(l) as i32), _mm_cvtsi32_si128(*row.add(r) as i32));
            (two(upper), two(lower))
        };
        let mixed = _mm_add_epi16(_mm_mullo_epi16(_mm_unpacklo_epi8(t, z), up), _mm_mullo_epi16(_mm_unpacklo_epi8(l, z), down));
        let mixed = _mm_xor_si128(mixed, half);
        let sum = _mm_madd_epi16(_mm_unpacklo_epi16(mixed, _mm_unpackhi_epi64(mixed, mixed)), _mm_set1_epi32(fx << 16 | (256 - fx)));
        _mm_srli_epi32(_mm_add_epi32(sum, back), 16)
    };
    let mut i = 0;
    while i + 4 <= n {
        let (p, q) = (_mm_packs_epi32(one(i), one(i + 1)), _mm_packs_epi32(one(i + 2), one(i + 3)));
        _mm_storeu_si128(o.add(i).cast(), _mm_packus_epi16(p, q));
        i += 4;
    }
    for i in i..n {
        let p = _mm_packs_epi32(one(i), z);
        *o.add(i) = _mm_cvtsi128_si32(_mm_packus_epi16(p, z)) as u32;
    }
}

/// Reads a row of a picture that may be turned and stretched.
pub unsafe extern "C" fn mxe_pixels_image(s: *const Image, n: usize, o: *mut u32) {
    let s = &*s;
    let (w, half) = (s.width, |v: f64| (v - v.floor() - 0.5).abs() < 1e-4);
    if s.dx == 1.0 && s.dy == 0.0 && half(s.x) && half(s.y) {
        let (u, row) = (floor(s.x), s.row(floor(s.y)));
        if u >= 0 && u as usize + n <= w as usize {
            std::ptr::copy_nonoverlapping(row.add(u as usize), o, n);
        } else {
            (0..n).for_each(|i| *o.add(i) = *row.add(s.place(u.wrapping_add(i as i32), w)));
        }
        return;
    }
    if s.smooth == 0 {
        for i in 0..n {
            let k = i as f64;
            *o.add(i) = *s.row(floor(s.y + s.dy * k)).add(s.place(floor(s.x + s.dx * k), w));
        }
        return;
    }
    if s.dy == 0.0 {
        return stretched(s, n, o);
    }
    let z = _mm_setzero_si128();
    let middle = _mm_set1_epi32(32768);
    let mut last = i32::MIN;
    let (mut upper, mut lower) = (s.pixels, s.pixels);
    for i in 0..n {
        let k = i as f64;
        let (u, v) = (s.x + s.dx * k - 0.5, s.y + s.dy * k - 0.5);
        let (a, b) = (floor(u), floor(v));
        let (fx, fy) = (((u - a as f64) * 256.0) as i32, ((v - b as f64) * 256.0) as i32);
        if b != last || i == 0 {
            (upper, lower, last) = (s.row(b), s.row(b.wrapping_add(1)), b);
        }
        let (l, r) = (s.place(a, w), s.place(a.wrapping_add(1), w));
        // Along the row first, then between the two rows. The sums need 17 bits
        // with a sign, so they are moved by half their range.
        let pair = |row: *const u32| {
            let p = _mm_unpacklo_epi8(_mm_cvtsi32_si128(*row.add(l) as i32), _mm_cvtsi32_si128(*row.add(r) as i32));
            _mm_sub_epi32(_mm_madd_epi16(_mm_unpacklo_epi8(p, z), _mm_set1_epi32(fx << 16 | (256 - fx))), middle)
        };
        let both = _mm_packs_epi32(pair(upper), pair(lower));
        let both = _mm_unpacklo_epi16(both, _mm_unpackhi_epi64(both, both));
        let sum = _mm_madd_epi16(both, _mm_set1_epi32(fy << 16 | (256 - fy)));
        let sum = _mm_srli_epi32(_mm_add_epi32(sum, _mm_set1_epi32(32768 * 256 + 32768)), 16);
        let sum = _mm_packs_epi32(sum, z);
        *o.add(i) = _mm_cvtsi128_si32(_mm_packus_epi16(sum, z)) as u32;
    }
}

/// Writes `n` pixels, each the rounded mean of `across` pixels of the row `a` and of
/// as many of `b`, if there is one. The last pixel of a row of `w` stands for those
/// that are missing.
pub unsafe extern "C" fn mxe_pixels_halve(a: *const u32, b: *const u32, w: usize, across: u32, o: *mut u32, n: usize) {
    let (two, below) = (across == 2, !b.is_null());
    let bits = two as i32 + below as i32;
    let step = if two { 2 } else { 1 };
    let (z, round, bits) = (_mm_setzero_si128(), _mm_set1_epi16((1 << bits) >> 1), _mm_cvtsi32_si128(bits));
    // The sum of the bytes of two pixels next to each other, or of the two rows alone.
    let wide = |p: *const u32| {
        let v = _mm_loadu_si128(p.cast());
        let (l, h) = (_mm_unpacklo_epi8(v, z), _mm_unpackhi_epi8(v, z));
        if two { _mm_add_epi16(_mm_unpacklo_epi64(l, h), _mm_unpackhi_epi64(l, h)) } else { l }
    };
    let mut i = 0;
    while i + 2 <= n && i * step + 4 <= w {
        let mut sum = wide(a.add(i * step));
        if below {
            sum = _mm_add_epi16(sum, wide(b.add(i * step)));
        }
        let mean = _mm_srl_epi16(_mm_add_epi16(sum, round), bits);
        _mm_storel_epi64(o.add(i).cast(), _mm_packus_epi16(mean, z));
        i += 2;
    }
    for i in i..n {
        let mut sum = _mm_setzero_si128();
        for row in [a, b] {
            for k in 0..step {
                if !row.is_null() {
                    let p = *row.add((i * step + k).min(w - 1));
                    sum = _mm_add_epi16(sum, _mm_unpacklo_epi8(_mm_cvtsi32_si128(p as i32), z));
                }
            }
        }
        let mean = _mm_srl_epi16(_mm_add_epi16(sum, round), bits);
        *o.add(i) = _mm_cvtsi128_si32(_mm_packus_epi16(mean, z)) as u32;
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
        *ramp.add((_mm_cvtsd_si32(_mm_set_sd(v)) as usize).min(RAMP - 1))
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

/// Whether `n` pixels of `p`, with the bits of `extra` set, are those of `shown`.
pub unsafe extern "C" fn mxe_pixels_same(shown: *const u32, p: *const u32, n: usize, extra: u32) -> bool {
    let bits = _mm_set1_epi32(extra as i32);
    let differ = |i: usize| _mm_xor_si128(_mm_loadu_si128(shown.add(i) as _), _mm_or_si128(_mm_loadu_si128(p.add(i) as _), bits));
    for i in (0..n & !7).step_by(8) {
        let zero = _mm_cmpeq_epi8(_mm_or_si128(differ(i), differ(i + 4)), _mm_setzero_si128());
        if _mm_movemask_epi8(zero) != 0xFFFF {
            return false;
        }
    }
    (n & !7..n).all(|i| *shown.add(i) == *p.add(i) | extra)
}

/// The same written out for one number at a time. `rustc --test` runs this file alone.
#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u64);
    impl Random {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as u32
        }
        fn pixel(&mut self) -> u32 {
            let v = self.next();
            let a = [0, 255, self.next() & 255][self.next() as usize % 3];
            scaled(v | 0xFF00_0000, a)
        }
        fn byte(&mut self) -> u8 {
            [0, 255, self.next() as u8][self.next() as usize % 3]
        }
    }
    fn part(c: u32, a: u32) -> u32 {
        (c as f64 * a as f64 / 255.0).round() as u32
    }
    fn scaled(p: u32, a: u32) -> u32 {
        (0..4).fold(0, |r, i| r | part(p >> (8 * i) & 255, a) << (8 * i))
    }

    #[test]
    fn over() {
        let mut r = Random(1);
        for round in 0..20000 {
            let n = r.next() as usize % 23;
            let (s, d): (Vec<u32>, Vec<u32>) = (0..n).map(|_| (r.pixel(), r.pixel())).unzip();
            let (c, m): (Vec<u8>, Vec<u8>) = (0..n).map(|_| (r.byte(), r.byte())).unzip();
            let (solid, alpha) = (r.pixel(), r.byte() as u32);
            let o = Over {
                source: if round & 1 == 0 { s.as_ptr() } else { std::ptr::null() },
                cover: if round & 2 == 0 { c.as_ptr() } else { std::ptr::null() },
                mask: if round & 4 == 0 { m.as_ptr() } else { std::ptr::null() },
                solid,
                alpha,
            };
            let mut got = d.clone();
            unsafe { mxe_pixels_over(got.as_mut_ptr(), n, &o) };
            for i in 0..n {
                let mut q = if round & 1 == 0 { scaled(s[i], alpha) } else { solid };
                let v = if round & 2 == 0 { c[i] as u32 } else { 255 };
                q = scaled(q, if round & 4 == 0 { part(v, m[i] as u32) } else { v });
                assert_eq!(got[i], q.wrapping_add(scaled(d[i], 255 - (q >> 24))), "round {round} at {i}");
            }
        }
    }

    #[test]
    fn image() {
        let mut r = Random(2);
        for round in 0..20000 {
            let (w, h, n) = (1 + (r.next() % 9) as i32, 1 + (r.next() % 9) as i32, r.next() as usize % 20);
            let px: Vec<u32> = (0..w * h).map(|_| r.pixel()).collect();
            let mut f = |k: f64| (r.next() as f64 / u32::MAX as f64 - 0.5) * k;
            let mut s = Image { pixels: px.as_ptr(), width: w, height: h, tiled: round & 1, smooth: round >> 1 & 1, x: f(30.0), y: f(30.0), dx: f(4.0), dy: f(4.0) };
            if round & 4 != 0 {
                s.dy = 0.0;
            }
            if round & 8 != 0 {
                (s.x, s.y, s.dx, s.dy) = (s.x.floor() + 0.5, s.y.floor() + 0.5, 1.0, 0.0);
            }
            let fetch = |x: i32, y: i32| {
                let at = |v: i32, n: i32| if round & 1 != 0 { v.rem_euclid(n) } else { v.clamp(0, n - 1) };
                px[(at(y, h) * w + at(x, w)) as usize]
            };
            let mut got = vec![0; n];
            unsafe { mxe_pixels_image(&s, n, got.as_mut_ptr()) };
            for i in 0..n {
                let (x, y) = (s.x + s.dx * i as f64, s.y + s.dy * i as f64);
                let want = if s.smooth == 0 {
                    fetch(x.floor() as i32, y.floor() as i32)
                } else {
                    let (u, v) = (x - 0.5, y - 0.5);
                    let (a, b) = (u.floor() as i32, v.floor() as i32);
                    let (fx, fy) = (((u - u.floor()) * 256.0) as u32, ((v - v.floor()) * 256.0) as u32);
                    (0..4).fold(0, |p, k| {
                        let c = |x, y| fetch(x, y) >> (8 * k) & 255;
                        let t = c(a, b) * (256 - fx) + c(a + 1, b) * fx;
                        let l = c(a, b + 1) * (256 - fx) + c(a + 1, b + 1) * fx;
                        p | (t * (256 - fy) + l * fy + 32768) >> 16 << (8 * k)
                    })
                };
                assert_eq!(got[i], want, "round {round} at {i}");
            }
        }
    }

    #[test]
    fn block() {
        let mut r = Random(6);
        for round in 0..5000 {
            let (w, h) = (r.next() as usize % 14, r.next() as usize % 9);
            let (row, cover_row, mask_row) = (w + r.next() as usize % 3, w + r.next() as usize % 3, w + r.next() as usize % 3);
            let d: Vec<u32> = (0..row * h).map(|_| r.pixel()).collect();
            let c: Vec<u8> = (0..cover_row * h).map(|_| r.byte()).collect();
            let m: Vec<u8> = (0..mask_row * h).map(|_| r.byte()).collect();
            let b = Block { cover: c.as_ptr(), mask: if round & 1 == 0 { m.as_ptr() } else { std::ptr::null() }, cover_row, mask_row, solid: r.pixel() };
            let mut got = d.clone();
            unsafe { mxe_pixels_block(got.as_mut_ptr(), row, w, h, &b) };
            for y in 0..h {
                for x in 0..row {
                    let v = if x >= w { 0 } else { part(c[y * cover_row + x] as u32, if round & 1 == 0 { m[y * mask_row + x] as u32 } else { 255 }) };
                    let q = scaled(b.solid, v);
                    assert_eq!(got[y * row + x], q.wrapping_add(scaled(d[y * row + x], 255 - (q >> 24))), "round {round} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn ramp() {
        let mut r = Random(7);
        let colours: Vec<u32> = (0..RAMP).map(|_| r.pixel()).collect();
        for round in 0..5000 {
            let n = r.next() as usize % 40;
            let mut f = |k: f64| (r.next() as f64 / u32::MAX as f64 - 0.5) * k;
            let (t, step, ends) = (f(4.0), if round & 1 == 0 { 0.0 } else { f(0.2) }, round >> 1 & 3);
            let mut got = vec![1; n];
            unsafe { mxe_pixels_ramp(got.as_mut_ptr(), n, colours.as_ptr(), t, step, ends) };
            for (i, got) in got.iter().enumerate() {
                let t = t + step * i as f64;
                let out = t < 0.0 && ends & 1 == 0 || t > 1.0 && ends & 2 == 0;
                assert_eq!(*got, if out { 0 } else { colours[(t.clamp(0.0, 1.0) * 1023.0).round_ties_even() as usize] });
            }
        }
    }

    #[test]
    fn blur() {
        let mut random = Random(8);
        for _ in 0..600 {
            let (w, h, r) = (1 + random.next() as usize % 25, 1 + random.next() as usize % 25, 1 + random.next() as usize % 9);
            let px: Vec<u32> = (0..w * h).map(|_| (random.byte() as u32) << 24).collect();
            let mut want: Vec<u32> = px.iter().map(|p| p >> 24 << 8).collect();
            let k = 2 * r as u32 + 1;
            for (count, len, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
                for line in 0..count {
                    for _ in 0..3 {
                        let v: Vec<u32> = (0..len).map(|i| want[line * next + i * step]).collect();
                        for i in 0..len {
                            want[line * next + i * step] = (v[i.saturating_sub(r)..(i + r + 1).min(len)].iter().sum::<u32>() + k / 2) / k;
                        }
                    }
                }
            }
            let mut got = px.clone();
            unsafe { mxe_pixels_blur(got.as_mut_ptr(), w, h, r) };
            assert!(got.iter().zip(&want).all(|(g, w)| *g == ((w + 128) >> 8).min(255) << 24), "{w}x{h} by {r}");
        }
    }

    #[test]
    fn halve() {
        let mut r = Random(5);
        for round in 0..20000 {
            let (w, across, below) = (1 + r.next() as usize % 21, 1 + round % 2, round >> 1 & 1);
            let n = w.div_ceil(across);
            let px: Vec<u32> = (0..2 * w).map(|_| r.next() << 16 ^ r.next()).collect();
            let mut got = vec![0; n];
            unsafe { mxe_pixels_halve(px.as_ptr(), if below == 1 { px[w..].as_ptr() } else { std::ptr::null() }, w, across as u32, got.as_mut_ptr(), n) };
            for (i, got) in got.iter().enumerate() {
                let count = (across * (1 + below)) as u32;
                let want = (0..4).fold(0, |p, k| {
                    let all: u32 = (0..=below).flat_map(|y| (0..across).map(move |x| (y, x))).map(|(y, x)| px[y * w + (i * across + x).min(w - 1)] >> (8 * k) & 255).sum();
                    p | (all + count / 2) / count << (8 * k)
                });
                assert_eq!(*got, want, "round {round} at {i}");
            }
        }
    }

    #[test]
    fn same() {
        let mut r = Random(4);
        for n in 0..40 {
            for extra in [0, 0xFF00_0000] {
                let p: Vec<u32> = (0..n).map(|_| r.next()).collect();
                let shown: Vec<u32> = p.iter().map(|v| v | extra).collect();
                let same = |s: &[u32]| unsafe { mxe_pixels_same(s.as_ptr(), p.as_ptr(), n, extra) };
                assert!(same(&shown));
                for i in 0..n {
                    let mut other = shown.clone();
                    other[i] ^= 1 << (r.next() % 32);
                    assert!(!same(&other), "{n} pixels, at {i}");
                }
                let mut row = vec![0; n];
                unsafe { mxe_pixels_read(row.as_mut_ptr(), p.as_ptr(), n, SWAPPED | ALPHA_FIRST) };
                assert!(row.iter().zip(&p).all(|(a, b)| *a == b | 0xFF00_0000));
            }
        }
    }

    #[test]
    fn read() {
        let mut r = Random(3);
        for kind in 0..16 {
            for _ in 0..500 {
                let v = r.next();
                let b = if kind & SWAPPED != 0 { v.to_be_bytes() } else { v.to_le_bytes() }.map(u32::from);
                let first = (kind & ALPHA_FIRST != 0) as usize;
                let a = if kind & HAS_ALPHA == 0 { 255 } else { b[if first == 1 { 0 } else { 3 }] };
                let want = (0..3).fold(a << 24, |p, i| {
                    let c = b[first + i];
                    p | if kind & MULTIPLIED != 0 { c.min(a) } else { part(c, a) } << (16 - 8 * i)
                });
                let mut got = 0;
                unsafe { mxe_pixels_read(&mut got, &v, 1, kind) };
                assert_eq!(got, want, "kind {kind}");
            }
        }
    }
}
