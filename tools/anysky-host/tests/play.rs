//! Mouse and keys, without OpenGL and letters.

use libanysky::play::act::{Act, Tool, GROUPS};
use libanysky::play::{Button, Input, Key, Session};
use libanysky::rules::island::{Ground, Top, PIPE};
use libanysky::rules::{Kind, World};
use libanysky::view::gl::{Blend, Gl};
use libanysky::view::letters::Pen;

/// Checks what it is given and draws nothing.
#[derive(Default)]
struct Blind {
    meshes: Vec<usize>,
    programs: Vec<i32>,
    pages: u32,
    draws: usize,
}

impl Gl for Blind {
    fn begin(&mut self, _: i32, _: i32) {
        self.draws = 0;
    }
    fn program(&mut self, _: &str, _: &str, inputs: &'static [(&'static str, i32)]) -> u32 {
        self.programs.push(inputs.iter().map(|i| i.1).sum());
        self.programs.len() as u32
    }
    fn mesh(&mut self, old: Option<u32>, data: &[f32], _: bool) -> u32 {
        assert!(data.iter().all(|f| f.is_finite()));
        let id = old.unwrap_or_else(|| {
            self.meshes.push(0);
            self.meshes.len() as u32
        });
        self.meshes[id as usize - 1] = data.len();
        id
    }
    fn texture(&mut self, old: Option<u32>, size: [i32; 2], pixels: &[u8], _: bool) -> u32 {
        assert_eq!(pixels.len(), (size[0] * size[1] * 4) as usize);
        self.pages += 1;
        old.unwrap_or(self.pages)
    }
    fn bind(&mut self, _: u32, texture: u32) {
        assert!((1..=self.pages).contains(&texture));
    }
    fn set(&mut self, _: u32, _: &'static str, value: &[f32]) {
        assert!(matches!(value.len(), 1..=4 | 16) && value.iter().all(|f| f.is_finite()));
    }
    fn state(&mut self, _: Blend, _: bool, _: bool, _: bool) {}
    fn draw(&mut self, program: u32, mesh: u32, first: i32, count: i32) {
        self.draws += 1;
        assert!(((first + count) * self.programs[program as usize - 1]) as usize <= self.meshes[mesh as usize - 1], "beyond the end of a mesh");
    }
}

struct Blank;
impl Pen for Blank {
    fn measure(&mut self, _: bool, size: u16, text: &str) -> [i32; 2] {
        [text.chars().count() as i32 * i32::from(size) / 2, i32::from(size) * 5 / 4]
    }
    fn draw(&mut self, _: bool, _: u16, _: &str, _: &mut [u32], _: usize, _: [i32; 2]) {}
}

struct Table {
    gl: Blind,
    s: Session,
}

impl Table {
    fn new(size: [f32; 2]) -> Table {
        let mut gl = Blind::default();
        let mut w = World::new(1);
        w.known = (1 << libanysky::rules::research::COUNT) - 1;
        w.crowns = 100_000;
        let s = Session::new(w, &mut gl, &mut Blank, size);
        let mut t = Table { gl, s };
        t.frame();
        t
    }
    fn frame(&mut self) {
        self.s.frame(&mut self.gl, &mut Blank, 0.02);
    }
    fn over(&mut self, x: i32, y: i32) {
        let [a, b] = self.s.cam.screen([x as f32 + 0.5, 0.0, y as f32 + 0.5]).unwrap();
        self.s.input(Input::Move(a, b));
    }
    fn press(&mut self, act: Act) {
        let (a, _) = *self.s.spots.iter().rev().find(|s| s.1 == act).unwrap_or_else(|| panic!("{act:?} is not on the screen"));
        self.s.input(Input::Move(a.x + a.w / 2.0, a.y + a.h / 2.0));
        self.click();
    }
    fn click(&mut self) {
        self.s.input(Input::Press(Button::Left));
        self.s.input(Input::Release(Button::Left));
        self.frame();
    }
    fn pull(&mut self, tool: Tool, from: [i32; 2], to: [i32; 2]) {
        self.s.tool = Some(tool);
        self.over(from[0], from[1]);
        self.s.input(Input::Press(Button::Left));
        self.over(to[0], to[1]);
        self.s.input(Input::Release(Button::Left));
        self.frame();
    }
}

