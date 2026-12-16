//! CPU operations with explicit shapes and ranges. These do not imply
//! support for OpenCL, arbitrary compute shaders or hardware ray tracing.

/// Dense row-major C[m,n] = A[m,k] * B[k,n]. On failure C is unchanged.
pub fn matmul_f32(m: usize, k: usize, n: usize, a: &[f32], b: &[f32], c: &mut [f32]) -> bool {
    if m == 0
        || k == 0
        || n == 0
        || m.checked_mul(k) != Some(a.len())
        || k.checked_mul(n) != Some(b.len())
        || m.checked_mul(n) != Some(c.len())
    {
        return false;
    }
    for (row, dst) in a.chunks_exact(k).zip(c.chunks_exact_mut(n)) {
        dst.fill(0.);
        for (&scale, src) in row.iter().zip(b.chunks_exact(n)) {
            for (out, &x) in dst.iter_mut().zip(src) {
                *out += scale * x;
            }
        }
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub triangle: usize,
    /// Position along the supplied direction vector.
    pub t: f32,
    /// Barycentric weights for the second and third vertices.
    pub u: f32,
    pub v: f32,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Closest two-sided Möller–Trumbore intersection on the half-open ray
/// interval [t_min, t_max). Triangle vertices use the same space as the ray.
pub fn trace_triangles(
    origin: [f32; 3],
    direction: [f32; 3],
    triangles: &[[[f32; 3]; 3]],
    t_min: f32,
    mut t_max: f32,
) -> Option<Hit> {
    let mut result = None;
    for (triangle, &[a, b, c]) in triangles.iter().enumerate() {
        let ab = sub(b, a);
        let ac = sub(c, a);
        let p = cross(direction, ac);
        let det = dot(ab, p);
        if det == 0. || !det.is_finite() {
            continue;
        }
        let s = sub(origin, a);
        let u = dot(s, p) / det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = cross(s, ab);
        let v = dot(direction, q) / det;
        if !(0.0..=1.0 - u).contains(&v) {
            continue;
        }
        let t = dot(ac, q) / det;
        if t.is_finite() && t >= t_min && t < t_max {
            result = Some(Hit { triangle, t, u, v });
            t_max = t;
        }
    }
    result
}
