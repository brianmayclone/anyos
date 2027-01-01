//! The plan of all research: where its cards are and how it is moved.

use libanysky::play::act::{Act, Window};
use libanysky::play::panels::research::PLACES;
use libanysky::play::{Button, Input, Session};
use libanysky::rules::research::{topic, Topic, COUNT, TOPICS};
use libanysky::rules::{Command, Kind, World};
use libanysky::view::gl::{Blend, Gl};
use libanysky::view::letters::Pen;
use libanysky::view::plates::{Area, Plates, FLAT, INK};

/// Draws nothing.
struct Blind(u32);
impl Gl for Blind {
    fn begin(&mut self, _: i32, _: i32) {}
    fn program(&mut self, _: &str, _: &str, _: &'static [(&'static str, i32)]) -> u32 { self.0 += 1; self.0 }
    fn mesh(&mut self, old: Option<u32>, _: &[f32], _: bool) -> u32 { self.0 += 1; old.unwrap_or(self.0) }
    fn texture(&mut self, old: Option<u32>, _: [i32; 2], _: &[u8], _: bool) -> u32 { self.0 += 1; old.unwrap_or(self.0) }
    fn patch(&mut self, _: u32, _: [i32; 2], _: [i32; 2], _: &[u8]) {}
    fn bind(&mut self, _: u32, _: u32) {}
    fn set(&mut self, _: u32, _: &'static str, _: &[f32]) {}
    fn state(&mut self, _: Blend, _: bool, _: bool, _: bool) {}
    fn draw(&mut self, _: u32, _: u32, _: i32, _: i32) {}
}
struct Blank;
impl Pen for Blank {
    fn measure(&mut self, _: bool, size: u16, text: &str) -> [i32; 2] {
        [text.chars().count() as i32 * i32::from(size) / 2, i32::from(size) * 5 / 4]
    }
    fn draw(&mut self, _: bool, _: u16, _: &str, _: &mut [u32], _: usize, _: [i32; 2]) {}
}

fn opened(size: [f32; 2], known: u64) -> Session {
    let mut w = World::plain(1);
    w.known = known;
    w.crowns = 1_000_000;
    w.stock = [500; libanysky::rules::goods::COUNT];
    w.anywhere = true;
    w.run(Command::Build { kind: Kind::Lab, x: 24, y: 24, turn: 0 }).unwrap();
    let mut s = Session::new(w, &mut Blind(0), &mut Blank, size);
    s.act(Act::Open(Window::Research));
    frame(&mut s);
    s
}
fn frame(s: &mut Session) {
    s.frame(&mut Blind(0), &mut Blank, 0.02);
}
fn spot(s: &Session, act: Act) -> Option<Area> {
    s.spots.iter().rev().find(|s| s.1 == act).map(|s| s.0)
}
fn to(s: &mut Session, a: Area) {
    s.input(Input::Move(a.x + a.w / 2.0, a.y + a.h / 2.0));
}

#[test]
fn every_card_has_its_own_place_behind_what_it_needs() {
    for (i, (place, _)) in PLACES.iter().enumerate() {
        assert!(PLACES[..i].iter().all(|p| p.0 != *place), "two cards at {place:?}");
        let column = TOPICS[i].after.map_or(0, |t| PLACES[t as usize].0[0] + 1);
        assert_eq!(place[0], column, "{}", TOPICS[i].name);
    }
}

#[test]
fn pipes_of_different_topics_never_share_a_way() {
    // Between two columns every topic has one upright pipe, from row to row.
    let mut ways: Vec<(u8, u8, u8)> = Vec::new();
    for t in 0..COUNT {
        let [column, row] = PLACES[t].0;
        let rows: Vec<u8> = (0..COUNT).filter(|n| TOPICS[*n].after.is_some_and(|a| a as usize == t)).map(|n| PLACES[n].0[1]).chain([row]).collect();
        if rows.len() > 1 {
            ways.push((column, *rows.iter().min().unwrap(), *rows.iter().max().unwrap()));
        }
    }
    for (i, a) in ways.iter().enumerate() {
        assert!(ways[..i].iter().all(|b| a.0 != b.0 || a.2 < b.1 || b.2 < a.1), "{a:?}");
    }
}

