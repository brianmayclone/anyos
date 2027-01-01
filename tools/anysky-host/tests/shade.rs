//! Shadows are painted anew only where somebody builds. The picture has to be
//! the same as if all of it had been painted at once.

#[allow(dead_code)]
#[path = "../src/demo.rs"]
mod demo;

use std::collections::BTreeMap;

use libanysky::play::Session;
use libanysky::rules::island::{Ground, Top, SIDE};
use libanysky::rules::land::BASE;
use libanysky::rules::{save, Command, Kind, World};
use libanysky::view::gl::{Blend, Gl};
use libanysky::view::letters::Pen;

struct Dots;
impl Pen for Dots {
    fn measure(&mut self, _: bool, size: u16, text: &str) -> [i32; 2] {
        [text.chars().count() as i32 * i32::from(size) / 2, i32::from(size)]
    }
    fn draw(&mut self, _: bool, _: u16, _: &str, _: &mut [u32], _: usize, _: [i32; 2]) {}
}

/// Keeps all textures as a graphics card would.
#[derive(Default)]
struct Pages {
    count: u32,
    pages: BTreeMap<u32, ([i32; 2], Vec<u8>)>,
    /// Pixels loaded since the last look.
    loaded: usize,
    names: Vec<(u32, u32, &'static str)>,
    bound: [u32; 8],
}

impl Pages {
    fn next(&mut self) -> u32 {
        self.count += 1;
        self.count
    }
    /// What the ground reads under this name. The sky comes later.
    fn page(&self, name: &str) -> &Vec<u8> {
        let page = self.names.iter().find(|n| n.2 == name).expect("never read").1;
        &self.pages[&page].1
    }
}

impl Gl for Pages {
    fn begin(&mut self, _: i32, _: i32) {
        self.names.clear();
    }
    fn program(&mut self, _: &str, _: &str, _: &'static [(&'static str, i32)]) -> u32 {
        self.next()
    }
    fn mesh(&mut self, old: Option<u32>, _: &[f32], _: bool) -> u32 {
        old.unwrap_or_else(|| self.next())
    }
    fn texture(&mut self, old: Option<u32>, size: [i32; 2], pixels: &[u8], _: bool) -> u32 {
        let id = old.unwrap_or_else(|| self.next());
        self.loaded += pixels.len() / 4;
        self.pages.insert(id, (size, pixels.to_vec()));
        id
    }
    fn patch(&mut self, texture: u32, [x, y]: [i32; 2], [w, h]: [i32; 2], pixels: &[u8]) {
        let (size, page) = self.pages.get_mut(&texture).expect("no such texture");
        assert!(x >= 0 && y >= 0 && x + w <= size[0] && y + h <= size[1]);
        self.loaded += pixels.len() / 4;
        for (row, new) in pixels.chunks_exact(w as usize * 4).enumerate() {
            let at = ((y as usize + row) * size[0] as usize + x as usize) * 4;
            page[at..at + new.len()].copy_from_slice(new);
        }
    }
    fn bind(&mut self, unit: u32, texture: u32) {
        self.bound[unit as usize] = texture;
    }
    fn set(&mut self, program: u32, name: &'static str, value: &[f32]) {
        if let ("uShade" | "uPicture", [unit]) = (name, value) {
            self.names.push((program, self.bound[*unit as usize], name));
        }
    }
    fn state(&mut self, _: Blend, _: bool, _: bool, _: bool) {}
    fn draw(&mut self, _: u32, _: u32, _: i32, _: i32) {}
}

fn start(world: World, simple: bool) -> (Pages, Session) {
    let mut gl = Pages::default();
    let mut s = Session::new(world, &mut gl, &mut Dots, [1280.0, 800.0]);
    s.weak = simple;
    s.frame(&mut gl, &mut Dots, 0.0);
    (gl, s)
}

