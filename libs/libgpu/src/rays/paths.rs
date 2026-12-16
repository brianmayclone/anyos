//! Two-bounce path samples with diffuse, mirror and emitting surfaces.
//! One direction pair is shared across the image per sample. Accumulate
//! independent sample indices in linear color before tone mapping.
use super::{dot, sqrt, valid_target, Adapter, Path};
use crate::{DrawPaths, GpuDrv, PathUniforms, PATH_OBJECTS};

type V = [f32; 3];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Diffuse,
    Mirror,
    Emitter,
}

#[derive(Clone, Copy)]
pub struct Ball {
    pub center: V,
    pub radius: f32,
    /// Linear reflectance or emission in [0, 1].
    pub color: V,
    pub material: Material,
}

/// Pinhole camera facing positive Z with 90 degree vertical field of view.
/// Use non-intersecting opaque spheres and an exterior camera.
pub struct Scene<'a> {
    pub origin: V,
    pub sky: V,
    pub objects: &'a [Ball],
}

fn delta(a: V, b: V) -> V {
    core::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: V) -> V {
    let n = 1. / sqrt(dot(v, v));
    v.map(|c| c * n)
}

impl Scene<'_> {
    fn valid(&self) -> bool {
        let color = |v: V| v.iter().all(|x| (0.0..=1.0).contains(x));
        let position = |v: V| v.iter().all(|x| x.abs() <= 1024.);
        self.objects.len() <= PATH_OBJECTS
            && position(self.origin)
            && color(self.sky)
            && self.objects.iter().enumerate().all(|(index, b)| {
                let d = delta(self.origin, b.center);
                color(b.color)
                    && position(b.center)
                    && (0.01..=1024.).contains(&b.radius)
                    && dot(d, d) > b.radius * b.radius
                    && self.objects[..index].iter().all(|other| {
                        let d = delta(other.center, b.center);
                        let r = other.radius + b.radius;
                        dot(d, d) >= r * r
                    })
            })
    }

    fn trace(&self, mut direction: V, samples: [V; 2]) -> V {
        let mut origin = self.origin;
        let mut throughput = [1.; 3];
        for depth in 0..=2 {
            let mut nearest = f32::INFINITY;
            let mut hit = None;
            for ball in self.objects {
                let oc = delta(ball.center, origin);
                let b = dot(oc, direction);
                let disc = b * b - (dot(oc, oc) - ball.radius * ball.radius);
                if disc < 0. {
                    continue;
                }
                let t = b - sqrt(disc);
                if t >= 0.0005 && t <= nearest {
                    nearest = t;
                    hit = Some(ball);
                }
            }
            let Some(ball) = hit else {
                return core::array::from_fn(|i| throughput[i] * self.sky[i]);
            };
            for (p, value) in throughput.iter_mut().zip(ball.color) {
                *p *= value;
            }
            if ball.material == Material::Emitter {
                return throughput;
            }
            if depth == 2 {
                break;
            }
            let point: V = core::array::from_fn(|i| origin[i] + direction[i] * nearest);
            let normal = unit(delta(point, ball.center));
            origin = core::array::from_fn(|i| point[i] + normal[i] * 0.0005);
            direction = if ball.material == Material::Mirror {
                let scale = 2. * dot(direction, normal);
                unit(core::array::from_fn(|i| direction[i] - normal[i] * scale))
            } else {
                let v: V = core::array::from_fn(|i| normal[i] + samples[depth][i]);
                if dot(v, v) < 1e-8 {
                    normal
                } else {
                    unit(v)
                }
            };
        }
        [0.; 3]
    }
}

// Marsaglia's disk method. Deterministic across backends, independent of
// the number of earlier frames. Bound rejection even with an unlucky seed.
fn directions(index: u32) -> [V; 2] {
    let mut state = index.wrapping_mul(0x9e3779b9).wrapping_add(17);
    let mut draw = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f32 / 8388608. - 1.
    };
    core::array::from_fn(|_| {
        for _ in 0..32 {
            let (x, y) = (draw(), draw());
            let s = x * x + y * y;
            if s < 1. {
                let scale = 2. * sqrt(1. - s);
                return [x * scale, y * scale, 1. - 2. * s];
            }
        }
        [0., 1., 0.]
    })
}

pub fn sample_cpu(scene: &Scene<'_>, index: u32, w: u32, h: u32, out: &mut [u32]) -> bool {
    if !valid_target(w, h, out) || !scene.valid() {
        return false;
    }
    let samples = directions(index);
    for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
        let dy = 1. - (2 * y + 1) as f32 / h as f32;
        for (x, pixel) in row.iter_mut().enumerate() {
            let dx = ((2 * x + 1) as f32 - w as f32) / h as f32;
            let c = scene.trace(unit([dx, dy, 1.]), samples);
            *pixel = c
                .iter()
                .fold(255, |rgb, v| (rgb << 8) | ((v * 255. + 0.5) as u32));
        }
    }
    true
}