#[test]
fn a_click_on_an_open_card_starts_it_and_others_only_move_the_plan() {
    let mut s = opened([1920.0, 1080.0], 0);
    assert!(spot(&s, Act::Do(Command::Study(Topic::Mechanics))).is_none(), "needs the workshops");
    let a = spot(&s, Act::Do(Command::Study(Topic::Workshops))).unwrap();
    to(&mut s, a);
    s.input(Input::Press(Button::Left));
    s.input(Input::Release(Button::Left));
    assert_eq!(s.world.studying.map(|t| t.0), Some(Topic::Workshops));
}

#[test]
fn every_card_can_be_reached_in_every_window() {
    for size in [[800.0, 600.0], [1024.0, 768.0], [1280.0, 800.0], [1920.0, 1080.0], [3840.0, 2160.0]] {
        let mut s = opened(size, 0);
        for t in (0..COUNT as u8).filter_map(topic) {
            // All but this one are known, so it is where the plan begins.
            s.act(Act::Close);
            s.world.known = ((1u64 << COUNT) - 1) & !(1u64 << t as u32);
            s.act(Act::Open(Window::Research));
            frame(&mut s);
            let a = spot(&s, Act::Do(Command::Study(t))).unwrap_or_else(|| panic!("{t:?} in {size:?}"));
            assert!(a.w >= 149.0 * s.scale && a.h >= 55.0 * s.scale, "{t:?} is cut off in {size:?}: {a:?}");
            to(&mut s, a);
            frame(&mut s);
        }
    }
}

#[test]
fn the_plan_follows_the_mouse_and_stops_at_its_border() {
    let mut s = opened([800.0, 600.0], 0);
    let plan = spot(&s, Act::Slide).unwrap();
    // The upper right corner is free of cards that could be started.
    s.plan_at = [0.0; 2];
    s.input(Input::Move(plan.x + plan.w - 5.0, plan.y + 5.0));
    s.input(Input::Press(Button::Left));
    s.input(Input::Move(plan.x + plan.w - 105.0, plan.y - 25.0));
    assert_eq!(s.plan_at, [100.0, 30.0]);
    let camera = s.cam.goal;
    s.input(Input::Move(-5000.0, -5000.0));
    let most = s.plan_at;
    assert!(most[0] > 300.0 && most[0] < 1000.0 && most[1] > 100.0 && most[1] < 700.0, "{most:?}");
    s.input(Input::Release(Button::Left));
    s.input(Input::Move(0.0, 0.0));
    assert_eq!(s.plan_at, most, "let go");
    s.input(Input::Wheel(1.0));
    assert!(s.plan_at[1] < most[1]);
    assert_eq!(s.cam.goal, camera, "the isle stays where it is");
}

#[test]
fn nothing_reaches_out_of_a_clipped_area() {
    let mut p = Plates::new([800.0, 600.0], 1.0);
    p.fill(Area::new(0.0, 0.0, 10.0, 10.0), INK);
    let since = p.v.len();
    p.fill(Area::new(50.0, 50.0, 500.0, 500.0), INK);
    p.line([0.0, 0.0], [800.0, 600.0], 9.0, INK);
    p.fill(Area::new(700.0, 10.0, 50.0, 50.0), INK);
    p.clip(since, Area::new(100.0, 200.0, 300.0, 100.0));
    assert_eq!(p.v.len() % (3 * FLAT), 0);
    let mut area = 0.0;
    for three in p.v[since..].chunks_exact(3 * FLAT) {
        let c: Vec<[f32; 2]> = three.chunks_exact(FLAT).map(|c| [(c[0] + 1.0) * 400.0, (1.0 - c[1]) * 300.0]).collect();
        assert!(c.iter().all(|c| c[0] > 99.9 && c[0] < 400.1 && c[1] > 199.9 && c[1] < 300.1), "{c:?}");
        area += ((c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1])).abs() / 2.0;
    }
    assert!(area > 30_000.0, "the whole area is still covered: {area}");
}