fn check(simple: bool, far: f32, name: &str) {
    let (mut gl, mut s) = start(demo::town(), simple);
    let look = |s: &mut Session| {
        s.cam.goal.3 = far;
        s.cam.far = far;
    };
    look(&mut s);
    let side = if simple { 1024 } else { 2048 };
    let mut done = 0;
    let house = |x, y| Command::Build { kind: Kind::House, x, y, turn: 1 };
    let mut list: Vec<Command> = Vec::new();
    for i in 0..12 {
        list.extend([Command::Cable { x: 20 + i, y: 30 }, Command::Clear { x: 14 + i * 3, y: 25 }, house(14 + i * 3, 25), Command::Pipe { x: 40, y: 20 + i }, Command::Platform { x: 6 + i, y: 52 }, Command::Clear { x: 22 + i, y: 36 }]);
    }
    for command in list {
        if s.world.run(command).is_err() {
            continue;
        }
        done += 1;
        gl.loaded = 0;
        s.frame(&mut gl, &mut Dots, 0.0);
        assert!(gl.loaded < side * side / 2, "{command:?} loads {} pixels", gl.loaded);
    }
    assert!(done > 12, "only {done} commands");
    compare(gl, s, simple, far, name);
}

/// The same world, painted at once, has the same shadows.
fn compare(gl: Pages, mut s: Session, simple: bool, far: f32, name: &str) {
    let side = if simple { 1024 } else { 2048 };
    let copy = save::read(&save::write(&mut s.world)).expect("a save");
    let (mut other, mut t) = start(copy, simple);
    (t.cam.goal.3, t.cam.far) = (far, far);
    t.frame(&mut other, &mut Dots, 0.0);
    let (a, b) = (gl.page(name), other.page(name));
    assert_eq!(a.len(), side * side * 4);
    let wrong = a.iter().zip(b).filter(|(a, b)| a != b).count();
    assert_eq!(wrong, 0, "{wrong} of {} bytes differ", a.len());
}

#[test]
fn parts_make_the_whole() {
    check(false, 48.0, "uShade");
}
#[test]
fn parts_make_the_whole_without_a_graphics_card() {
    check(true, 48.0, "uPicture");
    check(true, 10.0, "uShade");
}

/// Excavators at work: corners of the ground rise and sink, one at a time.
fn dig(simple: bool, far: f32, name: &str) {
    let (mut gl, mut s) = start(World::new(1), simple);
    (s.cam.goal.3, s.cam.far) = (far, far);
    let side = if simple { 1024 } else { 2048 };
    let wide = SIDE as usize + 1;
    let mut done = 0;
    for i in (0..s.world.land.len()).step_by(97) {
        let (x, y) = ((i % wide) as i32, (i / wide) as i32);
        let bare = (0..4).all(|k| {
            let f = s.world.field(x - k % 2, y - k / 2);
            f.ground == Ground::Rock && f.building == 0 && f.top == Top::Free
        });
        if !bare {
            continue;
        }
        let old = s.world.land[i];
        s.world.land[i] = if old > BASE { old - 1 } else { old + 2 };
        s.world.changed += 1;
        done += 1;
        gl.loaded = 0;
        s.frame(&mut gl, &mut Dots, 0.0);
        assert!(gl.loaded > 0 && gl.loaded < side * side / 2, "corner {x}, {y} loads {} pixels", gl.loaded);
    }
    assert!(done > 8, "only {done} corners");
    compare(gl, s, simple, far, name);
}
#[test]
fn digging_makes_the_same_shadows() {
    dig(false, 48.0, "uShade");
}
#[test]
fn digging_makes_the_same_shadows_without_a_graphics_card() {
    dig(true, 48.0, "uPicture");
    dig(true, 10.0, "uShade");
}

/// A road that becomes hard is a little higher, which changes next to nothing.
#[test]
fn paving_loads_hardly_any_shadows() {
    let (mut gl, mut s) = start(demo::town(), false);
    let road = s.world.fields.iter().position(|f| f.top.road() && !f.paved).expect("a road");
    s.world.fields[road].paved = true;
    s.world.changed += 1;
    gl.loaded = 0;
    s.frame(&mut gl, &mut Dots, 0.0);
    assert!(gl.loaded < 80 * 80, "{} pixels", gl.loaded);
}
