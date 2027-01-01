//! The island newspaper on its bench: camera, moving plates, names and steam.
//! The first pictures after opening are spent on shadows and reflections
//! (`reader_bake`, `reader_room`), meanwhile the lamp goes up.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use super::gl::{Blend, Gl};
use super::plates::{Area, Color, Plates, FLAT};
use super::reader_bake::{Bake, SUN_SIDE};
use super::reader_body::{self as body, NAMES, SHEET, TUBES, VENTS};
use super::reader_drive::{self as drive, Way, CARDS};
use super::reader_room::{self as room, Backdrop, Room, SUN};
use super::reader_type::{self as case, Face, Grain, Sky, Type};
use super::shape::*;
use super::skin::SIZES;
use super::{reader_desk, reader_works as works, shaders::*};
use crate::math::*;
use crate::rules::Kind;

/// From the eye to what it looks at. `reader_light` knows it as well.
const FAR: f32 = 1600.0;
const AIM: V3 = [34.0, 282.0, 0.0];
const YAW: f32 = 0.30;
const PITCH: f32 = 0.46;
/// Half of what has to fit on the screen.
const ROOM: [f32; 2] = [770.0, 446.0];

#[derive(Clone, Copy)]
pub(crate) struct Reader {
    /// The sheet as a flat picture, in pixels.
    pub bed: Area,
    /// Plates turned since the last one came to rest, -1 to 1.
    pub turn: f32,
    /// Seconds since the plate was released.
    pub elapsed: f32,
    pub glass: Option<[f32; 3]>,
    pub first: usize,
    pub end: usize,
    pub clock: f32,
    /// Which column is open.
    pub column: u8,
    pub cut: (Kind, bool),
    /// Number of the issue that is read, the ones before it wait behind.
    pub number: u32,
    view: M4,
    eye: V3,
    size: [f32; 2],
    zoom: f32,
}

