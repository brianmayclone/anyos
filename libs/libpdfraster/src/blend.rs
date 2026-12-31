//! How a colour comes onto the one below it.

/// `a * b / 255`, rounded.
pub fn times(a: u32, b: u32) -> u32 {
    let v = a * b + 128;
    (v + (v >> 8)) >> 8
}
pub fn pack(c: [u32; 3], alpha: u32) -> u32 {
    alpha << 24 | times(c[0], alpha) << 16 | times(c[1], alpha) << 8 | times(c[2], alpha)
}
fn split(p: u32) -> [u32; 4] {
    [p >> 16 & 255, p >> 8 & 255, p & 255, p >> 24]
}

/// Both pixels are multiplied by their alpha. `amount` counts for the upper one.
pub fn over(below: u32, above: u32, amount: u32, mode: u8) -> u32 {
    if mode == 0 && amount == 255 && above >> 24 == 255 {
        return above;
    }
    let (b, a) = (split(below), split(above).map(|v| times(v, amount)));
    if a[3] == 0 {
        return below;
    }
    let left = 255 - a[3];
    let mut out: [u32; 4] = core::array::from_fn(|i| (a[i] + times(b[i], left)).min(255));
    if mode != 0 && b[3] > 0 {
        let plain = |p: [u32; 4]| -> [i32; 3] { core::array::from_fn(|i| (p[i] * 255 / p[3]).min(255) as i32) };
        let mixed = mix(plain(b), plain(a), mode);
        for i in 0..3 {
            // Where both are, the mixed colour takes the place of the upper one.
            let both = times(times(mixed[i].clamp(0, 255) as u32, a[3]), b[3]);
            out[i] = (both + times(a[i], 255 - b[3]) + times(b[i], left)).min(255);
        }
    }
    out[3] << 24 | out[0] << 16 | out[1] << 8 | out[2]
}

/// The modes of PDF in their order; `b` is below and `s` above.
fn mix(b: [i32; 3], s: [i32; 3], mode: u8) -> [i32; 3] {
    if mode >= 12 {
        return match mode {
            12 => with_light(with_strength(s, strength(b)), light(b)),
            13 => with_light(with_strength(b, strength(s)), light(b)),
            14 => with_light(s, light(b)),
            _ => with_light(b, light(s)),
        };
    }
    core::array::from_fn(|i| {
        let (b, s) = (b[i], s[i]);
        let hard = |b: i32, s: i32| if s < 128 { 2 * b * s / 255 } else { 255 - 2 * (255 - b) * (255 - s) / 255 };
        match mode {
            1 => b * s / 255,
            2 => b + s - b * s / 255,
            3 => hard(s, b),
            4 => b.min(s),
            5 => b.max(s),
            6 => if b == 0 { 0 } else if s == 255 { 255 } else { (b * 255 / (255 - s)).min(255) },
            7 => if b == 255 { 255 } else if s == 0 { 0 } else { 255 - ((255 - b) * 255 / s).min(255) },
            8 => {
                let (b, s) = (b as f64 / 255., s as f64 / 255.);
                let soft = if b <= 0.25 { ((16. * b - 12.) * b + 4.) * b } else { libpdf::root(b) };
                let v = if s <= 0.5 { b - (1. - 2. * s) * b * (1. - b) } else { b + (2. * s - 1.) * (soft - b) };
                (v * 255. + 0.5) as i32
            }
            9 => hard(b, s),
            10 => (b - s).abs(),
            11 => b + s - 2 * b * s / 255,
            _ => s,
        }
    })
}
fn light(c: [i32; 3]) -> i32 {
    (c[0] * 30 + c[1] * 59 + c[2] * 11) / 100
}
fn strength(c: [i32; 3]) -> i32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn with_strength(c: [i32; 3], to: i32) -> [i32; 3] {
    let (low, have) = (c[0].min(c[1]).min(c[2]), strength(c));
    if have == 0 { [0; 3] } else { c.map(|v| (v - low) * to / have) }
}
fn with_light(c: [i32; 3], to: i32) -> [i32; 3] {
    let by = to - light(c);
    let c = c.map(|v| v + by);
    let (l, low, high) = (light(c), c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    let mut c = c;
    if low < 0 && l > low {
        c = c.map(|v| l + (v - l) * l / (l - low));
    }
    if high > 255 && high > l {
        c = c.map(|v| l + (v - l) * (255 - l) / (high - l));
    }
    c
}
