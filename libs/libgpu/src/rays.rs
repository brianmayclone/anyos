//! Analytic primary rays through a perspective camera. The GPU version is
//! a conventional fragment program. It uses no hardware RT extension.
use super::{cpu::dot, Adapter, DrvAttrib};

mod ellipsoid;
pub mod paths;
pub use ellipsoid::{Ellipsoid, SurfaceHit};

#[derive(Clone, Copy)]
pub struct Sphere {
    /// Camera at the origin looking along +Z with 90 degree vertical FOV.
    /// The sphere must be entirely in front of the camera.
    pub center: [f32; 3],
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Cpu,
    FragmentShader,
}

fn valid(s: Sphere, w: u32, h: u32, out: &[u32]) -> bool {
    valid_target(w, h, out)
        && s.center.iter().all(|x| x.is_finite())
        && s.radius > 0.
        && s.center[2] > s.radius
        && dot(s.center, s.center).is_finite()
}

#[inline]
fn sqrt(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
        _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x)))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        if x == 0. {
            return 0.;
        }
        let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1fc00000);
        for _ in 0..5 {
            y = (y + x / y) * 0.5;
        }
        y
    }
}

/// Encode the visible surface normal as RGB, transparent black on miss.
pub fn sphere_cpu(s: Sphere, w: u32, h: u32, out: &mut [u32]) -> bool {
    if !valid(s, w, h, out) {
        return false;
    }
    let c = dot(s.center, s.center) - s.radius * s.radius;
    let aspect = w as f32 / h as f32;
    for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
        let dy = 1. - (2 * y + 1) as f32 / h as f32;
        for (x, pixel) in row.iter_mut().enumerate() {
            let dx = ((2 * x + 1) as f32 / w as f32 - 1.) * aspect;
            let inv = 1. / sqrt(dx * dx + dy * dy + 1.);
            let d = [dx * inv, dy * inv, inv];
            let b = dot(d, s.center);
            let disc = b * b - c;
            if disc < 0. || b < 0. {
                *pixel = 0;
                continue;
            }
            let t = b - sqrt(disc);
            let mut rgb = 0;
            for k in 0..3 {
                let v = ((d[k] * t - s.center[k]) / s.radius * 0.5 + 0.5).clamp(0., 1.);
                rgb = (rgb << 8) | (v * 255. + 0.5) as u32;
            }
            *pixel = 0xff000000 | rgb;
        }
    }
    true
}

fn valid_target(w: u32, h: u32, out: &[u32]) -> bool {
    w > 0 && h > 0 && w.checked_mul(h) == u32::try_from(out.len()).ok() && out.len() <= 4096 * 2160
}

fn camera_constant(shape: &Ellipsoid) -> Option<f32> {
    let c = shape.center();
    let m = shape.metric();
    let qc = [0, 4, 8].map(|i| dot([m[i], m[i + 1], m[i + 2]], c));
    let offset = dot(c, qc) - 1.;
    (offset > 0. && offset.is_finite()).then_some(offset)
}

/// Reference rendering of a transformed sphere, with the camera outside the
/// surface. Each pixel stores the normal at the nearest visible intersection.
pub fn ellipsoid_cpu(shape: &Ellipsoid, w: u32, h: u32, out: &mut [u32]) -> bool {
    if !valid_target(w, h, out) || camera_constant(shape).is_none() {
        return false;
    }
    for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
        let dy = 1. - (2 * y + 1) as f32 / h as f32;
        for (x, pixel) in row.iter_mut().enumerate() {
            let dx = ((2 * x + 1) as f32 - w as f32) / h as f32;
            *pixel = shape
                .intersect([0.; 3], [dx, dy, 1.], 0., f32::INFINITY)
                .map_or(0, |hit| {
                    hit.normal.iter().fold(255u32, |rgb, &v| {
                        (rgb << 8) | (((v * 0.5 + 0.5).clamp(0., 1.)) * 255. + 0.5) as u32
                    })
                });
        }
    }
    true
}

// Pass clip-space XY to the fragment shader. No sphere geometry is
// tessellated. Each fragment solves the quadratic for its own ray.
const VS: &[u8] = b"VERT
DCL IN[0]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
0: MOV OUT[0], IN[0]
1: MOV OUT[1], IN[0]
2: END
";
// Use the original unnormalized camera ray D. TEMP[1].xyz holds QD,
// TEMP[2].xy the quadratic terms a = D·QD and b = C·QD. All direction
// transforms use only the 3×3 linear block of the symmetric matrix.
const FS: &[u8] = b"FRAG
DCL IN[0], GENERIC[0], PERSPECTIVE
DCL OUT[0], COLOR
DCL CONST[0..4]
DCL TEMP[0..4]
IMM FLT32 { 0.0, 0.5, 1.0, 1.0 }
0: MOV TEMP[0], IN[0].xyww
1: MUL TEMP[0].x, TEMP[0].xxxx, CONST[4].xxxx
2: DP3 TEMP[1].x, TEMP[0], CONST[1]
3: DP3 TEMP[1].y, TEMP[0], CONST[2]
4: DP3 TEMP[1].z, TEMP[0], CONST[3]
5: DP3 TEMP[2].x, TEMP[0], TEMP[1]
6: DP3 TEMP[2].y, CONST[0], TEMP[1]
7: MUL TEMP[2].z, TEMP[2].xxxx, CONST[0].wwww
8: MAD TEMP[2].z, TEMP[2].yyyy, TEMP[2].yyyy, -TEMP[2].zzzz
9: MIN TEMP[3], TEMP[2].zzzz, TEMP[2].yyyy
10: MAX TEMP[2].z, TEMP[2].zzzz, IMM[0].xxxx
11: SQRT TEMP[2].z, TEMP[2].zzzz
12: ADD TEMP[2].y, TEMP[2].yyyy, -TEMP[2].zzzz
13: RCP TEMP[2].x, TEMP[2].xxxx
14: MUL TEMP[2].y, TEMP[2].yyyy, TEMP[2].xxxx
15: MAD TEMP[0], TEMP[0], TEMP[2].yyyy, -CONST[0]
16: DP3 TEMP[1].x, TEMP[0], CONST[1]
17: DP3 TEMP[1].y, TEMP[0], CONST[2]
18: DP3 TEMP[1].z, TEMP[0], CONST[3]
19: DP3 TEMP[4], TEMP[1], TEMP[1]
20: RSQ TEMP[4], TEMP[4].xxxx
21: MUL TEMP[1], TEMP[1], TEMP[4]
22: MAD TEMP[1], TEMP[1], IMM[0].yyyy, IMM[0].yyyy
23: MOV TEMP[1].w, IMM[0].wwww
24: CMP OUT[0], TEMP[3], IMM[0].xxxx, TEMP[1]
25: END
";