impl Reader {
    pub fn new(p: &Plates, turn: f32, elapsed: f32, yaw: f32, pitch: f32) -> Self {
        let (yaw, pitch) = (YAW - yaw, PITCH + pitch);
        let view = mul(&mul(&turned(0, pitch), &turned(1, -yaw)), &moved(scale(AIM, -1.0)));
        let eye = add(AIM, scale([sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch)], FAR));
        let k = p.scale;
        Self {
            bed: Area::new(0.0, 0.0, SHEET[0] * k, SHEET[1] * k),
            turn, elapsed, glass: None, first: 0, end: 0, clock: 0.0, column: 0, cut: (Kind::Heart, false), number: 0,
            view, eye, size: p.size,
            zoom: (p.size[0] * 0.5 / ROOM[0]).max(p.size[1] * 0.32 / ROOM[1]).min(p.size[1] * 0.5 / ROOM[1]),
        }
    }
    fn center(&self) -> [f32; 2] {
        [self.size[0] * 0.5, self.size[1] * 0.5]
    }
    /// A place in the workshop on the screen.
    pub fn screen(&self, p: V3) -> [f32; 2] {
        let [x, y, z] = point(&self.view, p);
        let f = self.zoom / (1.0 - z / FAR);
        let [a, b] = self.center();
        [a + x * f, b - y * f]
    }
    fn scale(&self) -> f32 {
        self.bed.w / SHEET[0]
    }
    fn on_sheet(&self, x: f32, y: f32) -> V3 {
        let k = self.scale();
        point(&body::sheet(), [(x - self.bed.x) / k - SHEET[0] * 0.5, SHEET[1] * 0.5 - (y - self.bed.y) / k, 0.0])
    }
    /// Where the mouse points at on the flat picture of the sheet.
    pub fn local(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let m = mul(&self.view, &body::sheet());
        let [a, b] = self.center();
        let ray = [(x - a) / self.zoom, (b - y) / self.zoom, -FAR];
        let (n, o) = (direction(&m, [0.0, 0.0, 1.0]), point(&m, [0.0; 3]));
        let d = dot(ray, n);
        let t = dot(sub(o, [0.0, 0.0, FAR]), n) / if d.abs() < 1e-3 { -1e-3 } else { d };
        let p = sub(add([0.0, 0.0, FAR], scale(ray, t)), o);
        let k = self.scale();
        [self.bed.x + k * (SHEET[0] * 0.5 + dot(p, direction(&m, [1.0, 0.0, 0.0]))), self.bed.y + k * (SHEET[1] * 0.5 - dot(p, direction(&m, [0.0, 1.0, 0.0])))]
    }
    fn around(&self, all: impl Iterator<Item = V3>) -> Area {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in all {
            let q = self.screen(p);
            for j in 0..2 {
                lo[j] = lo[j].min(q[j].clamp(0.0, self.size[j]));
                hi[j] = hi[j].max(q[j].clamp(0.0, self.size[j]));
            }
        }
        Area::new(lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1])
    }
    pub fn bounds(&self, r: Area) -> Area {
        self.around([(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)].into_iter().map(|(x, y)| self.on_sheet(x, y)))
    }
    /// The handle of the crank with its hub.
    pub fn crank(&self) -> Area {
        let [x, y, z] = body::CRANK;
        self.around([[x, y - 30.0, z + 40.0], [x, y + 140.0, z - 90.0], [x + 180.0, y + 140.0, z - 70.0], [x + 180.0, y + 80.0, z - 70.0], [x, y, z + 60.0]].into_iter())
    }
    /// The tube of a column together with its name.
    pub fn tab(&self, n: usize) -> Area {
        let ([x, y, z], [a, b, c]) = (TUBES[n], NAMES[n]);
        let name = self.around([[a - 67.0, b - 14.0, c], [a + 67.0, b + 14.0, c]].into_iter());
        let tube = self.around([[x - 22.0, y, z], [x + 22.0, y + 105.0, z]].into_iter());
        let (x, y) = (name.x.min(tube.x), name.y.min(tube.y));
        // Names stand closer together than tubes, so they decide.
        if n == 0 { Area::new(x, y, (name.x + name.w).max(tube.x + tube.w) - x, (name.y + name.h).max(tube.y + tube.h) - y) } else { name }
    }
    pub fn bulb(&self, n: usize) -> Area {
        let [x, y, z] = TUBES[n];
        self.around([[x - 24.0, y, z], [x + 24.0, y + 105.0, z]].into_iter())
    }
    fn camera(&self, gl: &mut dyn Gl, program: u32, model: &M4) {
        let ([w, h], [x, y]) = (self.size, self.center());
        gl.set(program, "uModel", model);
        gl.set(program, "uView", &self.view);
        gl.set(program, "uLens", &[2.0 * self.zoom / w, 2.0 * self.zoom / h, 2.0 * x / w - 1.0, 1.0 - 2.0 * y / h]);
    }
}

/// Names on brass, anywhere in the workshop: place 3, page 2, colour 4.
#[derive(Default)]
pub struct Marks(pub Vec<f32>);
impl Marks {
    pub fn quad(&mut self, m: &M4, [x, y, w, h]: [f32; 4], uv: [f32; 4], c: Color) {
        let p = |x: f32, y: f32, u: f32, v: f32| { let [a, b, d] = point(m, [x, y, 0.0]); [a, b, d, u, v, c[0], c[1], c[2], c[3]] };
        let q = [p(x, y, uv[0], uv[1]), p(x, y - h, uv[0], uv[3]), p(x + w, y - h, uv[2], uv[3]), p(x + w, y, uv[2], uv[1])];
        for i in [0, 1, 2, 0, 2, 3] {
            self.0.extend_from_slice(&q[i]);
        }
    }
    /// Text in the middle of a plate, smaller if it is too long for it.
    pub fn text(&mut self, letters: &Type, face: Face, m: &M4, size: f32, most: f32, c: Color, text: &str) {
        let wide = letters.wide(face, text);
        let k = size.min(most / wide.max(1.0));
        let mut x = -wide * k * 0.5;
        let y = letters.height(face) * k * 0.5;
        for ch in text.chars() {
            let g = letters.glyph(face, ch);
            self.quad(m, [x - Type::bearing(face) * k, y, g.size[0] * k, g.size[1] * k], g.uv, c);
            x += g.step * k;
        }
    }
    /// The plate below name `n`, and the one with the number of the issue.
    pub fn name(n: usize) -> M4 {
        mul(&mul(&moved(NAMES[n]), &turned(0, -body::NAME_LEAN)), &moved([0.0, 0.0, 1.4]))
    }
    pub fn issue() -> M4 {
        mul(&body::sheet(), &moved([body::ISSUE[0], body::ISSUE[1], body::ISSUE[2] + 1.5]))
    }
}