fn submit(
    g: &GpuDrv,
    draw: DrawPaths,
    scene: &Scene<'_>,
    index: u32,
    aspect: f32,
    out: &mut [u32],
) -> bool {
    let mut job = PathUniforms {
        vectors: [[0.; 4]; 4 + 2 * PATH_OBJECTS],
    };
    let v = &mut job.vectors;
    v[0][..3].copy_from_slice(&scene.origin);
    v[0][3] = aspect;
    v[1][..3].copy_from_slice(&scene.sky);
    v[1][3] = 1.;
    for (row, direction) in v[2..4].iter_mut().zip(directions(index)) {
        row[..3].copy_from_slice(&direction);
    }
    for (i, pair) in v[4..].chunks_exact_mut(2).enumerate() {
        let Some(ball) = scene.objects.get(i) else {
            pair[0][3] = -1.;
            continue;
        };
        pair[0][..3].copy_from_slice(&ball.center);
        pair[0][3] = ball.radius * ball.radius;
        pair[1][..3].copy_from_slice(&ball.color);
        pair[1][3] = match ball.material {
            Material::Mirror => -1.,
            Material::Diffuse => 0.,
            Material::Emitter => 1.,
        };
    }
    // SAFETY: the plugin consumes the borrowed uniforms synchronously.
    (unsafe { draw(&job) == 0 })
        && g.drv_readback.is_some_and(|read| {
            read(out.as_mut_ptr().cast(), core::mem::size_of_val(out) as u32) == 0
        })
}

/// Own the graphics context while this tracer is alive. If a probe or
/// readback fails, all subsequent samples fall back to the CPU.
pub struct Tracer {
    w: u32,
    h: u32,
    gpu: Option<(GpuDrv, DrawPaths)>,
}

impl Tracer {
    pub fn new(w: u32, h: u32) -> Option<Self> {
        if w == 0 || h == 0 || w.checked_mul(h)? > 4096 * 2160 {
            return None;
        }
        let mut tracer = Self { w, h, gpu: None };
        let adapter = Adapter::detect();
        let Some(draw) = adapter.path_shader() else {
            return Some(tracer);
        };
        let Some(g) = adapter.graphics() else {
            return Some(tracer);
        };
        if (g.drv_init)(16, 12) == 0 {
            return Some(tracer);
        }
        let mut expected = [0; 192];
        let mut actual = [0; 192];
        let probe = Scene {
            origin: [0.; 3],
            sky: [0.8, 0.9, 1.],
            objects: &[
                Ball {
                    center: [-0.42, 0.1, 1.8],
                    radius: 0.6,
                    color: [0.4, 0.8, 0.3],
                    material: Material::Diffuse,
                },
                Ball {
                    center: [0.64, -0.1, 1.6],
                    radius: 0.42,
                    color: [0.9, 0.4, 0.2],
                    material: Material::Mirror,
                },
            ],
        };
        if sample_cpu(&probe, 3, 16, 12, &mut expected)
            && submit(&g, draw, &probe, 3, 16. / 12., &mut actual)
            && actual.iter().zip(expected).all(|(&a, b)| {
                [0, 8, 16, 24]
                    .iter()
                    .all(|&s| ((a >> s) & 255u32).abs_diff((b >> s) & 255) <= 1)
            })
            && g.drv_resize.is_some_and(|resize| resize(w, h) != 0)
        {
            tracer.gpu = Some((g, draw));
        } else {
            (g.drv_deinit)();
        }
        Some(tracer)
    }
    /// Return one linear ARGB8 sample. Change index to trace another path.
    pub fn sample(&mut self, scene: &Scene<'_>, index: u32, out: &mut [u32]) -> Option<Path> {
        if !valid_target(self.w, self.h, out) || !scene.valid() {
            return None;
        }
        if let Some((g, draw)) = &self.gpu {
            if submit(g, *draw, scene, index, self.w as f32 / self.h as f32, out) {
                return Some(Path::FragmentShader);
            }
            (g.drv_deinit)();
            self.gpu = None;
        }
        sample_cpu(scene, index, self.w, self.h, out).then_some(Path::Cpu)
    }
}
impl Drop for Tracer {
    fn drop(&mut self) {
        if let Some((g, _)) = self.gpu.take() {
            (g.drv_deinit)();
        }
    }
}

/// Average successive linear ARGB8 path samples without repeated rounding.
/// Supply one RGB sum per pixel and reset on any scene or camera change.
pub struct Accumulator<'a> {
    sums: &'a mut [[u32; 3]],
    count: u32,
}

impl<'a> Accumulator<'a> {
    pub fn new(sums: &'a mut [[u32; 3]]) -> Self {
        let mut acc = Self { sums, count: 0 };
        acc.reset();
        acc
    }

    pub fn reset(&mut self) {
        self.sums.fill([0; 3]);
        self.count = 0;
    }

