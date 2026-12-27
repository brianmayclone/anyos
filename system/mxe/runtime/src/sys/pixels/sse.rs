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