struct Mesh {
    id: u32,
    count: i32,
    /// From here on it is glass.
    solid: i32,
}
impl Mesh {
    fn show(&self, gl: &mut dyn Gl, program: u32) {
        gl.draw(program, self.id, 0, self.solid);
    }
    fn glass(&self, gl: &mut dyn Gl, program: u32) {
        gl.draw(program, self.id, self.solid, self.count - self.solid);
    }
}

/// Shapes wait here until their shadows are known.
struct Work {
    shapes: Vec<(Shape, usize, i32)>,
    bake: Bake,
    room: Room,
    back: Backdrop,
    grain: Grain,
}

pub(super) struct Machine {
    metal: u32,
    lit: u32,
    mark: u32,
    print: u32,
    puff: u32,
    smoke: u32,
    page: u32,
    grain: u32,
    shade: u32,
    mirror: u32,
    backdrop: u32,
    sky: Sky,
    cut: Option<(Kind, bool)>,
    work: Option<Box<Work>>,
    /// See `FIRST`.
    meshes: Vec<Mesh>,
    ways: Vec<(M4, Way, bool)>,
    sun: M4,
    arm: Option<([f32; 3], Mesh)>,
    marks: Option<u32>,
    steam: Option<u32>,
    /// The room, and how many corners it has.
    wall: (u32, i32),
    simple: bool,
    since: f32,
}

/// What moves follows after the machine, a card, the leaf, the well and the bench.
const FIRST: usize = 5;

/// From the units of island surfaces to points, with the light in the
/// fraction of the kind.
fn finish(s: &mut Shape, light: impl Fn(usize) -> [f32; 2], simple: bool, turn: &M4) {
    for (i, v) in s.v.chunks_exact_mut(FLOATS).enumerate() {
        let size = SIZES[v[12] as usize & 15];
        (v[10], v[11]) = (v[10] * size, v[11] * size);
        let [open, sun] = light(i);
        v[12] = floor(v[12]) + 0.01 + open * 0.98;
        if simple {
            // Everything the shader would do, once and only at the corners.
            let n = normalize(direction(turn, [v[3], v[4], v[5]]));
            let metal = if v[9] <= 1.0 { v[9] } else { 0.0 };
            let half = normalize(add(normalize(SUN), [0.27, 0.44, 0.85]));
            let g = dot(n, half).max(0.0);
            let g = g * g * g * g;
            let shine = metal * g * g * g * sun * 0.55 + metal * 0.14 * (0.5 + 0.5 * n[1]) * open;
            let l = (0.16 + 0.34 * (0.5 + 0.5 * n[1])) * open * open + 0.85 * dot(n, normalize(SUN)).max(0.0) * sun;
            let l = if v[9] > 1.0 { 1.0 } else { sqrt(l * 0.95 + 0.012) };
            for k in 0..3 {
                v[6 + k] = (v[6 + k] * l * [1.0, 0.90, 0.76][k] + shine * [1.0, 0.86, 0.62][k]).min(1.0);
            }
        }
    }
}

