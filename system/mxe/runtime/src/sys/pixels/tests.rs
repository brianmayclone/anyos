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
