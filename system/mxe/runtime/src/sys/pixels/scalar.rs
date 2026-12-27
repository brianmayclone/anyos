//! Scalar equivalents of the SSE paths, using the same fixed-point rounding.
use super::{floor, scaled_byte, scaled_pixel, Block, Image, Over};

pub unsafe extern "C" fn mxe_pixels_over(d: *mut u32, n: usize, o: *const Over) {
    let o = &*o;
    for i in 0..n {
        let mut coverage = if o.cover.is_null() { 255 } else { *o.cover.add(i) as u32 };
        if !o.mask.is_null() {
            coverage = scaled_byte(coverage, *o.mask.add(i) as u32);
        }
        if coverage == 0 {
            continue;
        }
        let source = if o.source.is_null() {
            o.solid
        } else {
            let p = o.source.add(i).read_unaligned();
            if o.alpha < 255 { scaled_pixel(p, o.alpha) } else { p }
        };
        let q = if coverage < 255 { scaled_pixel(source, coverage) } else { source };
        let at = d.add(i);
        let rest = 255 - (q >> 24);
        let result = if rest == 0 { q } else { q.wrapping_add(scaled_pixel(at.read_unaligned(), rest)) };
        at.write_unaligned(result);
    }
}

pub unsafe extern "C" fn mxe_pixels_block(d: *mut u32, row: usize, w: usize, h: usize, b: *const Block) {
    let b = &*b;
    for y in 0..h {
        let o = Over {
            source: std::ptr::null(),
            cover: b.cover.add(y * b.cover_row),
            mask: if b.mask.is_null() { b.mask } else { b.mask.add(y * b.mask_row) },
            solid: b.solid,
            alpha: 255,
        };
        mxe_pixels_over(d.add(y * row), w, &o);
    }
}

/// Bilinear sampling uses eight fractional bits on each axis. Round only
/// after combining both rows, including for a horizontal stretch.
pub unsafe extern "C" fn mxe_pixels_image(s: *const Image, n: usize, o: *mut u32) {
    let s = &*s;
    let half = |v: f64| (v - v.floor() - 0.5).abs() < 1e-4;
    if s.dx == 1.0 && s.dy == 0.0 && half(s.x) && half(s.y) {
        let (u, row) = (floor(s.x), s.row(floor(s.y)));
        if u >= 0 && u as usize + n <= s.width as usize {
            std::ptr::copy_nonoverlapping(row.add(u as usize), o, n);
        } else {
            for i in 0..n {
                *o.add(i) = *row.add(s.place(u.wrapping_add(i as i32), s.width));
            }
        }
        return;
    }
    for i in 0..n {
        let x = s.x + s.dx * i as f64;
        let y = s.y + s.dy * i as f64;
        if s.smooth == 0 {
            *o.add(i) = *s.row(floor(y)).add(s.place(floor(x), s.width));
            continue;
        }
        let (u, v) = (x - 0.5, y - 0.5);
        let (a, b) = (floor(u), floor(v));
        let fx = ((u - a as f64) * 256.0) as u32;
        let fy = ((v - b as f64) * 256.0) as u32;
        let (l, r) = (s.place(a, s.width), s.place(a.wrapping_add(1), s.width));
        let (top, bottom) = (s.row(b), s.row(b.wrapping_add(1)));
        let (tl, tr, bl, br) = (*top.add(l), *top.add(r), *bottom.add(l), *bottom.add(r));
        let mut pixel = 0;
        for shift in [0, 8, 16, 24] {
            let byte = |p: u32| (p >> shift) & 255u32;
            let upper = byte(tl) * (256 - fx) + byte(tr) * fx;
            let lower = byte(bl) * (256 - fx) + byte(br) * fx;
            pixel |= ((upper * (256 - fy) + lower * fy + 32768) >> 16) << shift;
        }
        *o.add(i) = pixel;
    }
}

pub unsafe extern "C" fn mxe_pixels_halve(a: *const u32, b: *const u32, w: usize, across: u32, o: *mut u32, n: usize) {
    let step = if across == 2 { 2 } else { 1 };
    let bits = (step == 2) as u32 + (!b.is_null()) as u32;
    let round = (1 << bits) >> 1;
    for i in 0..n {
        let mut sums = [round; 4];
        for row in [a, b] {
            if row.is_null() {
                continue;
            }
            for k in 0..step {
                let p = *row.add((i * step + k).min(w - 1));
                for (sum, byte) in sums.iter_mut().zip(p.to_le_bytes()) {
                    *sum += byte as u32;
                }
            }
        }
        *o.add(i) = u32::from_le_bytes(sums.map(|sum| (sum >> bits) as u8));
    }
}

pub unsafe extern "C" fn mxe_pixels_same(shown: *const u32, p: *const u32, n: usize, extra: u32) -> bool {
    (0..n).all(|i| shown.add(i).read_unaligned() == p.add(i).read_unaligned() | extra)
}
