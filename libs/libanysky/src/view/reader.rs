//! Tabletop camera, moving hinge, print registration and reusable machine meshes.
use super::gl::{Blend, Gl};
use super::plates::{Area, Plates, FLAT};
use super::shape::{Detail, Shape, BRASS};
use super::{reader_body, reader_drive, shaders::*};
use crate::math::*;

#[derive(Clone, Copy)]
pub(crate) struct Reader {
    pub bed: Area,
    pub turn: f32,
    pub glass: Option<[f32; 3]>,
    pub first: usize,
    pub end: usize,
    view: M4,
    hinge: M4,
    size: [f32; 2],
    zoom: f32,
}

impl Reader {
    pub fn new(p: &Plates, bed: Area, turn: f32, elapsed: f32, yaw: f32, pitch: f32) -> Self {
        let view = mul(&turned(1, yaw - 0.205), &turned(0, pitch - 0.145));
        let stroke = if elapsed < 0.15 {
            elapsed / 0.15
        } else {
            ((0.33 - elapsed) / 0.18).max(0.0)
        };
        let hinge = mul(
            &moved([0., 185., 0.]),
            &mul(&turned(0, -stroke * 1.52), &moved([0., -185., 0.])),
        );
        Self {
            bed,
            turn,
            glass: None,
            first: 0,
            end: 0,
            view,
            hinge,
            size: p.size,
            zoom: p.scale * (0.949 - 0.12 * yaw.abs() - 0.17 * pitch.abs()),
        }
    }
    fn center(self) -> [f32; 2] {
        [self.bed.x + self.bed.w * 0.5, self.bed.y + self.bed.h * 0.5]
    }
    pub fn screen(self, p: V3) -> [f32; 2] {
        let [x, y, z] = point(&self.view, p);
        let f = self.zoom / (1.0 - z / 1600.);
        let [a, b] = self.center();
        [a + x * f, b - y * f]
    }
    /// Intersect the pointer ray with the resting reading plane.
    pub fn local(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b] = self.center();
        let ray = [(x - a) / self.zoom, (b - y) / self.zoom, -1600.];
        let n = direction(&self.view, [0., 0., 1.]);
        let t = -1600. * n[2] / dot(n, ray);
        let p = add([0., 0., 1600.], scale(ray, t));
        let k = self.bed.w / 622.;
        [
            a + k * dot(p, direction(&self.view, [1., 0., 0.])),
            b - k * dot(p, direction(&self.view, [0., 1., 0.])),
        ]
    }
    pub fn bounds(self, r: Area) -> Area {
        let [a, b] = self.center();
        let k = self.bed.w / 622.;
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        for x in [r.x, r.x + r.w] {
            for y in [r.y, r.y + r.h] {
                let q = self.screen([(x - a) / k, (b - y) / k, 0.]);
                for j in 0..2 {
                    lo[j] = lo[j].min(q[j]).clamp(0., self.size[j]);
                    hi[j] = hi[j].max(q[j]).clamp(0., self.size[j]);
                }
            }
        }
        Area::new(lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1])
    }
    fn camera(self, gl: &mut dyn Gl, program: u32, model: &M4) {
        let [w, h] = self.size;
        let [x, y] = self.center();
        gl.set(program, "uModel", model);
        gl.set(
            program,
            "uLens",
            &[
                2. * self.zoom / w,
                2. * self.zoom / h,
                2. * x / w - 1.,
                1. - 2. * y / h,
            ],
        );
    }
}

struct Mesh(u32, i32);
impl Mesh {
    fn build(
        gl: &mut dyn Gl,
        old: Option<u32>,
        moving: bool,
        draw: impl FnOnce(&mut Shape),
    ) -> Self {
        let mut s = Shape::new(Detail::BEST);
        s.rolls = true;
        draw(&mut s);
        Self(gl.mesh(old, &s.v, moving), s.count())
    }
    fn show(&self, gl: &mut dyn Gl, program: u32) {
        gl.draw(program, self.0, 0, self.1);
    }
}