impl Machine {
    pub fn new(gl: &mut dyn Gl, letters: &Type, simple: bool) -> Self {
        let page = gl.texture(None, [case::PAGE as i32; 2], &letters.page(), false);
        let detail = Detail { fine: !simple, dot: 0.0 };
        let mut bake = Bake::new();
        let mut shapes = Vec::new();
        let mut ways = Vec::new();
        let mut add = |mut s: Shape, at: &M4, casts: bool| {
            let solid = if simple { s.no_glass(); s.count() } else { s.sort_glass() };
            let first = bake.add(&s.v, at, casts);
            shapes.push((s, first, solid));
        };
        let empty = || { let mut s = Shape::new(detail); s.rolls = true; s };
        let mut s = empty();
        body::body(&mut s);
        reader_desk::things(&mut s);
        add(s, &ONE, true);
        let mut s = empty();
        body::card(&mut s);
        add(s, &drive::card_at(3.0), false);
        let mut s = empty();
        body::leaf(&mut s);
        add(s, &body::sheet(), false);
        let mut s = empty();
        works::well(&mut s);
        add(s, &body::sheet(), true);
        // The bench itself is too low to shade anything.
        let mut s = empty();
        reader_desk::boards(&mut s);
        add(s, &ONE, false);
        for m in drive::movers() {
            add(m.shape, &mul(&m.at, &m.way.pose(0.0, 0.0, 0.0)), true);
            ways.push((m.at, m.way, m.inside));
        }
        // Only for the shadows they throw.
        let mut s = empty();
        for n in 0..CARDS {
            s.within(drive::card_at(n as f32), |s| { s.block([0.0, -42.0, 0.0], [560.0, 42.0, 4.0]); });
        }
        bake.add(&s.v, &ONE, true);
        let mut wall = Vec::new();
        const PARTS: usize = 48;
        for i in 0..PARTS {
            // Below the picture the floor goes on and gets dark.
            let p = |i: usize, v: f32, near: f32| {
                let (u, dark) = (i as f32 / PARTS as f32, 0.45 + 0.55 * near);
                let [x, y, z] = room::screen(u, v);
                [x * near, y, z * near, u, v.clamp(0.003, 0.997), dark, dark, dark, 1.0]
            };
            for (low, high, k) in [(1.0, 0.0, 1.0), (1.0, 1.0, 0.0)] {
                for c in [p(i, low, k), p(i + 1, low, k), p(i + 1, high, 1.0), p(i, low, k), p(i + 1, high, 1.0), p(i, high, 1.0)] {
                    wall.extend_from_slice(&c);
                }
            }
        }
        let wall_count = (wall.len() / 9) as i32;
        let room = Room::new();
        Self {
            metal: gl.program(READER_VS, READER_FS, SOLID),
            lit: gl.program(READER_LIT_VS, SWIFT_FS, SOLID),
            mark: gl.program(READER_MARK_VS, PRINT_FS, SPRITE),
            print: gl.program(PRINT_VS, PRINT_FS, PLATE),
            puff: gl.program(READER_MARK_VS, PICTURE_FS, SPRITE),
            smoke: gl.program(READER_MARK_VS, PUFF_FS, SPRITE),
            page,
            grain: 0,
            sky: Sky::default(),
            shade: 0,
            mirror: gl.texture(None, [2 * room::TILE as i32, (room::TILE * room::LEVELS) as i32], &room::mirror(&room), false),
            backdrop: 0,
            cut: None,
            work: Some(Box::new(Work { shapes, bake, room, back: Backdrop::new(), grain: Grain::new() })),
            meshes: Vec::new(), ways, sun: ONE, arm: None, marks: None, steam: None,
            wall: (gl.mesh(None, &wall, false), wall_count),
            simple, since: 0.0,
        }
    }
    pub fn is_simple(&self) -> bool {
        self.simple
    }
    /// A part of the work before the first picture. True once all is done.
    fn prepare(&mut self, gl: &mut dyn Gl) -> bool {
        let Some(work) = &mut self.work else { return true };
        let eye = add(AIM, scale([sin(YAW) * cos(PITCH), sin(PITCH), cos(YAW) * cos(PITCH)], FAR));
        let painted = work.back.paint(&work.room, eye, 15) & work.grain.paint(36) & self.sky.paint(24);
        let mut baked = false;
        for _ in 0..2 {
            baked = work.bake.step();
        }
        if !painted || !baked {
            return false;
        }
        let Some(mut work) = self.work.take() else { return true };
        self.backdrop = gl.texture(None, [room::WIDE as i32, room::HIGH as i32], &work.back.pixels(), false);
        self.grain = gl.texture(None, [case::GRAIN as i32; 2], &work.grain.pixels, true);
        self.shade = gl.texture(None, [SUN_SIDE as i32; 2], &work.bake.picture(), false);
        self.sun = work.bake.matrix();
        let poses = [ONE, drive::card_at(3.0), body::sheet(), body::sheet(), ONE].into_iter().chain(self.ways.iter().map(|w| w.0));
        for ((n, (s, first, solid)), pose) in work.shapes.iter_mut().enumerate().zip(poses) {
            if n == 1 {
                // All plates are one mesh: each is dark where the next hides it.
                let dark: Vec<f32> = s.v.chunks_exact(FLOATS).map(|v| (1.0 + v[1] / 46.0).clamp(0.08, 1.0)).collect();
                finish(s, |i| [dark[i] * 0.9, dark[i]], self.simple, &pose);
            } else if n == 2 {
                // Its back is seen only while it is up.
                let back: Vec<bool> = s.v.chunks_exact(FLOATS).map(|v| v[5] < 0.5).collect();
                finish(s, |i| if back[i] { [0.88, 0.6] } else { work.bake.light(*first + i) }, self.simple, &pose);
            } else {
                finish(s, |i| work.bake.light(*first + i), self.simple, &pose);
            }
            self.meshes.push(Mesh { id: gl.mesh(None, &s.v, false), count: s.count(), solid: *solid });
        }
        true
    }