    pub fn samples(&self) -> u32 {
        self.count
    }

    /// The bound leaves enough space to round to nearest on resolve.
    pub fn push(&mut self, pixels: &[u32]) -> bool {
        if self.count >= u32::MAX / 256 || pixels.is_empty() || pixels.len() != self.sums.len() {
            return false;
        }
        for (&pixel, sum) in pixels.iter().zip(self.sums.iter_mut()) {
            sum[0] += (pixel >> 16) & 255;
            sum[1] += (pixel >> 8) & 255;
            sum[2] += pixel & 255;
        }
        self.count += 1;
        true
    }

    pub fn resolve(&self, out: &mut [u32]) -> bool {
        if self.count == 0 || out.len() != self.sums.len() {
            return false;
        }
        for (sum, dst) in self.sums.iter().zip(out) {
            let [r, g, b] = sum.map(|v| (v + self.count / 2) / self.count);
            *dst = 0xff00_0000 | r << 16 | g << 8 | b;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIRROR: Ball = Ball {
        center: [0., 0., 2.],
        radius: 0.6,
        color: [0.25, 0.5, 1.],
        material: Material::Mirror,
    };
    const LIGHT: Ball = Ball {
        center: [0., 0., -1.],
        radius: 0.25,
        color: [1., 0.5, 0.],
        material: Material::Emitter,
    };
    fn scene(objects: &[Ball]) -> Scene<'_> {
        Scene {
            origin: [0.; 3],
            sky: [0., 0., 1.],
            objects,
        }
    }
    #[test]
    fn mirror_sees_an_emitter_behind_the_camera() {
        let mut pixel = [0];
        assert!(sample_cpu(&scene(&[MIRROR]), 1, 1, 1, &mut pixel));
        assert_eq!(pixel, [0xff00_00ff]);
        assert!(sample_cpu(&scene(&[MIRROR, LIGHT]), 1, 1, 1, &mut pixel));
        assert_eq!(pixel, [0xff40_4000]);
    }
    #[test]
    fn nearest_surface_wins_and_unlit_bounces_terminate() {
        let emitter = Ball {
            center: [0., 0., 0.6],
            ..LIGHT
        };
        let mut pixel = [0];
        for objects in [[MIRROR, emitter], [emitter, MIRROR]] {
            assert!(sample_cpu(&scene(&objects), 0, 1, 1, &mut pixel));
            assert_eq!(pixel, [0xffff_8000]);
        }
        let behind = Ball {
            material: Material::Mirror,
            color: [1.; 3],
            ..LIGHT
        };
        assert!(sample_cpu(&scene(&[MIRROR, behind]), 0, 1, 1, &mut pixel));
        assert_eq!(pixel, [0xff00_0000]);
    }
    #[test]
    fn deterministic_unit_directions_and_constant_environment() {
        let ball = Ball {
            material: Material::Diffuse,
            ..MIRROR
        };
        let mut env = scene(core::slice::from_ref(&ball));
        env.sky = [1.; 3];
        let mut pixel = [0];
        for i in (0..256).chain([u32::MAX]) {
            assert_eq!(directions(i), directions(i));
            for v in directions(i) {
                assert!((dot(v, v) - 1.).abs() < 1e-5);
            }
            assert!(sample_cpu(&env, i, 1, 1, &mut pixel));
            assert_eq!(pixel, [0xff40_80ff]);
        }
    }
    #[test]
    fn reject_invalid_scene_before_writing() {
        let mut pixel = [123];
        for balls in [
            &[MIRROR, MIRROR][..],
            &[MIRROR; 5],
            &[Ball {
                center: [0.; 3],
                ..MIRROR
            }],
            &[Ball {
                radius: f32::NAN,
                ..MIRROR
            }],
            &[Ball {
                color: [-1.; 3],
                ..MIRROR
            }],
        ] {
            assert!(!sample_cpu(&scene(balls), 0, 1, 1, &mut pixel));
        }
        assert!(!sample_cpu(&scene(&[]), 0, 2, 1, &mut pixel));
        assert_eq!(pixel, [123]);
    }
    #[test]
    fn progressive_average_is_linear_and_resettable() {
        let mut sums = [[42; 3]; 1];
        let mut a = Accumulator::new(&mut sums);
        let mut out = [0];
        assert!(!a.resolve(&mut out));
        assert!(a.push(&[0xffff_8020]));
        assert!(!a.push(&[]));
        assert!(a.push(&[0xff00_00ff]));
        assert_eq!(a.samples(), 2);
        assert!(a.resolve(&mut out));
        assert_eq!(out, [0xff80_4090]);
        a.reset();
        assert_eq!(a.samples(), 0);
        assert!(a.push(&[0xff00_0000]));
        assert!(a.resolve(&mut out));
        assert_eq!(out, [0xff00_0000]);
        a.count = u32::MAX / 256;
        assert!(!a.push(&out));
    }
}
