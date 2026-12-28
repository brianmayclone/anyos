//! Small vector arithmetic for the rules of the game. It needs no library
//! of the system, so the rules also run in tests on the host.

pub type V3 = [f32; 3];

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
pub fn scale(a: V3, k: f32) -> V3 {
    a.map(|v| v * k)
}
#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn sqrt(x: f32) -> f32 {
    use core::arch::aarch64::{vdup_n_f32, vget_lane_f32, vsqrt_f32};
    // NEON belongs to every 64-bit ARM processor this runs on.
    unsafe { vget_lane_f32::<0>(vsqrt_f32(vdup_n_f32(x.max(0.0)))) }
}
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn sqrt(x: f32) -> f32 {
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
    // SSE belongs to every x86-64 processor.
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x.max(0.0)))) }
}
#[cfg(target_arch = "wasm32")]
#[inline]
pub fn sqrt(x: f32) -> f32 {
    use core::arch::wasm32::{f32x4_extract_lane, f32x4_splat, f32x4_sqrt};
    // The version for browsers is built with SIMD.
    f32x4_extract_lane::<0>(f32x4_sqrt(f32x4_splat(x.max(0.0))))
}
#[inline]
pub fn length(a: V3) -> f32 {
    sqrt(dot(a, a))
}
#[inline]
pub fn normalize(a: V3) -> V3 {
    let len = length(a);
    if len > 1e-6 { scale(a, 1.0 / len) } else { [0.0, 1.0, 0.0] }
}
#[inline]
pub fn floor(x: f32) -> i32 {
    let i = x as i32;
    if i as f32 > x { i - 1 } else { i }
}
#[inline]
pub fn cell(p: V3) -> [i32; 3] {
    p.map(floor)
}

/// Angle of a direction, a few thousandths exact.
#[inline]
pub fn atan2(y: f32, x: f32) -> f32 {
    let (a, b) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    if a == 0.0 {
        return 0.0;
    }
    let t = b / a;
    let mut r = t * (0.7854 + 0.273 * (1.0 - t));
    if y.abs() > x.abs() {
        r = 1.5708 - r;
    }
    if x < 0.0 {
        r = 3.14159 - r;
    }
    if y < 0.0 { -r } else { r }
}

/// Sine and cosine of any angle, good to five digits.
#[inline]
pub fn sin_cos(angle: f32) -> (f32, f32) {
    const HALF: f32 = core::f32::consts::FRAC_PI_2;
    let quarter = floor(angle.clamp(-1.0e6, 1.0e6) / HALF + 0.5);
    let x = angle.clamp(-1.0e6, 1.0e6) - quarter as f32 * HALF;
    let q = x * x;
    let s = x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0)));
    let c = 1.0 - q / 2.0 * (1.0 - q / 12.0 * (1.0 - q / 30.0 * (1.0 - q / 56.0)));
    match quarter & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// A rotation, kept as the images of the three axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn(pub [V3; 3]);

impl Turn {
    pub const NONE: Turn = Turn([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    /// Around the vertical axis, so that -z looks to `ahead`.
    #[inline]
    pub fn facing(ahead: V3) -> Turn {
        let back = normalize([-ahead[0], 0.0, -ahead[2]]);
        let back = if back[1] != 0.0 { [0.0, 0.0, 1.0] } else { back };
        Turn([[back[2], 0.0, -back[0]], [0.0, 1.0, 0.0], back])
    }

    #[inline]
    pub fn apply(&self, v: V3) -> V3 {
        let [x, y, z] = self.0;
        add(add(scale(x, v[0]), scale(y, v[1])), scale(z, v[2]))
    }

    /// Turn on by a small angle, given as axis times radians.
    #[inline]
    pub fn spin(&mut self, by: V3) {
        let [x, y, _] = self.0.map(|axis| add(axis, cross(by, axis)));
        let x = normalize(x);
        let z = normalize(cross(x, y));
        self.0 = [x, cross(z, x), z];
    }
}

/// Repeatable random numbers.
#[derive(Clone)]
pub struct Random(pub u32);

impl Random {
    #[inline]
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = self.0 ^ (self.0 >> 15);
        x.wrapping_mul(0x2C1B3C6D) >> 4
    }
    /// From zero up to one.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next() & 0xFFFF) as f32 / 65536.0
    }
    /// From -k to k.
    #[inline]
    pub fn around(&mut self, k: f32) -> f32 {
        (self.unit() * 2.0 - 1.0) * k
    }
    #[inline]
    pub fn vector(&mut self, k: f32) -> V3 {
        [self.around(k), self.around(k), self.around(k)]
    }
}