/// Use an independent process with no live GL or compositor device. A
/// backend must pass the pixel reference test before it is selected.
pub struct SphereRenderer {
    gpu: Option<super::GpuDrv>,
    w: u32,
    h: u32,
}

impl SphereRenderer {
    pub fn new(w: u32, h: u32) -> Option<Self> {
        if w == 0 || h == 0 || w.checked_mul(h)? > 4096 * 2160 {
            return None;
        }
        let mut renderer = Self { gpu: None, w, h };
        let adapter = Adapter::detect();
        if !adapter.isolated {
            return Some(renderer);
        }
        let Some(g) = adapter.graphics() else {
            return Some(renderer);
        };
        let calibration = Ellipsoid::from_model(&[
            0.80, 0.60, 0., 0., -0.36, 0.48, 0., 0., 0., 0., 0.82, 0., 0.18, -0.23, 2.1, 1.,
        ])?;
        if (g.drv_init)(32, 24) == 0 {
            return Some(renderer);
        }
        let vs = (g.drv_create_shader)(0, 0, VS.as_ptr(), VS.len() as u32);
        let fs = (g.drv_create_shader)(1, 0, FS.as_ptr(), FS.len() as u32);
        let program = if vs != 0 && fs != 0 {
            (g.drv_link_program)(vs, fs, 0)
        } else {
            0
        };
        if program == 0 {
            (g.drv_deinit)();
            return Some(renderer);
        }
        (g.drv_use_program)(program);
        let mut expected = [0; 32 * 24];
        let mut actual = [0; 32 * 24];
        if ellipsoid_cpu(&calibration, 32, 24, &mut expected)
            && draw(&g, &calibration, 32, 24, &mut actual)
            && actual.iter().zip(expected).all(|(&a, b)| {
                (a >> 24) == (b >> 24)
                    && [0, 8, 16]
                        .iter()
                        .all(|&shift| ((a >> shift) & 255u32).abs_diff((b >> shift) & 255u32) <= 1)
            })
            && g.drv_resize.is_some_and(|resize| resize(w, h) != 0)
        {
            renderer.gpu = Some(g);
        } else {
            (g.drv_deinit)();
        }
        Some(renderer)
    }

    pub fn render(&mut self, sphere: Sphere, out: &mut [u32]) -> Option<Path> {
        if !valid(sphere, self.w, self.h, out) {
            return None;
        }
        if let Some(shape) = Ellipsoid::from_sphere(sphere) {
            if self.draw_gpu(&shape, out) {
                return Some(Path::FragmentShader);
            }
        }
        sphere_cpu(sphere, self.w, self.h, out).then_some(Path::Cpu)
    }

    /// The caller can update the full model every frame without relinking.
    pub fn render_ellipsoid(&mut self, shape: &Ellipsoid, out: &mut [u32]) -> Option<Path> {
        if !valid_target(self.w, self.h, out) || camera_constant(shape).is_none() {
            return None;
        }
        if self.draw_gpu(shape, out) {
            return Some(Path::FragmentShader);
        }
        ellipsoid_cpu(shape, self.w, self.h, out).then_some(Path::Cpu)
    }

    fn draw_gpu(&mut self, shape: &Ellipsoid, out: &mut [u32]) -> bool {
        if let Some(g) = self.gpu.as_ref() {
            if draw(g, shape, self.w, self.h, out) {
                return true;
            }
            (g.drv_deinit)();
            self.gpu = None;
        }
        false
    }
}

impl Drop for SphereRenderer {
    fn drop(&mut self) {
        if let Some(g) = self.gpu.take() {
            (g.drv_deinit)();
        }
    }
}

fn draw(g: &super::GpuDrv, shape: &Ellipsoid, w: u32, h: u32, out: &mut [u32]) -> bool {
    let Some(offset) = camera_constant(shape) else {
        return false;
    };
    let mut constants = [0.; 20];
    constants[..3].copy_from_slice(&shape.center());
    constants[3] = offset;
    constants[4..16].copy_from_slice(&shape.metric()[..12]);
    constants[16] = w as f32 / h as f32;
    (g.drv_set_uniform_f32)(0, 5, constants.as_ptr());
    let vertices = [-1f32, 1., 1., 1., -1., -1., 1., -1.];
    let attrib = DrvAttrib {
        location: 0,
        components: 2,
        attr_type: 0x1406,
        offset: 0,
        normalized: 0,
    };
    (g.drv_draw_arrays)(5, 0, 4, vertices.as_ptr().cast(), 8, &attrib, 1);
    g.drv_readback
        .is_some_and(|read| read(out.as_mut_ptr().cast(), (out.len() * 4) as u32) == 0)
}
