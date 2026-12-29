//! Small arithmetic without a system library: vectors, matrices (column by
//! column, as OpenGL wants them) and random numbers that never change.

pub type V3 = [f32; 3];
pub type M4 = [f32; 16];

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = 2.0 * PI;

/// The processor knows this one, and it is exact everywhere.
#[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
pub fn sqrt(x: f32) -> f32 {
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
    // SAFETY: only compiled where the processor has these instructions.
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x.max(0.0)))) }
}
#[cfg(not(all(target_arch = "x86_64", target_feature = "sse")))]
pub fn sqrt(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    // A first guess from the exponent, then three steps of Newton.
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1FBD_1DF5);
    for _ in 0..3 {
        y = 0.5 * (y + x / y);
    }
    y
}

pub fn floor(x: f32) -> f32 {
    let t = x as i32 as f32;
    if t > x { t - 1.0 } else { t }
}

pub fn fract(x: f32) -> f32 {
    x - floor(x)
}

pub fn sin(x: f32) -> f32 {
    // Into -PI..PI, then a parabola with a correction. Error below 0.001.
    let x = x - TAU * floor(x / TAU + 0.5);
    let abs = |v: f32| if v < 0.0 { -v } else { v };
    let y = 4.0 / PI * x - 4.0 / (PI * PI) * x * abs(x);
    0.225 * (y * abs(y) - y) + y
}

pub fn cos(x: f32) -> f32 {
    sin(x + PI / 2.0)
}

/// Angle of a direction, good enough to turn a vehicle.
pub fn atan2(y: f32, x: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let (ax, ay) = (x.abs(), y.abs());
    let a = ax.min(ay) / ax.max(ay);
    let s = a * a;
    let r = ((-0.046_496_47 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    let r = if ay > ax { PI / 2.0 - r } else { r };
    let r = if x < 0.0 { PI - r } else { r };
    if y < 0.0 { -r } else { r }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn mix3(a: V3, b: V3, t: f32) -> V3 {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}
pub fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: V3) -> f32 {
    sqrt(dot(a, a))
}
pub fn normalize(a: V3) -> V3 {
    let l = length(a);
    if l > 1e-6 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

pub const ONE: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}
pub fn moved(p: V3) -> M4 {
    let mut m = ONE;
    m[12..15].copy_from_slice(&p);
    m
}
pub fn sized(s: V3) -> M4 {
    let mut m = ONE;
    (m[0], m[5], m[10]) = (s[0], s[1], s[2]);
    m
}
/// Turned around the axis 0 = x, 1 = y or 2 = z.
pub fn turned(axis: usize, angle: f32) -> M4 {
    let (s, c) = (sin(angle), cos(angle));
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = ONE;
    m[a * 4 + a] = c;
    m[a * 4 + b] = s;
    m[b * 4 + a] = -s;
    m[b * 4 + b] = c;
    m
}
pub fn point(m: &M4, p: V3) -> V3 {
    core::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}
pub fn direction(m: &M4, p: V3) -> V3 {
    core::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2])
}
pub fn look(eye: V3, at: V3) -> M4 {
    let f = normalize(sub(at, eye));
    let s = normalize(cross(f, [0.0, 1.0, 0.0]));
    let u = cross(s, f);
    [s[0], u[0], -f[0], 0.0, s[1], u[1], -f[1], 0.0, s[2], u[2], -f[2], 0.0, -dot(s, eye), -dot(u, eye), dot(f, eye), 1.0]
}
pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = cos(fov / 2.0) / sin(fov / 2.0);
    let n = 1.0 / (near - far);
    [f / aspect, 0., 0., 0., 0., f, 0., 0., 0., 0., (far + near) * n, -1., 0., 0., 2.0 * far * near * n, 0.]
}

/// A well mixed number for any number.
pub fn hash(x: u32) -> u32 {
    let x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    let x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}
pub fn hash2(x: i32, y: i32, seed: u32) -> u32 {
    hash((x as u32).wrapping_mul(0x9E37_79B1) ^ hash((y as u32).wrapping_mul(0x85EB_CA77) ^ seed))
}
/// 0 to 1.
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}
/// Smooth random surface between 0 and 1.
pub fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (fx, fy) = (floor(x), floor(y));
    let (ix, iy) = (fx as i32, fy as i32);
    let (tx, ty) = (smooth(0.0, 1.0, x - fx), smooth(0.0, 1.0, y - fy));
    let at = |a, b| unit(hash2(ix + a, iy + b, seed));
    mix(mix(at(0, 0), at(1, 0), tx), mix(at(0, 1), at(1, 1), tx), ty)
}