#[test]
fn building_with_the_mouse() {
    let mut t = Table::new([1280.0, 800.0]);
    let tool = Tool::Build(Kind::Condenser);
    t.press(Act::Pick(tool));
    assert_eq!(t.s.tool, Some(tool));
    t.over(28, 32);
    t.click();
    assert_eq!(t.s.world.count(Kind::Condenser), 1);
    // A click on a plate must not reach the island behind it.
    t.press(Act::Pick(tool));
    assert_eq!((t.s.tool, t.s.world.count(Kind::Condenser)), (None, 1));
    t.over(28, 32);
    t.click();
    let n = t.s.chosen.expect("chosen by a click");
    assert_eq!(t.s.world.building(n).unwrap().kind, Kind::Condenser);
    t.press(Act::Remove);
    assert_eq!((t.s.chosen, t.s.world.count(Kind::Condenser)), (None, 0));
}

#[test]
fn belts_follow_the_hand() {
    let mut t = Table::new([1280.0, 800.0]);
    t.pull(Tool::Belt, [26, 28], [30, 28]);
    t.pull(Tool::Belt, [30, 28], [30, 25]);
    let top = |x, y| t.s.world.field(x, y).top;
    assert!((26..30).all(|x| top(x, 28) == Top::Belt(0)));
    assert!((25..=28).all(|y| top(30, y) == Top::Belt(3)));
    t.pull(Tool::Pipe, [26, 34], [37, 34]);
    assert!((26..=37).all(|x| t.s.world.field(x, 34).above & PIPE != 0));
    let known = t.s.toasts.len();
    t.pull(Tool::Road, [27, 34], [22, 34]);
    assert_eq!(t.s.toasts.len(), known, "a road may begin on a road");
    assert!((22..=37).all(|x| t.s.world.field(x, 34).top == Top::Road));
}

#[test]
fn every_plate_fits_into_every_window() {
    for size in [[800.0, 600.0], [1024.0, 768.0], [1920.0, 1080.0], [3840.0, 2160.0]] {
        let mut t = Table::new(size);
        for group in 0..GROUPS.len() {
            t.s.group = Some(group);
            for key in [None, Some('f'), Some('h'), Some('?')] {
                t.s.window = None;
                if let Some(c) = key {
                    t.s.input(Input::Key(Key::Char(c), true));
                }
                t.frame();
                for (a, act) in t.s.spots.iter().filter(|s| s.1 != Act::Nothing) {
                    assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= size[0] + 0.5 && a.y + a.h <= size[1] + 0.5, "{act:?} at {size:?} window {key:?}");
                }
            }
        }
    }
}

#[test]
fn any_input_is_survived() {
    let mut t = Table::new([900.0, 700.0]);
    let mut r = 12345u32;
    let mut next = |n: u32| {
        r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (r >> 8) % n
    };
    for step in 0..6000 {
        let button = [Button::Left, Button::Right, Button::Middle][next(3) as usize];
        let input = match next(9) {
            0..=2 => Input::Move(next(1000) as f32 - 50.0, next(800) as f32 - 50.0),
            3 | 4 => Input::Press(button),
            5 => Input::Release(button),
            6 => Input::Wheel(next(3) as f32 - 1.0),
            7 => Input::Key(Key::Char(char::from(b'a' + next(26) as u8)), next(2) == 0),
            _ => Input::Key([Key::Tab, Key::Escape, Key::Left, Key::Down, Key::Char('3'), Key::Char('?')][next(6) as usize], next(2) == 0),
        };
        t.s.input(input);
        if step % 5 == 0 {
            t.frame();
        }
    }
    assert!(t.gl.draws > 5);
    // Buildings only ever stand on ground.
    let w = &t.s.world;
    assert!(w.all().all(|(_, b)| b.fields().all(|[x, y]| w.field(x, y).ground != Ground::Sky)));
}