    pub fn draw(&mut self, gl: &mut dyn Gl, r: Reader, id: u32, letters: &Type, marks: &Marks, puffs: u32) {
        if !self.prepare(gl) {
            self.since = r.clock;
            return;
        }
        if self.cut != Some(r.cut) {
            let pixels: Vec<u8> = case::woodcut(&self.sky, r.cut.0, r.cut.1).into_iter().flat_map(|v| [255, 255, 255, v]).collect();
            gl.patch(self.page, case::cut_at(), case::CUT.map(|v| v as i32), &pixels);
            self.cut = Some(r.cut);
        }
        // The room behind everything.
        gl.state(Blend::Off, false, false, false);
        r.camera(gl, self.puff, &ONE);
        gl.bind(0, self.backdrop);
        gl.set(self.puff, "uMask", &[0.0]);
        gl.draw(self.puff, self.wall.0, 0, self.wall.1);

        gl.state(Blend::Off, true, true, false);
        let program = if self.simple { self.lit } else { self.metal };
        if self.simple {
            gl.bind(0, self.page);
            gl.set(program, "uPicture", &[0.0]);
        } else {
            gl.bind(0, self.shade);
            gl.bind(1, self.grain);
            gl.bind(2, self.mirror);
            gl.set(program, "uShade", &[0.0]);
            gl.set(program, "uSkin", &[1.0]);
            gl.set(program, "uPicture", &[2.0]);
            gl.set(program, "uSunView", &self.sun);
            gl.set(program, "uEye", &r.eye);
            gl.set(program, "uSun", &normalize(SUN));
            let n = r.column as usize % 3;
            let flicker = 0.93 + 0.05 * sin(r.clock * 23.0) * sin(r.clock * 7.1) + 0.02 * sin(r.clock * 61.0);
            let on = |k: usize| if k == n { flicker } else { 0.0 };
            gl.set(program, "uTubes", &[on(0), on(1), on(2), flicker * 1.1]);
            gl.set(program, "uTube", &add(TUBES[n], [0.0, 56.0, 0.0]));
        }
        r.camera(gl, program, &ONE);
        self.meshes[0].show(gl, program);
        self.meshes[4].show(gl, program);
        let press = sin(PI * r.turn.abs().min(1.0)).max(0.0);
        let open = r.elapsed < drive::STILL;
        for (mesh, (at, way, _)) in self.meshes[FIRST..].iter().zip(&self.ways).filter(|(_, w)| open || !w.2) {
            r.camera(gl, program, &mul(at, &way.pose(r.turn, press, r.clock)));
            mesh.show(gl, program);
        }
        let shift = fract(1.0 - r.turn);
        for n in 0..=CARDS {
            r.camera(gl, program, &drive::card_at(n as f32 + shift));
            self.meshes[1].show(gl, program);
        }
        if let Some([x, y, t]) = r.glass {
            if self.arm.as_ref().is_none_or(|a| a.0 != [x, y, t]) {
                let mut s = Shape::new(Detail { fine: !self.simple, dot: 0.0 });
                s.rolls = true;
                magnifier(&mut s, [x, y, t]);
                finish(&mut s, |_| [0.85, 1.0], self.simple, &body::sheet());
                let id = gl.mesh(self.arm.as_ref().map(|a| a.1.id), &s.v, true);
                self.arm = Some(([x, y, t], Mesh { id, count: s.count(), solid: s.count() }));
            }
            if let Some((_, mesh)) = &self.arm {
                r.camera(gl, program, &body::sheet());
                mesh.show(gl, program);
            }
        }
        // The box is seen from the side as well, what is in it only from here.
        if open || !self.simple {
            r.camera(gl, program, &body::sheet());
            self.meshes[3].show(gl, program);
        }
        let leaf = mul(&body::sheet(), &drive::hinge(r.elapsed));
        r.camera(gl, program, &leaf);
        self.meshes[2].show(gl, program);

        // What is cut into the sheet hangs on the same hinge.
        gl.state(Blend::Over, true, false, false);
        gl.bind(0, self.page);
        r.camera(gl, self.print, &leaf);
        gl.set(self.print, "uMask", &[0.0]);
        // How far apart four looks at the type lie, so that none of it flickers.
        let soft = [(0.5 / r.zoom).clamp(0.2, 1.6) / case::PAGE as f32];
        gl.set(self.print, "uSoft", &soft);
        let (k, [w, h]) = (r.scale(), r.size);
        // From the flat picture, -1 to 1 over the screen, to points of the sheet.
        let middle = [r.bed.x + r.bed.w * 0.5, r.bed.y + r.bed.h * 0.5];
        gl.set(self.print, "uSheet", &[2.0 * middle[0] / w - 1.0, 1.0 - 2.0 * middle[1] / h, w / (2.0 * k), h / (2.0 * k)]);
        gl.draw(self.print, id, (r.first / FLAT) as i32, ((r.end - r.first) / FLAT) as i32);

        let mut v = Marks(marks.0.clone());
        cards(&mut v, letters, shift, r.number);
        let old = self.marks;
        let sheet = gl.mesh(old, &v.0, true);
        self.marks = Some(sheet);
        r.camera(gl, self.mark, &ONE);
        gl.set(self.mark, "uMask", &[0.0]);
        gl.set(self.mark, "uSoft", &soft);
        gl.draw(self.mark, sheet, 0, (v.0.len() / 9) as i32);

        if !self.simple {
            r.camera(gl, program, &ONE);
            gl.bind(0, self.shade);
            self.meshes[0].glass(gl, program);
            if open {
                r.camera(gl, program, &body::sheet());
                self.meshes[3].glass(gl, program);
            }
        }
        self.air(gl, &r, puffs, press);
    }

