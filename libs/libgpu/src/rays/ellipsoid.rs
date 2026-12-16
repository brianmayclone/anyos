//! A transformed unit sphere shared by CPU ray queries and shaders.
//! For a model matrix with linear part A and translation c, the surface
//! satisfies (p-c)ᵀ Q (p-c) = 1 with Q = A⁻ᵀ A⁻¹.
use super::{dot, sqrt, Sphere};
use crate::cpu::cross;

#[derive(Clone, Copy, Debug)]
pub struct Ellipsoid {
    center: [f32; 3],
    metric: [f32; 16],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceHit {
    /// Position along the supplied (possibly unnormalized) direction.
    pub t: f32,
    /// Outward normal in the same space as the input ray.
    pub normal: [f32; 3],
}

impl Ellipsoid {
    /// Column-major, affine model matrix mapping the unit sphere to world
    /// space. Singular and non-finite transforms cannot define a surface.
    pub fn from_model(model: &[f32; 16]) -> Option<Self> {
        if !model.iter().all(|v| v.is_finite())
            || model[3] != 0.
            || model[7] != 0.
            || model[11] != 0.
            || model[15] != 1.
        {
            return None;
        }
        let axis = |i: usize| [model[i], model[i + 1], model[i + 2]];
        let (x, y, z) = (axis(0), axis(4), axis(8));
        let yz = cross(y, z);
        let det = dot(x, yz);
        if det == 0. || !det.is_finite() {
            return None;
        }
        let rows = [yz, cross(z, x), cross(x, y)].map(|row| row.map(|v| v / det));
        let mut metric = [0.; 16];
        for i in 0..3 {
            for j in i..3 {
                let v = rows[0][i] * rows[0][j] + rows[1][i] * rows[1][j] + rows[2][i] * rows[2][j];
                if !v.is_finite() || (i == j && v <= 0.) {
                    return None;
                }
                metric[4 * i + j] = v;
                metric[4 * j + i] = v;
            }
        }
        metric[15] = 1.;
        Some(Self {
            center: axis(12),
            metric,
        })
    }

    pub fn from_sphere(sphere: Sphere) -> Option<Self> {
        let r = sphere.radius;
        if r <= 0. {
            return None;
        }
        let [x, y, z] = sphere.center;
        Self::from_model(&[r, 0., 0., 0., 0., r, 0., 0., 0., 0., r, 0., x, y, z, 1.])
    }

    pub fn center(&self) -> [f32; 3] {
        self.center
    }

    /// The upper left 3×3 is Q. Transform vectors with w=0 in a shader.
    pub fn metric(&self) -> &[f32; 16] {
        &self.metric
    }

    fn transform(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.metric;
        [0, 4, 8].map(|i| dot([m[i], m[i + 1], m[i + 2]], v))
    }

    /// Nearest surface in [t_min, t_max), including exit hits from inside.
    pub fn intersect(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        t_min: f32,
        t_max: f32,
    ) -> Option<SurfaceHit> {
        let o = [0, 1, 2].map(|i| origin[i] - self.center[i]);
        let qo = self.transform(o);
        let qd = self.transform(direction);
        let a = dot(direction, qd);
        let b = dot(o, qd);
        let c = dot(o, qo) - 1.;
        let det = b * b - a * c;
        if a <= 0. || det < 0. || !det.is_finite() {
            return None;
        }
        let root = sqrt(det);
        let t = (-b - root) / a;
        let t = if t < t_min { (-b + root) / a } else { t };
        if !(t >= t_min && t < t_max && t.is_finite()) {
            return None;
        }
        let n = [0, 1, 2].map(|i| qo[i] + t * qd[i]);
        let len = sqrt(dot(n, n));
        if len <= 0. || !len.is_finite() {
            return None;
        }
        Some(SurfaceHit {
            t,
            normal: n.map(|v| v / len),
        })
    }
}