pub(super) struct Machine {
    metal: u32,
    ink: u32,
    stand: Mesh,
    drive: Mesh,
    leaf: Mesh,
    last: f32,
    glass: Option<([f32; 3], Mesh)>,
}
impl Machine {
    pub fn new(gl: &mut dyn Gl) -> Self {
        let metal = gl.program(READER_VS, READER_FS, SOLID);
        let ink = gl.program(PRINT_VS, PICTURE_FS, PLATE);
        let stand = Mesh::build(gl, None, false, |s| {
            reader_body::body(s);
            reader_drive::fittings(s);
        });
        let drive = Mesh::build(gl, None, true, |s| reader_drive::drive(s, 0.));
        let leaf = Mesh::build(gl, None, false, |s| {
            s.paint(BRASS).block([0., -185., -3.6], [622., 370., 6.]);
            s.paint([0.34, 0.18, 0.10, 0.45])
                .block([0., -182., -0.4], [616., 364., 0.6]);
        });
        Self {
            metal,
            ink,
            stand,
            drive,
            leaf,
            last: 0.,
            glass: None,
        }
    }
    pub fn draw(&mut self, gl: &mut dyn Gl, r: Reader, id: u32, page: u32) {
        if r.turn != self.last {
            self.drive = Mesh::build(gl, Some(self.drive.0), true, |s| {
                reader_drive::drive(s, r.turn)
            });
            self.last = r.turn;
        }
        gl.state(Blend::Off, true, true, false);
        r.camera(gl, self.metal, &r.view);
        self.stand.show(gl, self.metal);
        self.drive.show(gl, self.metal);
        if let Some(pose) = r.glass {
            if self.glass.as_ref().is_none_or(|(old, _)| *old != pose) {
                let buffer = self.glass.as_ref().map(|(_, m)| m.0);
                self.glass = Some((pose, Mesh::build(gl, buffer, true, |s| magnifier(s, pose))));
            }
            if let Some((_, mesh)) = &self.glass {
                mesh.show(gl, self.metal);
            }
        }
        let leaf = mul(&r.view, &r.hinge);
        r.camera(gl, self.metal, &leaf);
        self.leaf.show(gl, self.metal);
        // Typeset quads use the same physical hinge as the brass backing.
        gl.state(Blend::Over, true, false, false);
        r.camera(gl, self.ink, &leaf);
        let k = r.bed.w / 622.;
        gl.set(
            self.ink,
            "uSheet",
            &[r.size[0] / (2. * k), r.size[1] / (2. * k)],
        );
        gl.bind(0, page);
        gl.set(self.ink, "uMask", &[0.]);
        gl.draw(
            self.ink,
            id,
            (r.first / FLAT) as i32,
            ((r.end - r.first) / FLAT) as i32,
        );
    }
}

/// A folding arm, two concentric bezels and eight captive screws.
fn magnifier(s: &mut Shape, [x, y, t]: V3) {
    use super::shape::{COPPER, IRON};
    let base = [-328., -51.8, 30.];
    let elbow = [
        base[0] + (x - base[0]) * 0.42,
        (base[1] + y) * 0.5 + 58.,
        22.,
    ];
    let d = normalize(sub(elbow, [x, y, elbow[2]]));
    let socket = add([x, y, 12.], scale(d, 92. * t));
    for (a, b) in [(base, elbow), (elbow, socket)] {
        s.paint(BRASS).tube(a, b, 7., 6., 12);
        s.paint(COPPER)
            .tube(add(a, [0., 0., 5.]), add(b, [0., 0., 5.]), 2.3, 2.3, 8);
    }
    for a in [base, elbow, socket] {
        s.paint(IRON).tube(a, add(a, [0., 0., 6.]), 13., 12., 16);
        s.paint(BRASS)
            .tube(add(a, [0., 0., 6.]), add(a, [0., 0., 10.]), 11., 9., 16);
        s.paint(COPPER)
            .tube(add(a, [0., 0., 10.]), add(a, [0., 0., 12.]), 6., 6., 6);
    }
    s.within(mul(&moved([x, y, 10.]), &turned(0, PI * 0.5)), |s| {
        s.paint(BRASS).ring([0.; 3], 90. * t, 6. * t, 64);
        s.paint(COPPER).ring([0., 4. * t, 0.], 87. * t, 2.5 * t, 64);
        for j in 0..8 {
            let a = TAU * j as f32 / 8.;
            s.paint(IRON).post(
                [90. * t * cos(a), 5. * t, 90. * t * sin(a)],
                2.5 * t,
                2.6 * t,
                6,
            );
        }
    });
}