    /// Steam, glow around the tube, and light that falls through the dust.
    fn air(&mut self, gl: &mut dyn Gl, r: &Reader, puffs: u32, press: f32) {
        let m = &r.view;
        let (right, up, out) = ([m[0], m[4], m[8]], [m[1], m[5], m[9]], [m[2], m[6], m[10]]);
        let face = |v: &mut Vec<f32>, p: V3, size: [f32; 2], turn: f32, uv: [f32; 4], c: Color| {
            let (s, k) = (sin(turn), cos(turn));
            let at = |a: f32, b: f32, u: f32, t: f32| {
                let (x, y) = ((a * k - b * s) * size[0], (a * s + b * k) * size[1]);
                let q = add(p, add(scale(right, x), scale(up, y)));
                [q[0], q[1], q[2], u, t, c[0], c[1], c[2], c[3]]
            };
            let q = [at(-1.0, 1.0, uv[0], uv[1]), at(-1.0, -1.0, uv[0], uv[3]), at(1.0, -1.0, uv[2], uv[3]), at(1.0, 1.0, uv[2], uv[1])];
            for i in [0, 1, 2, 0, 2, 3] {
                v.extend_from_slice(&q[i]);
            }
        };
        let mut v = Vec::new();
        let mut plume = |at: V3, n: usize, high: f32, wide: f32, pace: f32, thick: f32| {
            for i in 0..n {
                let t = fract(r.clock * pace + i as f32 / n as f32);
                let luck = unit(hash(i as u32 * 7 + at[0].abs() as u32));
                let sway = sin(t * 5.0 + luck * 6.0 + r.clock * 0.5) * wide * 0.7 * t;
                let p = [at[0] + sway + 26.0 * t * t, at[1] + high * t, at[2] + (luck - 0.5) * wide * t];
                let size = wide * (0.22 + 0.95 * t);
                let quarter = (i % 4) as f32;
                let (a, b) = (if i % 2 == 0 { 0.0 } else { 0.5 }, if quarter >= 2.0 { 0.5 } else { 0.0 });
                let fade = smooth(0.0, 0.15, t) * (1.0 - t) * thick;
                face(&mut v, p, [size, size * 1.25], luck * 6.0 + t * 1.3, [a + 0.01, b + 0.01, a + 0.49, b + 0.49], [0.86, 0.80, 0.70, fade]);
            }
        };
        let burst = smooth(0.7, 1.0, r.turn.abs()) * (1.0 - smooth(drive::SEAT, drive::SEAT + 0.9, r.elapsed)) + press * 0.3;
        plume(VENTS[0], 12, 150.0, 34.0, 0.16, 0.20);
        plume(VENTS[1], 12, 165.0, 36.0, 0.15, 0.24);
        plume(add(reader_desk::TEA, [0.0, 70.0, 0.0]), 12, 170.0, 30.0, 0.11, 0.17);
        if burst > 0.02 {
            plume(VENTS[1], 16, 230.0, 74.0, 1.1, 0.5 * burst);
            plume(VENTS[0], 16, 230.0, 74.0, 1.0, 0.5 * burst);
        }
        let smoke = (v.len() / 9) as i32;
        let spot = case::spot_place();
        let tube = TUBES[r.column as usize % 3];
        let c = if r.column == 2 { [1.0, 0.50, 0.13] } else { [0.36, 0.72, 1.0] };
        let p = add(add(tube, [0.0, 56.0, 0.0]), scale(out, 30.0));
        face(&mut v, p, [34.0, 62.0], 0.0, spot, [c[0], c[1], c[2], 0.55]);
        face(&mut v, p, [120.0, 130.0], 0.0, spot, [c[0], c[1], c[2], 0.20]);
        let up = drive::lift(r.elapsed);
        if up > 0.02 {
            works::lights(r.turn, r.clock, |p, size, c, strong| face(&mut v, p, size, 0.0, spot, [c[0], c[1], c[2], strong * up.min(0.5) * 2.0]));
        }
        let halo = (v.len() / 9) as i32;
        // Beams from the window, broad and very faint, and dust that shines in them.
        for i in 0..5 {
            let f = i as f32;
            let p = add([-760.0 + f * 128.0, 420.0 - f * 14.0, -250.0 - f * 30.0], scale(out, -60.0));
            face(&mut v, p, [620.0, 46.0 + 13.0 * (i % 3) as f32], -0.78 - 0.02 * f, spot, [1.0, 0.82, 0.55, 0.105 + 0.02 * sin(r.clock * 0.3 + f)]);
        }
        for i in 0..46u32 {
            let l = |k: u32| unit(hash(i * 5 + k + 4000));
            let t = fract(l(0) + r.clock * 0.006 * (0.5 + l(1)));
            let p = [-900.0 + 1100.0 * l(2) + 50.0 * sin(r.clock * 0.21 + l(3) * 6.0), 640.0 - 600.0 * t, -300.0 + 560.0 * l(3)];
            face(&mut v, p, [2.6; 2], 0.0, spot, [1.0, 0.86, 0.62, 0.55 * sin(t * PI) * (0.4 + 0.6 * l(4))]);
        }
        let id = gl.mesh(self.steam, &v, true);
        self.steam = Some(id);
        gl.state(Blend::Over, true, false, false);
        gl.bind(0, puffs);
        r.camera(gl, self.smoke, &ONE);
        gl.set(self.smoke, "uMask", &[0.0]);
        gl.draw(self.smoke, id, 0, smoke);
        let p = self.puff;
        r.camera(gl, p, &ONE);
        gl.set(p, "uMask", &[0.0]);
        gl.state(Blend::Glow, true, false, false);
        gl.bind(0, self.page);
        gl.draw(p, id, smoke, halo - smoke);
        gl.draw(p, id, halo, (v.len() / 9) as i32 - halo);
    }
    /// How much of the picture is still dark after opening.
    pub fn veil(&self, clock: f32) -> f32 {
        if self.work.is_some() { 1.0 } else { 1.0 - ((clock - self.since) * 2.2).clamp(0.0, 1.0) }
    }
}

/// Scrollwork and numbers on the heads of the plates in the magazine.
fn cards(v: &mut Marks, letters: &Type, shift: f32, number: u32) {
    let ink = [0.16, 0.08, 0.045, 0.92];
    for n in 0..=CARDS {
        let m = mul(&drive::card_at(n as f32 + shift), &moved([0.0, 0.0, 0.5]));
        v.quad(&m, [-278.0, -5.0, 236.0, 19.0], case::band_place(), ink);
        v.quad(&m, [42.0, -5.0, 236.0, 19.0], case::band_place(), ink);
        if let Some(number) = number.checked_sub(n as u32 + 1).filter(|n| *n > 0) {
            v.text(letters, Face::Head, &mul(&m, &moved([0.0, -15.0, 0.0])), 0.74, 60.0, ink, &format!("{number}"));
        }
    }
}

/// A folding arm with a glass between two rings and eight screws.
fn magnifier(s: &mut Shape, [x, y, t]: V3) {
    use super::reader_body::{BRIGHT, CAST, OLD_BRASS, RED_COPPER};
    let base = [-322.0, -60.0, 30.0];
    let elbow = [base[0] + (x - base[0]) * 0.42, (base[1] + y) * 0.5 + 58.0, 34.0];
    let d = normalize(sub(elbow, [x, y, elbow[2]]));
    let socket = add([x, y, 26.0], scale(d, 92.0 * t));
    for (a, b) in [(base, elbow), (elbow, socket)] {
        s.paint(OLD_BRASS).tube(a, b, 7.0, 6.0, 12);
        s.paint(RED_COPPER).tube(add(a, [0.0, 0.0, 5.0]), add(b, [0.0, 0.0, 5.0]), 2.3, 2.3, 8);
    }
    for a in [base, elbow, socket] {
        s.paint(CAST).tube(a, add(a, [0.0, 0.0, 6.0]), 13.0, 12.0, 16);
        s.paint(OLD_BRASS).tube(add(a, [0.0, 0.0, 6.0]), add(a, [0.0, 0.0, 10.0]), 11.0, 9.0, 16);
        s.paint(BRIGHT).tube(add(a, [0.0, 0.0, 10.0]), add(a, [0.0, 0.0, 12.0]), 6.0, 6.0, 6);
    }
    s.within(mul(&moved([x, y, 18.0]), &turned(0, PI * 0.5)), |s| {
        s.paint(OLD_BRASS).ring([0.0; 3], 91.0 * t, 7.0 * t, 40);
        s.paint(BRIGHT).ring([0.0, 5.0 * t, 0.0], 87.0 * t, 2.5 * t, 40);
        for j in 0..8 {
            let a = TAU * j as f32 / 8.0;
            s.paint(CAST).post([91.0 * t * cos(a), 6.0 * t, 91.0 * t * sin(a)], 2.5 * t, 2.6 * t, 6);
        }
    });
}
