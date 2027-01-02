//! Mouse and keys, without OpenGL and letters.

use libanysky::play::act::{Act, Leave, Sure, Tool, Window, GROUPS};
use libanysky::play::settings::{Setting, Settings};
use libanysky::play::shelf::{Folder, Shelf};
use libanysky::play::{Button, Input, Key, Pocket, Session};
use libanysky::rules::island::{Ground, Top, PIPE};
use libanysky::rules::{kinds, save, Kind, World};
use libanysky::view::gl::{Blend, Gl};
use libanysky::view::letters::Pen;

/// Checks what it is given and draws nothing.
#[derive(Default)]
struct Blind {
    meshes: Vec<usize>,
    programs: Vec<i32>,
    pages: u32,
    draws: usize,
    tints: Vec<[f32; 4]>,
    /// Only the atlas test needs a copy of the texture behind the last draw.
    atlas: Option<Vec<u8>>,
    atlas_id: u32,
    bound: u32,
    last: (u32, i32, i32),
}

impl Gl for Blind {
    fn begin(&mut self, _: i32, _: i32) {
        self.draws = 0;
        self.tints.clear();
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
        let id = old.unwrap_or(self.pages);
        if let Some(data) = self.atlas.as_mut().filter(|_| size == [2048, 2048] && (self.atlas_id == 0 || self.atlas_id == id)) {
            self.atlas_id = id;
            data.clear();
            data.extend_from_slice(pixels);
        }
        id
    }
    fn patch(&mut self, texture: u32, at: [i32; 2], size: [i32; 2], pixels: &[u8]) {
        assert_eq!(pixels.len(), (size[0] * size[1] * 4) as usize);
        assert!((1..=self.pages).contains(&texture) && at.iter().zip(size).all(|(a, s)| *a >= 0 && s > 0));
    }
    fn bind(&mut self, _: u32, texture: u32) {
        assert!((1..=self.pages).contains(&texture));
        self.bound = texture;
    }
    fn set(&mut self, _: u32, name: &'static str, value: &[f32]) {
        assert!(matches!(value.len(), 1..=4 | 16) && value.iter().all(|f| f.is_finite()));
        if name == "uTint" {
            self.tints.push(value.try_into().unwrap());
        }
    }
    fn state(&mut self, _: Blend, _: bool, _: bool, _: bool) {}
    fn draw(&mut self, program: u32, mesh: u32, first: i32, count: i32) {
        self.draws += 1;
        self.last = (self.bound, first, count);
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
        let mut w = World::plain(1);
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
fn hiding_green_keeps_the_warnings_and_survives_tab() {
    use libanysky::rules::Command;
    let tab = |t: &mut Table, dt| {
        t.s.input(Input::Key(Key::Tab, true));
        t.s.input(Input::Key(Key::Tab, false));
        t.s.frame(&mut t.gl, &mut Blank, dt);
    };
    let button = |t: &Table, act| t.s.spots.iter().find(|s| s.1 == act).map(|s| s.0);
    for size in [[800.0, 600.0], [1500.0, 800.0], [1920.0, 900.0]] {
        let mut t = Table::new(size);
        t.s.speed = 0;
        t.s.world.anywhere = true;
        t.s.world.stock = [100; libanysky::rules::goods::COUNT];
        // A boiler waiting for fuel and a battery without a cable, next to the healthy heart.
        for (x, kind) in [(28, Kind::Boiler), (35, Kind::Battery)] {
            t.s.world.run(Command::Build { kind, x, y: 32, turn: 0 }).unwrap();
        }
        assert!(button(&t, Act::HideGreen).is_none());
        tab(&mut t, 0.25);
        let signal = button(&t, Act::View).unwrap();
        let slide = button(&t, Act::HideGreen).unwrap();
        assert!(slide.x > signal.x && slide.x + slide.w <= signal.x + signal.w + 0.01 && slide.y == signal.y);
        assert_eq!(slide.y > 46.0, size[0] <= 1500.0);
        all_inside(&t, size, "signal view");
        let before = t.gl.tints.clone();
        let green = |[r, g, _, _]: &[f32; 4]| *g > 0.9 && *r < 0.5;
        assert!(before.iter().any(green));
        let warnings: Vec<_> = before.iter().filter(|c| c[0] > 1.0).collect();
        assert_eq!(warnings.len(), 2);
        t.press(Act::HideGreen);
        // The slide lies in the button, but does not leave the view.
        assert!(t.s.signal && t.s.hide_green);
        assert!(!t.gl.tints.iter().any(green));
        assert!(warnings.iter().all(|c| t.gl.tints.contains(c)));
        assert!(t.s.chosen.is_none());
        // The slide disappears immediately, but the signal view is still fading out.
        tab(&mut t, 0.02);
        assert!(button(&t, Act::HideGreen).is_none());
        assert!(!t.gl.tints.iter().any(green));
        t.s.frame(&mut t.gl, &mut Blank, 0.25);
        tab(&mut t, 0.25);
        assert!(!t.gl.tints.iter().any(green));
        t.press(Act::HideGreen);
        assert_eq!(t.gl.tints, before);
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
fn decorations_can_be_placed_from_the_toolbar() {
    let mut t = Table::new([1280.0, 800.0]);
    t.s.world.stock = [100; libanysky::rules::goods::COUNT];
    t.press(Act::Pick(Tool::Build(Kind::House)));
    t.over(28, 32);
    t.click();
    let house = t.s.world.field(28, 32).building - 1;
    for (kind, x, y) in [
        (Kind::BrassLamp, 30, 30), (Kind::SteamFountain, 28, 30), (Kind::ClockColumn, 28, 28),
        (Kind::AviatorStatue, 26, 30), (Kind::AutomatonStatue, 30, 28),
    ] {
        let tool = Tool::Build(kind);
        let group = GROUPS.iter().position(|g| g.tools.contains(&tool)).unwrap();
        if t.s.group != Some(group) {
            t.press(Act::Group(group));
        }
        t.press(Act::Pick(tool));
        t.over(x, y);
        assert!(t.s.ghost().is_some_and(|g| g.kind == Some(kind) && g.fits), "{kind:?}");
        t.click();
        assert_eq!(t.s.world.count(kind), 1);
    }
    assert_eq!(t.s.world.decoration_bonus(house), 20);
}

#[test]
fn brass_letters_and_icons_share_one_draw_even_after_resizing() {
    use libanysky::view::camera::Camera;
    use libanysky::view::dress::Part;
    use libanysky::view::letters::{Font, Letters};
    use libanysky::view::plates::{kind_icon, Area, Plates, FLAT, INK};
    use libanysky::view::scene::Painter;

    let letters = |scale| {
        let mut l = Letters::new(&mut Blank, scale);
        // One half-covered pixel in a blank glyph, as if drawn by the font system.
        let [x, y, ..] = l.glyph(Font::Text, 'ü').uv.map(|v| (v * 1024.0) as usize);
        l.pixels[(y * 1024 + x + 1) * 4] = 128;
        l
    };
    let mut gl = Blind { atlas: Some(Vec::new()), ..Default::default() };
    let mut painter = Painter::new(&mut gl, letters(1.0));
    let mut cam = Camera::new();
    cam.size = [1280.0, 800.0];
    let w = World::plain(1);
    let mut icons = Vec::new();
    for scale in [1.0, 2.0] {
        if scale != painter.letters.scale {
            painter.set_letters(&mut gl, letters(scale));
        }
        let mut p = Plates::new(cam.size, scale);
        let a = Area::new(10.0, 20.0, 80.0, 80.0);
        p.fill(a, INK);
        p.part(Part::Dial, a, 1.0);
        p.text(&painter.letters, Font::Text, [20.0, 20.0], INK, "ü");
        p.icon(kind_icon(Kind::Makerspace), a, 1.0);
        painter.draw(&mut gl, &w, &cam, 0.02, 0.0, None, &[], None, &p);
        assert_eq!(gl.last, (gl.atlas_id, 0, 24), "four quads in one draw");
        let data = gl.atlas.as_ref().unwrap();
        let uv = |quad: usize, corner: usize| {
            let i = (quad * 6 + corner) * FLAT;
            [(p.v[i + 2] * 2048.0) as usize, (p.v[i + 3] * 2048.0) as usize]
        };
        let pixel = |[x, y]: [usize; 2]| &data[(y * 2048 + x) * 4..][..4];
        assert_eq!(pixel(uv(0, 0)), [255; 4]);
        let [x, y] = uv(2, 0);
        assert_eq!(pixel([x, y]), [255, 255, 255, 0]);
        assert_eq!(pixel([x + 1, y]), [255, 255, 255, 128], "the glyph's coverage is its alpha");
        let middle = |q| {
            let ([x, y], [right, bottom]) = (uv(q, 0), uv(q, 2));
            [(x + right) / 2, (y + bottom) / 2]
        };
        let [x, y] = middle(1);
        assert!(x >= 1024 && y < 1024 && pixel([x, y])[3] > 0, "brass dial");
        let [x, y] = middle(3);
        assert!(y >= 1024 && pixel([x, y])[3] > 0, "makerspace icon");
        let pictures = &data[data.len() / 2..];
        if icons.is_empty() {
            icons.extend_from_slice(pictures);
        } else {
            assert!(icons == pictures, "only letters and brass change size");
        }
    }
}

#[test]
fn instruments_have_a_place_of_their_own_at_every_size() {
    use libanysky::view::dress::{Part::*, PAGE};
    // The photograph of `view/bench.rs` keeps its size.
    let photo = [80.0, 640.0, 520.0, 1022.0];
    for quarter in 4..=12 {
        let scale = quarter as f32 / 4.0;
        let parts = [Frame, Thin, Name, Button, Hot, On, Slot, SlotHot, SlotOn, Tube, Dial, Gear, Small, Screw, Amber, Green, Lever, Knob, Drawing, Patina, Steam, Power, Load, Heat, Pane];
        let mut places = vec![photo];
        for part in parts {
            let a = part.place(scale);
            assert!(a[2] <= PAGE as f32 && a[3] <= PAGE as f32, "{part:?} at {scale}");
            for b in &places {
                assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "{part:?} at {scale} covers {b:?}");
            }
            places.push(a);
        }
    }
}

#[test]
fn a_named_machine_can_be_built_again_from_the_book() {
    use libanysky::play::act::WORKSHOP;
    use libanysky::rules::goods;
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    t.s.world.stock = [100; goods::COUNT];
    t.press(Act::Group(WORKSHOP));
    let shop = Tool::Build(Kind::Makerspace);
    t.press(Act::Pick(shop));
    t.over(28, 32);
    t.click();
    t.press(Act::Pick(shop));
    t.over(28, 32);
    t.click();
    t.press(Act::Open(Window::Bench));
    all_inside(&t, size, "bench");
    for c in "Glühwurm".chars() {
        t.s.input(Input::Text(c));
    }
    t.press(Act::Part(1, 1));
    t.press(Act::Part(3, 1));
    let draft = t.s.draft;
    assert_eq!((draft.boiler, draft.tubes), (1, 1));
    t.press(Act::Design);
    let tool = Tool::Plan(0, draft.kind);
    assert_eq!(t.s.tool, Some(tool));
    assert_eq!((t.s.world.plans[0].name.as_str(), t.s.world.plans[0].design), ("Glühwurm", draft));
    t.press(Act::Open(Window::Plans));
    t.press(Act::Revise(0));
    assert_eq!((t.s.field.as_str(), t.s.draft), ("Glühwurm", draft));
    t.press(Act::Part(2, 1));
    t.press(Act::Design);
    assert_eq!(t.s.world.plans[0].design.gears, 2);
    assert_eq!(t.s.tool, Some(tool));
    t.over(28, 28);
    assert!(t.s.ghost().is_some_and(|g| g.fits));
    t.click();
    assert_eq!(t.s.world.all().filter(|(_, b)| b.plan == Some(0)).count(), 1);
    t.s.input(Input::Key(Key::Escape, true));
    t.frame();
    t.press(Act::Open(Window::Plans));
    all_inside(&t, size, "plans");
    assert!(!t.s.spots.iter().any(|s| s.1 == Act::Revise(0)));
    t.press(Act::Pick(tool));
    t.over(28, 30);
    assert!(t.s.ghost().is_some_and(|g| g.fits));
    t.click();
    assert_eq!(t.s.world.plans.len(), 1);
    assert_eq!(t.s.world.all().filter(|(_, b)| b.plan == Some(0)).count(), 2);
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
fn every_building_has_its_button() {
    for kind in kinds::ALL.into_iter().filter(|k| *k != Kind::Heart) {
        assert_eq!(GROUPS.iter().flat_map(|g| g.tools).filter(|t| **t == Tool::Build(kind)).count(), 1, "{kind:?}");
    }
}

const WINDOWS: [Window; 21] = [
    Window::Bench, Window::Plans,
    Window::Research, Window::Trade, Window::Help, Window::Plants, Window::Homes, Window::Isles, Window::Ships, Window::Space, Window::Lotse, Window::Rules, Window::Log,
    Window::Menu, Window::New, Window::Saves, Window::Name, Window::Settings, Window::Sure(Sure::Delete(1)), Window::Sure(Sure::Leave(Leave::Quit)), Window::Report,
];

fn all_inside(t: &Table, size: [f32; 2], about: &str) {
    for (a, act) in t.s.spots.iter().filter(|s| s.1 != Act::Nothing) {
        assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= size[0] + 0.5 && a.y + a.h <= size[1] + 0.5, "{act:?} at {a:?} in {size:?}, {about}");
    }
}

/// A table with ships, rules, wishes and saved games, so that every list has rows.
fn full(size: [f32; 2]) -> Table {
    use libanysky::rules::lotse::{Mode, Rule, Wish};
    use libanysky::rules::errands::Kit;
    use libanysky::rules::ships::{Class, Ship};
    use libanysky::rules::Command;
    let mut t = Table::new(size);
    let w = &mut t.s.world;
    w.stock = [150; libanysky::rules::goods::COUNT];
    w.made = [5; libanysky::rules::goods::COUNT];
    for (x, kind) in [(24, Kind::Computer), (29, Kind::Bakery), (34, Kind::Pharmacy), (37, Kind::CoreShop), (31, Kind::Makerspace)] {
        w.crowns = 100_000;
        w.anywhere = true;
        let y = if kind == Kind::Makerspace { 27 } else { 24 };
        w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    }
    for i in 0..libanysky::rules::bench::LIMIT {
        w.design(&format!("Messingwerk {i}"), Default::default()).unwrap();
    }
    for class in [Class::Freighter, Class::Crane, Class::Scout, Class::Liner, Class::Crane, Class::Courier, Class::Ferry] {
        let kit = (class == Class::Crane && w.ships.len() < 3).then_some(Kit { education: Default::default(), drone_levels: [1; 4], attachment: 0, service_mode: 0, electric: false, kind: Kind::TractorYard, level: 1, people: 28, plan: None });
        let name = String::from("Wilhelmine von Sturmbö");
        w.ships.push(Some(Ship { class, paint: 7, crest: 1, name, kit, ends: [0, 0], at: 0, stands: true, new: false, since: 0, until: 9, load: [0; libanysky::rules::goods::COUNT], cargo: [1; libanysky::rules::goods::COUNT], level: 0, trips: 0 }));
    }
    w.rules = vec![Rule::default(); 6];
    w.lotse.modes = [Mode::Ask; 6];
    w.lotse.wishes = vec![Wish { task: 0, isle: 0, what: Command::Switch { building: 1 } }; 5];
    for _ in 0..8 {
        t.s.act(Act::Copy);
    }
    // Everything there is was made in the meantime.
    t.s.report = Some(libanysky::play::session::Report { away: 9_000_000, made: [1_234_567; libanysky::rules::goods::COUNT], earned: 1_234_567 });
    t
}

#[test]
fn the_stock_can_keep_its_names_and_turn_pages_on_a_small_screen() {
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    t.s.speed = 0;
    let stock = |t: &Table| t.s.spots.iter().find(|(a, act)| *act == Act::Nothing && a.has([30.0, 110.0])).unwrap().0;
    let pages = |t: &Table| t.s.spots.iter().filter_map(|(_, act)| match act {
        Act::StockPage(n) => Some(*n),
        _ => None,
    }).collect::<Vec<_>>();
    let named = stock(&t);
    assert!(pages(&t).is_empty());
    t.s.act(Act::Set(Setting::Stock, 1));
    t.frame();
    let compact = stock(&t);
    assert!(compact.w < named.w && compact.h < named.h);
    t.s.world.stock.fill(100);
    t.frame();
    let full = stock(&t);
    assert!(pages(&t).is_empty());
    t.s.act(Act::Set(Setting::Stock, -1));
    t.frame();
    assert_eq!(stock(&t), full, "automatic uses two columns when names would not fit");

    t.s.act(Act::Set(Setting::Stock, -1));
    t.frame();
    assert_eq!(stock(&t).w, named.w);
    assert_eq!(pages(&t), [1]);
    all_inside(&t, size, "stock");
    let arrow_y = |t: &Table| t.s.spots.iter().find(|(_, act)| matches!(act, Act::StockPage(_))).unwrap().0.y;
    let y = arrow_y(&t);
    t.press(Act::StockPage(1));
    assert_eq!((t.s.stock_page, t.s.page), (1, 0));
    assert_eq!(pages(&t), [0, 2]);
    t.press(Act::StockPage(2));
    assert_eq!(pages(&t), [1]);
    assert_eq!(arrow_y(&t), y);
    t.press(Act::StockPage(1));
    t.press(Act::StockPage(0));
    assert_eq!(t.s.stock_page, 0);
    t.press(Act::StockPage(1));

    // After leaving an island rich in goods, the first rows must be visible again.
    t.s.world = World::plain(2);
    t.frame();
    assert_eq!(stock(&t), named);
    assert!(pages(&t).is_empty());
}

#[test]
fn every_plate_fits_into_every_window() {
    for size in [[800.0, 600.0], [1024.0, 768.0], [1920.0, 1080.0], [3840.0, 2160.0]] {
        let mut t = full(size);
        for larger in 0..6 {
            t.s.window = None;
            for group in 0..GROUPS.len() {
                t.s.group = Some(group);
                t.frame();
                all_inside(&t, size, &format!("group {group}, plates {larger}"));
            }
            for w in WINDOWS {
                t.s.act(Act::Open(w));
                for page in 0..3 {
                    t.s.page = page;
                    t.frame();
                    all_inside(&t, size, &format!("{w:?}, page {page}, plates {larger}"));
                }
                for ship in 0..if w == Window::Ships { 7 } else { 0 } {
                    t.s.act(Act::Ship(ship));
                    t.frame();
                    all_inside(&t, size, &format!("ship {ship}, plates {larger}"));
                }
                t.s.window = None;
            }
            t.s.act(Act::Set(Setting::Size, 1));
        }
    }
}

#[test]
fn the_island_tools_and_their_controls_fit_on_the_smallest_screen() {
    use libanysky::rules::{observatory, Command};
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    let w = &mut t.s.world;
    w.anywhere = true;
    w.stock = [150; libanysky::rules::goods::COUNT];
    let build = |w: &mut World, kind, x| {
        w.run(Command::Build { kind, x, y: 24, turn: 0 }).unwrap();
        w.field(x, 24).building - 1
    };
    let acre = build(w, Kind::Acre, 23);
    let tower = build(w, Kind::Observatory, 28);
    let shop = build(w, Kind::RepairShop, 32);
    w.advance(libanysky::rules::weather::DAY);
    t.frame();
    for pane in [Window::Seasons, Window::Paper, Window::Maintenance(u16::MAX)] {
        t.press(Act::Open(pane));
        assert_eq!(t.s.window, Some(pane));
        all_inside(&t, size, &format!("{pane:?}"));
        if pane == Window::Paper {
            t.press(Act::PaperColumn(1));
            assert_eq!(t.s.world.paper.column, 1);
        }
        t.press(Act::Close);
    }
    for (n, pane) in [(acre, Window::Crops(acre)), (tower, Window::Observatory(tower)), (shop, Window::Maintenance(shop))] {
        t.s.chosen = Some(n);
        t.frame();
        t.press(Act::Open(pane));
        assert_eq!(t.s.window, Some(pane));
        all_inside(&t, size, &format!("{pane:?}"));
        if n == acre {
            t.press(Act::Crop(acre, 1));
            assert_eq!(t.s.world.crop_status(acre).next, 1);
        } else if n == tower {
            t.press(Act::Do(Command::Telescope { building: tower, action: observatory::UPGRADE }));
            assert!(t.s.world.scope(tower).until > t.s.world.now);
        } else {
            t.press(Act::Repair(shop, 3));
            assert_eq!(t.s.world.repair_mode(shop), 1);
        }
        t.press(Act::Close);
    }
}

#[test]
fn the_tower_opens_the_right_research_page_and_upgrades_one_slot() {
    use libanysky::rules::{research::Topic, Command};
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    let w = &mut t.s.world;
    w.anywhere = true;
    w.stock = [150; libanysky::rules::goods::COUNT];
    w.run(Command::Build { kind: Kind::Drones, x: 32, y: 24, turn: 0 }).unwrap();
    let n = w.field(32, 24).building - 1;
    let known = w.known;
    w.known &= !(1 << Topic::DroneLift as u32);
    t.s.chosen = Some(n);
    t.frame();
    t.press(Act::Open(Window::Drones(n)));
    t.press(Act::ResearchAt(Topic::DroneLift));
    assert_eq!(t.s.window, Some(Window::Research));
    assert!(t.s.spots.iter().any(|s| s.1 == Act::Do(Command::Study(Topic::DroneLift))));
    t.press(Act::Close);
    t.s.world.known = known;
    t.s.chosen = Some(n);
    t.frame();
    t.press(Act::Open(Window::Drones(n)));
    all_inside(&t, size, "drone upgrades");
    t.press(Act::Do(Command::UpgradeDrone { building: n, slot: 1 }));
    let levels: Vec<_> = t.s.world.building(n).unwrap().carts.iter().map(|c| c.drone_level).collect();
    assert_eq!(levels, [1, 2, 1, 1]);
}

#[test]
fn the_yard_opens_research_and_its_own_upgrades_raise_the_preview_limit() {
    use libanysky::rules::{goods, island::index, land::BASE, research::Topic, Command};
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    let w = &mut t.s.world;
    w.anywhere = true;
    w.stock = [150; goods::COUNT];
    w.run(Command::Build { kind: Kind::Digger, x: 26, y: 35, turn: 0 }).unwrap();
    let n = w.field(26, 35).building - 1;
    w.known &= !(1 << Topic::Bucket as u32);
    t.s.chosen = Some(n);
    t.frame();
    t.press(Act::Open(Window::Digger(n)));
    all_inside(&t, size, "excavator yard");
    t.press(Act::ResearchAt(Topic::Bucket));
    assert!(t.s.spots.iter().any(|s| s.1 == Act::Do(Command::Study(Topic::Bucket))));
    t.press(Act::Close);
    t.s.world.known |= 1 << Topic::Bucket as u32;

    // Drag a strip of sky from a flat shore. The wheel must stop at the
    // installed level even though every model has been researched. Nothing
    // is left behind the strip, the mouse would point at its cliff.
    for x in 0..=43 {
        for y in 0..=29 {
            t.s.world.fields[index(x, y)].ground = Ground::Sky;
        }
    }
    t.s.world.fields[index(44, 28)].ground = Ground::Rock;
    for level in 1..=4 {
        t.s.chosen = Some(n);
        t.frame();
        t.press(Act::Open(Window::Digger(n)));
        if level > 1 {
            t.press(Act::Do(Command::UpgradeDigger(n)));
        }
        assert_eq!(t.s.world.building(n).unwrap().level, level);
        assert_eq!(t.s.spots.iter().any(|s| s.1 == Act::Do(Command::UpgradeDigger(n))), level < 4);
        t.press(Act::Close);
        t.s.chosen = None;
        t.s.tool = Some(Tool::Reclaim);
        t.frame();
        t.over(43, 28);
        t.s.input(Input::Press(Button::Left));
        t.over(28, 28);
        for _ in 0..20 {
            t.s.input(Input::Wheel(1.0));
        }
        let sketch = t.s.sketch().unwrap();
        let reach = 1 << level;
        assert_eq!(t.s.rise, reach);
        assert_eq!(sketch.why, None);
        assert_eq!(sketch.command, Command::Reclaim { from: [43, 28], to: [28, 28], rise: reach });
        let plan = t.s.world.reclaiming([43, 28], [28, 28], reach).unwrap();
        assert_eq!(plan.level, BASE + reach as u8);
        t.s.input(Input::Key(Key::Char('-'), true));
        t.s.input(Input::Key(Key::Char('-'), false));
        assert_eq!(t.s.rise, reach - 1);
        t.s.input(Input::Key(Key::Escape, true));
        t.s.input(Input::Key(Key::Escape, false));
        t.s.input(Input::Release(Button::Left));
        t.s.tool = None;
        assert!(t.s.world.digs.is_empty());
    }
}

#[test]
fn the_box_opens_its_delivered_issue_and_the_ad_finds_the_house() {
    use libanysky::rules::{goods, island::index, pleas::Plea, weather::DAY, Command};

    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    t.s.speed = 0;
    let w = &mut t.s.world;
    w.anywhere = true;
    w.stock = [100; goods::COUNT];
    for x in 22..=34 {
        for y in 24..=26 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    let build = |w: &mut World, kind, x, y| {
        w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
        w.field(x, y).building - 1
    };
    let boiler = build(w, Kind::Boiler, 22, 24);
    w.buildings[boiler as usize].as_mut().unwrap().has = [100, 100, 0];
    let press = build(w, Kind::Printworks, 25, 24);
    w.stock[libanysky::rules::Good::Cloth as usize] = 1;
    w.run(Command::Pipe { x: 24, y: 24 }).unwrap();
    for x in 27..=34 {
        w.run(Command::Road { x, y: 26 }).unwrap();
    }
    let reader = build(w, Kind::ReadingBox, 34, 25);
    let house = build(w, Kind::House, 32, 24);
    w.buildings[house as usize].as_mut().unwrap().people = 4;
    w.plea = Some(Plea { house, what: 1, until: DAY + 600_000 });
    let ad = w.paper_ad().unwrap();
    t.s.chosen = Some(press);
    t.frame();
    all_inside(&t, size, "printworks");
    t.press(Act::PaperPress);
    assert!(t.s.world.paper.press_on);
    t.press(Act::Open(Window::Paper));
    assert_eq!(t.s.window, Some(Window::Paper));
    t.press(Act::Close);
    t.s.world.advance(DAY + 60_000);
    t.s.chosen = Some(reader);
    t.frame();
    all_inside(&t, size, "reading box");
    t.press(Act::PaperHouse(ad));
    assert_eq!(t.s.chosen, Some(house));
    t.s.world.advance(DAY);
    t.s.chosen = Some(reader);
    t.frame();
    t.press(Act::BoxIssue(reader));
    assert_eq!((t.s.window, t.s.page), (Some(Window::Paper), 1));
}

#[test]
fn the_newspaper_crank_and_lens_work_with_the_mouse() {
    use libanysky::rules::weather::DAY;

    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    let settle = |t: &mut Table| {
        // A change takes a second and a half.
        for _ in 0..7 {
            t.s.frame(&mut t.gl, &mut Blank, 0.25);
        }
    };

    // A single plate still lets the reader turn through the columns.
    t.s.world.advance(DAY);
    t.frame();
    t.press(Act::Open(Window::Paper));
    assert_eq!(t.s.world.paper.issues().count(), 1);
    assert!(t.s.spots.iter().any(|s| matches!(s.1, Act::PaperScene(..))));
    t.press(Act::PaperCrank);
    t.s.frame(&mut t.gl, &mut Blank, 0.15);
    assert!(!t.s.spots.iter().any(|s| matches!(s.1, Act::PaperScene(..) | Act::PaperLens(_))));
    let (crank, _) = *t.s.spots.iter().rev().find(|s| s.1 == Act::PaperCrank).unwrap();
    let (hint, _) = t.s.spots.iter().find(|(a, act)| *act == Act::Nothing && a.y == crank.y + crank.h)
        .expect("the crank shows its tooltip while the plate turns");
    assert!(hint.x >= 0.0 && hint.x + hint.w <= size[0] && hint.y + hint.h <= size[1]);
    settle(&mut t);
    assert_eq!((t.s.page, t.s.world.paper.column), (0, 1));
    assert!(t.s.spots.iter().any(|s| matches!(s.1, Act::PaperScene(..))));

    for article in 0..3 {
        t.press(Act::PaperLens(article));
        settle(&mut t);
        assert_eq!(t.s.press.lens, Some(article));
        all_inside(&t, size, "newspaper lens");
        t.press(Act::PaperLens(article));
        settle(&mut t);
        assert_eq!(t.s.press.lens, None);
    }

    t.press(Act::Close);
    t.s.world.advance(2 * DAY);
    t.frame();
    t.press(Act::Open(Window::Paper));
    let count = t.s.world.paper.issues().count();
    assert!(count >= 3);
    let x = crank.x + crank.w / 2.0;
    let y = crank.y + crank.h / 2.0;
    t.s.input(Input::Move(x, y));
    t.s.input(Input::Press(Button::Left));
    t.s.input(Input::Move(x, y - 54.0));
    t.frame();
    assert_eq!(t.s.page, 0, "the plate changes only on release");
    t.s.input(Input::Release(Button::Left));
    settle(&mut t);
    assert_eq!(t.s.page, count - 1, "backward from the newest plate");
    t.press(Act::PaperCrank);
    settle(&mut t);
    assert_eq!(t.s.page, 0, "forward from the oldest plate");
    t.press(Act::Page(1));
    settle(&mut t);
    assert_eq!(t.s.page, 1);
}

#[test]
fn turning_the_reader_keeps_the_camera_still_and_the_plate_clickable() {
    use libanysky::rules::weather::DAY;

    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    t.s.world.advance(3 * DAY);
    t.frame();
    t.press(Act::Open(Window::Paper));
    let camera = t.s.cam.goal;
    let yaw = t.s.press.yaw;
    t.s.input(Input::Move(400.0, 300.0));
    t.s.input(Input::Press(Button::Right));
    t.s.input(Input::Move(560.0, 330.0));
    t.frame();
    t.s.input(Input::Release(Button::Right));
    t.frame();
    assert_eq!(t.s.window, Some(Window::Paper));
    assert_ne!(t.s.press.yaw, yaw);
    assert_eq!(t.s.cam.goal, camera);
    all_inside(&t, size, "turned newspaper");

    // Resolve each click against the current projected controls.
    t.press(Act::PaperCrank);
    let settle = |t: &mut Table| {
        // A change takes a second and a half.
        for _ in 0..7 {
            t.s.frame(&mut t.gl, &mut Blank, 0.25);
        }
    };
    settle(&mut t);
    assert_eq!(t.s.page, 1);
    t.press(Act::PaperColumn(2));
    settle(&mut t);
    assert_eq!(t.s.world.paper.column, 2);
    t.press(Act::PaperLens(2));
    settle(&mut t);
    assert_eq!(t.s.press.lens, Some(2));
    t.press(Act::PaperLens(2));
    settle(&mut t);
    assert_eq!(t.s.press.lens, None);
    t.press(Act::Close);
    assert_eq!(t.s.window, None);
    assert_eq!(t.s.cam.goal, camera);
}

#[test]
fn the_plate_of_every_building() {
    let size = [800.0, 600.0];
    let mut t = full(size);
    for kind in kinds::ALL.into_iter().filter(|k| *k != Kind::Heart) {
        // Not where they belong, only to look at their plate.
        let n = t.s.world.all().find(|(_, b)| b.kind != Kind::Heart).unwrap().0;
        let mut b = libanysky::rules::world::Building::new(kind, 40, 30, 0);
        b.level = 4;
        if kind == Kind::House {
            b.people = 28;
            t.s.world.plea = Some(libanysky::rules::pleas::Plea { house: n, what: 7, until: u64::MAX });
        }
        t.s.world.buildings[n as usize] = Some(b);
        t.s.chosen = Some(n);
        t.s.window = None;
        t.frame();
        assert!(t.s.spots.iter().any(|s| s.1 == Act::Remove), "{kind:?}");
        all_inside(&t, size, &format!("{kind:?}"));
    }
}

/// A folder that several sessions can use, one after the other, and that can be full.
#[derive(Clone, Default)]
struct Drawer(std::rc::Rc<std::cell::RefCell<Pocket>>, std::rc::Rc<std::cell::Cell<bool>>, Option<Vec<u8>>);
impl Folder for Drawer {
    fn list(&mut self) -> Vec<String> { self.0.borrow_mut().list() }
    fn read(&mut self, n: &str) -> Option<Vec<u8>> { self.0.borrow_mut().read(n) }
    fn write(&mut self, n: &str, d: &[u8]) -> bool {
        // A full disk takes the beginning.
        if self.1.get() {
            self.0.borrow_mut().write(n, &d[..d.len() / 2]);
            return false;
        }
        self.0.borrow_mut().write(n, d)
    }
    fn rename(&mut self, a: &str, b: &str) -> bool { self.0.borrow_mut().rename(a, b) }
    fn remove(&mut self, n: &str) -> bool { self.0.borrow_mut().remove(n) }
    fn now(&self) -> u64 { self.0.borrow().time }
    fn first(&mut self) -> Option<(u64, Vec<u8>)> { Some((50, self.2.clone()?)) }
}

fn open(d: &Drawer) -> Table {
    let mut gl = Blind::default();
    let s = Session::open(Box::new(d.clone()), &mut gl, &mut Blank, [1280.0, 800.0]);
    let mut t = Table { gl, s };
    t.frame();
    t
}

#[test]
fn from_the_start_screen_into_a_game_and_back() {
    let d = Drawer::default();
    d.0.borrow_mut().time = 1000;
    let mut t = open(&d);
    assert!(t.s.title && t.s.world.count(Kind::House) > 3, "a town lies behind the start screen");
    t.press(Act::Open(Window::New));
    // The proposal makes room for the first letter.
    "Zum Öl§fass€".chars().for_each(|c| t.s.input(Input::Text(c)));
    t.s.input(Input::Key(Key::Back, true));
    // Letters are no orders while a name is written.
    t.s.input(Input::Key(Key::Char('f'), true));
    let sky = t.s.sky;
    t.press(Act::Begin);
    assert_eq!((t.s.title, t.s.name.as_str(), t.s.world.seed), (false, "Zum Ölfas", sky));
    for _ in 0..200 {
        t.frame();
    }
    t.s.world.crowns = 4321;
    let time = t.s.world.now;
    // The time stands still in the menu.
    t.s.input(Input::Key(Key::Char('f'), false));
    t.s.input(Input::Key(Key::Escape, true));
    t.frame();
    assert_eq!((t.s.window, t.s.world.now), (Some(Window::Menu), time));
    t.press(Act::Leave(Leave::Title));
    assert!(t.s.title);
    t.press(Act::Leave(Leave::Quit));
    assert!(t.s.quit);

    d.0.borrow_mut().time = 1030;
    let mut t = open(&d);
    t.press(Act::Continue);
    assert_eq!((t.s.world.crowns, t.s.name.as_str()), (4321, "Zum Ölfas"));
    assert!((time + 30_000..time + 31_000).contains(&t.s.world.now), "the works ran on for half a minute");
    // Another one beside it, then back to the first.
    let first = t.s.game;
    t.s.act(Act::Open(Window::New));
    t.s.act(Act::Begin);
    assert_ne!(t.s.game, first);
    t.s.act(Act::Open(Window::Saves));
    t.frame();
    assert_eq!(t.s.shelf.cards.len(), 2);
    t.press(Act::Row(first.unwrap()));
    t.press(Act::Load);
    assert_eq!((t.s.game, t.s.world.crowns), (first, 4321));
    // The one that runs cannot be deleted, the other one can.
    t.s.act(Act::Open(Window::Saves));
    t.s.act(Act::Delete);
    assert_eq!(t.s.window, Some(Window::Saves));
    let other = t.s.shelf.cards.iter().map(|c| c.id).find(|c| Some(*c) != first).unwrap();
    t.s.row = Some(other);
    t.frame();
    t.press(Act::Delete);
    t.press(Act::Sure(Sure::Delete(other)));
    assert_eq!(t.s.shelf.cards.iter().map(|c| c.id).collect::<Vec<_>>(), [first.unwrap()]);
    t.s.act(Act::Row(first.unwrap()));
    t.s.act(Act::Rename);
    t.s.field = "Neu".into();
    t.s.act(Act::Named);
    assert_eq!((t.s.name.as_str(), t.s.shelf.cards[0].name.as_str()), ("Neu", "Neu"));
}

#[test]
fn the_hidden_word_opens_a_game_with_everything() {
    let d = Drawer::default();
    let mut t = open(&d);
    let word = |t: &mut Table, text: &str| text.chars().for_each(|c| t.s.input(Input::Chord(c)));
    // Without Alt, or with something in between, nothing happens.
    "anysky".chars().for_each(|c| t.s.input(Input::Text(c)));
    word(&mut t, "anyxsky");
    assert!(t.s.title && t.s.shelf.cards.is_empty());
    // A wrong beginning and a key that is held long do no harm.
    word(&mut t, "ananyyysky");
    assert_eq!((t.s.title, t.s.name.as_str(), t.s.world.isles.len()), (false, "anysky", 9));
    for _ in 0..3 {
        t.frame();
    }
    // In a game the word means nothing.
    let game = t.s.game;
    word(&mut t, "anysky");
    assert_eq!((t.s.game, t.s.shelf.cards.len()), (game, 1));
    t.s.world.crowns = 77;
    t.s.act(Act::Leave(Leave::Title));
    // The next one is another game, the first stays as it was left.
    word(&mut t, "anysky");
    assert_eq!((t.s.name.as_str(), t.s.shelf.cards.len()), ("anysky 2", 2));
    assert_eq!(t.s.shelf.load(game.unwrap()).unwrap().0.crowns, 77);
}

#[test]
fn a_full_or_damaged_disk_loses_nothing() {
    let d = Drawer::default();
    d.0.borrow_mut().time = 1000;
    let mut t = open(&d);
    t.s.act(Act::Open(Window::New));
    t.s.act(Act::Begin);
    let id = t.s.game.unwrap();
    t.s.world.crowns = 777;
    assert!(t.s.keep());
    d.1.set(true);
    t.s.world.crowns = 888;
    t.s.act(Act::Leave(Leave::Title));
    assert_eq!((t.s.title, t.s.window), (false, Some(Window::Sure(Sure::Leave(Leave::Title)))), "asks first");
    d.1.set(false);
    // What was there before can still be read.
    assert_eq!(Shelf::new(Box::new(d.clone())).load(id).unwrap().0.crowns, 777);
    // If the newest is damaged, the one before it is taken.
    assert!(t.s.keep());
    d.0.borrow_mut().files.insert(format!("{id}.anysky"), b"rubbish".to_vec());
    let mut shelf = Shelf::new(Box::new(d.clone()));
    shelf.look();
    assert!(!shelf.cards[0].broken);
    assert_eq!(shelf.load(id).unwrap().0.crowns, 777);
    // Without both it is shown and left alone.
    d.0.borrow_mut().files.remove(&format!("{id}.old"));
    let mut t = open(&d);
    assert!(t.s.shelf.cards[0].broken && !t.s.spots.iter().any(|s| s.1 == Act::Continue));
    t.s.act(Act::Row(id));
    t.s.act(Act::Load);
    assert!(t.s.title);
    t.s.act(Act::Open(Window::New));
    t.s.act(Act::Begin);
    assert_eq!(d.0.borrow_mut().read(&format!("{id}.anysky")).unwrap(), b"rubbish");
}

#[test]
fn the_first_island_moves_in_once() {
    let mut w = World::plain(9);
    w.crowns = 999;
    let d = Drawer(Default::default(), Default::default(), Some(save::write(&mut w)));
    d.0.borrow_mut().time = 60;
    let mut t = open(&d);
    assert_eq!(t.s.shelf.cards.len(), 1);
    t.press(Act::Continue);
    assert_eq!((t.s.world.crowns, t.s.world.now / 100), (999, 100));
    let id = t.s.game.unwrap();
    t.s.act(Act::Leave(Leave::Title));
    t.s.act(Act::Row(id));
    t.s.act(Act::Sure(Sure::Delete(id)));
    assert_eq!(open(&d).s.shelf.cards.len(), 0, "deleted is deleted");
}

#[test]
fn settings_stay_and_strange_ones_do_no_harm() {
    use libanysky::play::settings::Settings;
    let d = Drawer::default();
    let mut t = open(&d);
    t.press(Act::Open(Window::Settings));
    t.press(Act::Set(Setting::Music, 1));
    assert_eq!(t.s.settings.get(Setting::Stock), 0);
    t.press(Act::Set(Setting::Stock, 1));
    assert_eq!(t.s.settings.get(Setting::Stock), 1);
    t.press(Act::Set(Setting::Stock, 1));
    assert_eq!(t.s.settings.get(Setting::Stock), 2);
    t.s.act(Act::Set(Setting::Size, 2));
    t.frame();
    assert_eq!(t.s.scale, 1.25);
    assert_eq!(open(&d).s.settings, t.s.settings);
    let odd = Settings::read("sound=3\nmusic=99\nsize=-1\n=\nfuture=7\nspeed\nkeep=2=2");
    assert_eq!((odd.get(Setting::Sound), odd.get(Setting::Music), odd.get(Setting::Size)), (3, 4, 0));
}

#[test]
fn all_buildings_in_one_list() {
    use libanysky::play::plants::{ALL, OFF, ROWS, TROUBLE};
    use libanysky::rules::Command;
    let mut t = Table::new([800.0, 600.0]);
    t.s.world.anywhere = true;
    for i in 0..12 {
        t.s.world.stock = [100; libanysky::rules::goods::COUNT];
        let _ = t.s.world.run(Command::Build { kind: Kind::Condenser, x: 22 + i % 6 * 3, y: 22 + i / 6 * 3, turn: 0 });
    }
    let count = t.s.world.all().count();
    assert!(count > ROWS + 2);
    t.s.input(Input::Key(Key::Char('g'), true));
    t.frame();
    assert_eq!(t.s.listed(ALL).len(), count);
    let shown = |t: &Table| t.s.spots.iter().filter_map(|s| if let Act::GoTo(n) = s.1 { Some(n) } else { None }).collect::<Vec<_>>();
    assert_eq!(shown(&t).len(), ROWS);

    // The wheel moves the list to its end and not the camera.
    let far = t.s.cam.goal.3;
    let row = t.s.spots.iter().find(|s| matches!(s.1, Act::GoTo(_))).unwrap().0;
    t.s.input(Input::Move(row.x + 5.0, row.y + 5.0));
    (0..50).for_each(|_| t.s.input(Input::Wheel(-1.0)));
    t.frame();
    assert_eq!((t.s.cam.goal.3, shown(&t)), (far, t.s.listed(ALL)[count - ROWS..].to_vec()));

    let on = |t: &Table, n: u16| t.s.world.building(n).unwrap().on;
    let n = t.s.spots.iter().find_map(|s| if let Act::Do(Command::Switch { building: n }) = s.1 { Some(n) } else { None }).unwrap();
    t.press(Act::Do(Command::Switch { building: n }));
    assert!(!on(&t, n) && t.s.window == Some(Window::Plants));
    assert_eq!(t.s.listed(OFF), [n]);
    assert!(!t.s.listed(TROUBLE).contains(&n), "what is off on purpose is no trouble");

    // Supply holds the condensers.
    t.press(Act::Do(Command::Switch { building: n }));
    t.press(Act::Filter(4));
    t.press(Act::SwitchListed(false));
    assert!(t.s.listed(4).iter().all(|n| !on(&t, *n)) && on(&t, 1), "only what is in the list");
    t.press(Act::SwitchListed(true));
    assert!(t.s.listed(OFF).is_empty());
    let n = shown(&t)[0];
    t.press(Act::GoTo(n));
    assert_eq!((t.s.chosen, t.s.window), (Some(n), None));
}

#[test]
fn the_filters_of_the_building_list_stay_in_their_window() {
    use libanysky::play::plants::FILTERS;
    use libanysky::words::Tongue;
    for size in [[800.0, 600.0], [1920.0, 1080.0], [2560.0, 1440.0]] {
        for tongue in [Tongue::German, Tongue::English] {
            let mut t = full(size);
            t.s.tongue = tongue;
            t.s.act(Act::Open(Window::Plants));
            t.frame();
            let filters: Vec<_> = t.s.spots.iter().filter(|s| matches!(s.1, Act::Filter(_))).map(|s| s.0).collect();
            assert_eq!(filters.len(), FILTERS);
            let first = filters[0];
            // The window is the last plate below the filters.
            let at = t.s.spots.iter().position(|s| matches!(s.1, Act::Filter(_))).unwrap();
            let window = t.s.spots[..at].iter().rev().find(|s| s.1 == Act::Nothing).unwrap().0;
            let right = window.x + window.w - (first.x - window.x);
            let row = t.s.spots.iter().find(|s| matches!(s.1, Act::GoTo(_))).unwrap().0;
            for a in filters {
                assert!(a.x + a.w <= right + 1.0, "{a:?} leaves {window:?} in {size:?}, {tongue:?}");
                assert!(a.y + a.h <= row.y, "{a:?} covers the rows in {size:?}");
            }
            all_inside(&t, size, "the list of buildings");
        }
    }
}

#[test]
fn houses_that_go_without_something_are_shown() {
    use libanysky::rules::mood::Lack;
    use libanysky::rules::Command;
    for size in [[800.0, 600.0], [1920.0, 1080.0]] {
        let mut t = Table::new(size);
        t.s.world.anywhere = true;
        for (kind, x, y) in [(Kind::House, 22, 22), (Kind::House, 40, 40), (Kind::House, 40, 22), (Kind::Smith, 25, 22)] {
            t.s.world.stock = [100; libanysky::rules::goods::COUNT];
            for (px, py) in [(x, y), (x + 3, y), (x, y + 3), (x + 3, y + 3)] {
                let _ = t.s.world.run(Command::Platform { x: px, y: py });
                t.s.world.stock = [100; libanysky::rules::goods::COUNT];
            }
            t.s.world.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
        }
        t.s.world.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::House).for_each(|b| (b.people, b.content, b.quarter) = (5, 0xff, 0xfe));
        let quiet = Lack::Comfort(0);
        let list = t.s.world.lacking(quiet);
        assert!(list.len() >= 3);
        t.s.speed = 0;
        t.s.act(Act::Open(Window::Homes));
        t.frame();
        t.press(Act::Seek(Some(quiet)));
        assert_eq!((t.s.window, t.s.sought), (None, Some(quiet)));
        (0..60).for_each(|_| t.frame());
        all_inside(&t, size, "while houses are marked");
        for n in &list {
            assert!(t.s.spots.iter().any(|s| s.1 == Act::GoTo(*n)), "house {n} is not in the picture");
        }
        // One of them, and all are still marked.
        t.press(Act::GoTo(list[0]));
        assert_eq!((t.s.chosen, t.s.sought), (Some(list[0]), Some(quiet)));
        // Escape takes one step back after the other, the menu comes last.
        for (chosen, sought, window) in [(None, Some(quiet), None), (None, None, None), (None, None, Some(Window::Menu))] {
            t.s.input(Input::Key(Key::Escape, true));
            t.s.input(Input::Key(Key::Escape, false));
            assert_eq!((t.s.chosen, t.s.sought, t.s.window), (chosen, sought, window));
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
            _ => Input::Key([Key::Tab, Key::Escape, Key::Left, Key::Down, Key::Char('3'), Key::Enter][next(6) as usize], next(2) == 0),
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

#[test]
fn a_flight_to_another_isle() {
    use libanysky::rules::sites::Site;
    let mut t = Table::new([1280.0, 800.0]);
    for site in [Site::Spring, Site::Orbit] {
        let mut isle = libanysky::rules::sites::Isle::default();
        (isle.site, isle.fields) = (site, site.ground(1));
        t.s.world.isles.push(isle);
    }
    let home = libanysky::view::camera::Camera::new().goal;
    // There by ship, up by rocket, down again, and once in a hurry.
    for (to, signal) in [(1, false), (2, true), (0, false)] {
        t.s.signal = signal;
        let before = t.s.world.here;
        t.s.act(Act::Visit(to));
        assert!(t.s.sails() && t.s.world.here == before, "exchanged in plain sight");
        let mut pictures = 0;
        while t.s.sails() {
            t.frame();
            pictures += 1;
            assert!(pictures < 400, "never arrives");
            assert!(!t.s.sails() || t.s.spots.is_empty(), "something to press on the way");
        }
        assert!(pictures > 100);
        assert_eq!((t.s.world.here, t.s.cam.goal), (to, home));
        t.frame();
        assert!(!t.s.spots.is_empty());
    }
    t.s.act(Act::Visit(1));
    t.frame();
    t.click();
    assert!(!t.s.sails() && t.s.world.here == 1 && t.s.chosen.is_none());
    // Where one already is there is nowhere to fly.
    t.s.act(Act::Visit(1));
    assert!(!t.s.sails());
}

/// How loud the next seconds are.
fn heard(t: &mut Table, seconds: f32) -> f64 {
    let mut all = Vec::new();
    for _ in 0..(seconds / 0.02) as usize {
        t.frame();
        let mut part = [0i16; 1920];
        t.s.sound.fill(&mut part);
        all.extend(part);
    }
    (all.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / all.len() as f64).sqrt()
}

#[test]
fn a_click_lets_one_listen_inside() {
    let mut t = Table::new([1280.0, 800.0]);
    t.s.settings = Settings::read("music=0\n");
    t.s.world.stock = [100; libanysky::rules::goods::COUNT];
    t.s.tool = Some(Tool::Build(Kind::ClockColumn));
    t.over(28, 32);
    t.click();
    t.s.tool = None;
    let before = heard(&mut t, 4.0).min(heard(&mut t, 4.0));
    t.over(28, 32);
    t.click();
    assert!(t.s.chosen.is_some());
    heard(&mut t, 1.0);
    let inside = heard(&mut t, 4.0);
    assert!(inside > before * 1.5, "{before} and {inside}");
    t.s.chosen = None;
    heard(&mut t, 2.0);
    let after = heard(&mut t, 4.0);
    assert!(after < inside * 0.7, "{inside} and {after}");
}

#[test]
fn the_music_fades_on_the_way_to_another_isle() {
    use libanysky::rules::sites::{Isle, Site};
    let mut t = Table::new([1280.0, 800.0]);
    let mut isle = Isle::default();
    (isle.site, isle.fields) = (Site::Spring, Site::Spring.ground(1));
    t.s.world.isles.push(isle);
    t.s.settings = Settings::read("sound=0\n");
    heard(&mut t, 12.0);
    let home = heard(&mut t, 4.0);
    t.s.act(Act::Visit(1));
    heard(&mut t, 1.15);
    let clouds = heard(&mut t, 0.3);
    assert!(t.s.sails() && t.s.world.here == 0 && clouds < home * 0.2, "{home} and {clouds}");
    heard(&mut t, 4.0);
    let spring = heard(&mut t, 8.0);
    assert!(t.s.world.here == 1 && spring > home * 0.3, "{home} and {spring}");
}

#[test]
fn games_go_out_and_come_back_in() {
    use libanysky::play::parcel::{Parcel, Reply};
    let (here, there) = (Drawer::default(), Drawer::default());
    here.0.borrow_mut().time = 5000;
    there.0.borrow_mut().time = 1000;
    let mut t = open(&here);
    t.s.act(Act::Open(Window::New));
    t.s.act(Act::Begin);
    (t.s.name, t.s.world.crowns) = ("Dampf/..: Öl".into(), 4711);
    t.s.act(Act::Open(Window::Saves));
    t.s.act(Act::Row(t.s.game.unwrap()));
    t.frame();
    t.press(Act::Export);
    let Some(Parcel::Send { name, data }) = t.s.parcel.take() else { panic!("nothing to send") };
    assert_eq!(name, "Dampf---- Öl.anysky");
    // One file after the other.
    t.press(Act::Import);
    assert!(t.s.parcel.is_none());
    t.s.arrived(Reply::Sent(name));

    // Into an empty folder, from the start screen, twice, on a clock that is behind.
    let mut t = open(&there);
    t.press(Act::Open(Window::Saves));
    for name in ["Dampf/..: Öl", "Dampf/..: Öl 2"] {
        t.press(Act::Import);
        assert_eq!(t.s.parcel.take(), Some(Parcel::Fetch));
        // Files put there by hand meanwhile are not overwritten.
        there.0.borrow_mut().files.insert("7.anysky".into(), b"mine".to_vec());
        t.s.arrived(Reply::Fetched(data.clone()));
        t.frame();
        let card = t.s.shelf.cards.iter().find(|c| Some(c.id) == t.s.row).unwrap();
        assert_eq!((card.name.as_str(), card.stamp, card.crowns), (name, 1000, 4711));
        assert_eq!(there.0.borrow_mut().read("7.anysky").unwrap(), b"mine");
    }
    t.press(Act::Load);
    assert_eq!(t.s.world.crowns, 4711);

    // Whatever is no whole game changes nothing.
    let before = there.0.borrow().files.clone();
    let mut bent = data.clone();
    *bent.last_mut().unwrap() ^= 1;
    for bad in [&data[..0], &data[..20], &data[..data.len() - 1], &bent[..], b"rubbish"] {
        t.s.act(Act::Import);
        t.s.parcel = None;
        t.s.arrived(Reply::Fetched(bad.to_vec()));
    }
    assert_eq!(there.0.borrow().files, before);
    there.1.set(true);
    t.s.arrived(Reply::Fetched(data));
    there.1.set(false);
    assert_eq!(there.0.borrow().files, before, "a full disk");
}

#[test]
fn the_way_is_heard_and_ends_on_arrival() {
    use libanysky::rules::sites::{Isle, Site};
    let flight = |site: Site| {
        let mut t = Table::new([1280.0, 800.0]);
        let mut isle = Isle::default();
        (isle.site, isle.fields) = (site, site.ground(1));
        t.s.world.isles.push(isle);
        t.s.settings = Settings::read("music=0\nsound=10\n");
        let before = heard(&mut t, 4.0);
        t.s.act(Act::Visit(1));
        heard(&mut t, 0.8);
        let away = heard(&mut t, 1.4);
        assert!(t.s.sails());
        heard(&mut t, 7.0);
        assert!(!t.s.sails());
        (before, away, heard(&mut t, 4.0))
    };
    let (before, away, after) = flight(Site::Glass);
    assert!(away > before * 2.0 && away > after * 2.0, "{before}, {away}, {after}");
    flight(Site::Orbit);
}

#[test]
fn the_newspaper_machine_is_worked_by_its_own_parts() {
    for size in [[1280.0, 800.0], [800.0, 600.0]] {
        let mut t = Table::new(size);
        t.s.act(Act::Open(Window::Paper));
        // Shadows and reflections first, then the plate lies still.
        (0..60).for_each(|_| t.frame());
        assert_eq!(t.s.world.paper.column, 0);
        // The tubes stand for the columns.
        for n in [2, 1, 0] {
            t.press(Act::PaperColumn(n));
            assert_eq!(t.s.world.paper.column, n, "tube {n} at {size:?}");
            // Nothing on the plate can be hit while it is up.
            assert!(!t.s.spots.iter().any(|s| matches!(s.1, Act::PaperScene(..) | Act::PaperLens(_))));
            (0..90).for_each(|_| t.frame());
        }
        // A click on the crank is one plate on, a pull upwards one back.
        t.press(Act::PaperCrank);
        assert_eq!(t.s.world.paper.column, 1);
        (0..90).for_each(|_| t.frame());
        let (a, _) = *t.s.spots.iter().find(|s| s.1 == Act::PaperCrank).unwrap();
        let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        t.s.input(Input::Move(x, y));
        t.s.input(Input::Press(Button::Left));
        t.frame();
        t.s.input(Input::Move(x, y - 60.0));
        t.frame();
        t.s.input(Input::Release(Button::Left));
        assert_eq!(t.s.world.paper.column, 0);
        (0..90).for_each(|_| t.frame());
        // The glass swings in and out again, also while the machine is turned.
        t.s.press.yaw = 0.4;
        t.frame();
        t.press(Act::PaperLens(2));
        assert_eq!(t.s.press.lens, Some(2));
        (0..20).for_each(|_| t.frame());
        t.press(Act::PaperLens(2));
        assert_eq!(t.s.press.lens, None);
        t.press(Act::PaperTitle);
        assert_eq!(t.s.window, Some(Window::Name));
    }
}

#[test]
fn whoever_goes_on_cranking_finds_the_plate_up() {
    use libanysky::rules::weather::DAY;

    let mut t = Table::new([1280.0, 800.0]);
    t.s.world.advance(4 * DAY);
    t.frame();
    t.press(Act::Open(Window::Paper));
    assert!(t.s.world.paper.issues().count() >= 4);
    t.press(Act::PaperCrank);
    let begun = t.s.press.turn.unwrap().0;
    (0..25).for_each(|_| t.frame());
    // It goes on from the open machine: part of the way is done already.
    t.press(Act::PaperCrank);
    let again = t.s.press.turn.unwrap().0;
    assert!(again > begun && again < t.s.clock - 0.2, "{begun} {again} {}", t.s.clock);
    assert_eq!(t.s.page, 2);
    assert!(!t.s.spots.iter().any(|s| matches!(s.1, Act::PaperLens(_))));
    (0..90).for_each(|_| t.frame());
    assert!(t.s.spots.iter().any(|s| matches!(s.1, Act::PaperLens(_))));
}

#[test]
fn a_click_sends_the_dowser_and_a_line_from_the_vein_orders_pump_and_bed() {
    use libanysky::rules::{goods, island::index, research::TOPICS, springs::Vein, Command};

    let mut t = Table::new([1280.0, 800.0]);
    t.s.speed = 0;
    let w = &mut t.s.world;
    (w.known, w.crowns, w.stock, w.anywhere) = ((1 << TOPICS.len()) - 1, 100_000, [500; goods::COUNT], true);
    for y in 10..30 {
        for x in 20..46 {
            let f = &mut w.fields[index(x, y)];
            if f.building == 0 {
                (f.ground, f.top, f.above) = (if x < 44 { Ground::Rock } else { Ground::Sky }, Top::Free, 0);
            }
        }
    }
    for (kind, x) in [(Kind::Digger, 21), (Kind::Dredger, 26)] {
        w.run(Command::Build { kind, x, y: 11, turn: 0 }).unwrap();
    }
    w.springs.veins = vec![Vein { at: index(36, 22) as u16, gives: 60, found: true }];
    t.s.cam.goal = ([34.0, 0.0, 22.0], 0.0, 0.9, 22.0);
    (t.s.cam.at, t.s.cam.turn, t.s.cam.tilt, t.s.cam.far) = t.s.cam.goal;
    t.s.tool = Some(Tool::Dowse);
    t.frame();
    t.over(30, 18);
    t.s.input(Input::Press(Button::Left));
    assert!(t.s.world.springs.walk.is_none(), "only when the button comes up");
    t.s.input(Input::Release(Button::Left));
    assert!(t.s.world.springs.walk.is_some());

    t.s.tool = Some(Tool::Build(Kind::BeamPump));
    // Beside the vein is close enough, and nothing happens before the release.
    t.over(37, 23);
    t.s.input(Input::Press(Button::Left));
    t.over(43, 25);
    let sketch = t.s.sketch().unwrap();
    assert_eq!((sketch.command, sketch.why), (Command::Bore { x: 35, y: 21, to: [43, 25] }, None));
    assert!(t.s.ghost().is_some_and(|g| g.fits && g.kind == Some(Kind::BeamPump)));
    t.frame();
    t.s.input(Input::Release(Button::Left));
    assert_eq!((t.s.world.count(Kind::BeamPump), t.s.world.digs.len()), (1, 2));
}

#[test]
fn the_map_of_the_town_office_calls_the_sweepers_and_builds_the_town_hall() {
    use libanysky::rules::{goods, Command};
    for size in [[800.0, 600.0], [1920.0, 1080.0]] {
        let mut t = Table::new(size);
        let w = &mut t.s.world;
        w.anywhere = true;
        w.stock = [150; goods::COUNT];
        w.crowns = 5000;
        w.run(Command::Build { kind: Kind::Council, x: 26, y: 35, turn: 0 }).unwrap();
        let n = w.field(26, 35).building - 1;
        t.s.chosen = Some(n);
        t.frame();
        t.press(Act::Open(Window::Town(n)));
        all_inside(&t, size, "departments");
        t.press(Act::Open(Window::Council(n)));
        all_inside(&t, size, "town office");
        let sweeps: Vec<Act> = t.s.spots.iter().map(|s| s.1).filter(|a| matches!(a, Act::Do(Command::Sweep { .. }))).collect();
        assert!(sweeps.len() > 30 && t.s.world.preferred().is_none());
        let Act::Do(Command::Sweep { x, y }) = sweeps[sweeps.len() / 2] else { unreachable!() };
        t.press(sweeps[sweeps.len() / 2]);
        assert_eq!(t.s.world.preferred().map(|p| p.0), Some([x, y]));
        t.press(Act::Do(Command::UpgradeCouncil(n)));
        assert_eq!(t.s.world.building(n).unwrap().level, 2);
        assert!(!t.s.spots.iter().any(|s| s.1 == Act::Do(Command::UpgradeCouncil(n))));
        all_inside(&t, size, "town hall");
    }
}

#[test]
fn a_project_is_planned_moved_and_called_off_in_the_town_office() {
    use libanysky::rules::projects::Project;
    use libanysky::rules::{goods, Command};
    for size in [[800.0, 600.0], [1920.0, 1080.0]] {
        let mut t = Table::new(size);
        let w = &mut t.s.world;
        w.anywhere = true;
        w.stock = [150; goods::COUNT];
        w.run(Command::Build { kind: Kind::Council, x: 26, y: 35, turn: 0 }).unwrap();
        w.run(Command::Build { kind: Kind::Depot, x: 32, y: 24, turn: 0 }).unwrap();
        let (n, new) = (w.field(26, 35).building - 1, w.field(32, 24).building - 1);
        let old = w.all().find(|(_, b)| b.kind == Kind::Depot).unwrap().0;
        assert_ne!(old, new);
        t.s.chosen = Some(n);
        t.frame();
        t.press(Act::Open(Window::Town(n)));
        t.press(Act::Open(Window::Projects(n)));
        for what in 0..5 {
            t.press(Act::Project(what));
            all_inside(&t, size, "a project");
        }
        t.press(Act::Do(Command::Plan(Project::Watch(old))));
        assert_eq!(t.s.world.projects.planned[0], Some(Project::Watch(old)));
        // The button is gone, so a double click finds nothing.
        assert!(!t.s.spots.iter().any(|s| s.1 == Act::Do(Command::Plan(Project::Watch(old)))));
        t.press(Act::Aim(1));
        t.press(Act::Do(Command::Plan(Project::Watch(new))));
        assert_eq!(t.s.world.projects.planned, [Some(Project::Watch(new)), None]);
        all_inside(&t, size, "a planned project");
        t.press(Act::Do(Command::DropPlan(4)));
        assert_eq!(t.s.world.projects.planned, [None; 2]);
        // The books, before and after the first year.
        for _ in 0..2 {
            for page in [Window::Services(n), Window::Purse(n), Window::Annual(n), Window::Town(n), Window::Health] {
                t.press(Act::Open(page));
                all_inside(&t, size, "the books");
            }
            t.s.window = Some(Window::Town(n));
            t.frame();
            for page in [Window::Security(None), Window::Security(Some(old))] {
                t.press(Act::Open(page));
                all_inside(&t, size, "the watch");
            }
            t.s.world.advance(4 * 600_000);
            t.s.window = Some(Window::Town(n));
            t.frame();
        }
    }
}

#[test]
fn the_map_of_the_watch_puts_depots_on_a_tour() {
    use libanysky::rules::{goods, Command};
    for size in [[800.0, 600.0], [1920.0, 1080.0]] {
        let mut t = Table::new(size);
        let w = &mut t.s.world;
        (w.anywhere, w.stock) = (true, [150; goods::COUNT]);
        w.run(Command::Build { kind: Kind::Precinct, x: 26, y: 35, turn: 0 }).unwrap();
        w.run(Command::Build { kind: Kind::Depot, x: 32, y: 24, turn: 0 }).unwrap();
        let (station, depot) = (w.field(26, 35).building - 1, w.field(32, 24).building - 1);
        t.s.chosen = Some(station);
        t.frame();
        t.press(Act::Open(Window::Security(Some(station))));
        all_inside(&t, size, "a station");
        t.press(Act::Do(Command::Tour { station, depot }));
        assert_eq!(t.s.world.beat_of(station), [depot]);
        t.press(Act::Do(Command::Tour { station, depot }));
        assert!(t.s.world.security.tours.is_empty());
    }
}

#[test]
fn a_school_opens_classes_and_sells_a_second_shift() {
    use libanysky::rules::Command;
    let size = [800.0, 600.0];
    let mut t = Table::new(size);
    let w = &mut t.s.world;
    w.anywhere = true;
    w.stock = [150; libanysky::rules::goods::COUNT];
    w.run(Command::Build { kind: Kind::School, x: 32, y: 24, turn: 0 }).unwrap();
    let n = w.field(32, 24).building - 1;
    t.s.chosen = Some(n);
    t.frame();
    t.press(Act::Open(Window::Classes));
    all_inside(&t, size, "classes");
    t.press(Act::Do(Command::SecondShift { school: n }));
    assert_eq!(t.s.world.school_capacity(n), 16);
    t.press(Act::Open(Window::Education));
    all_inside(&t, size, "families");
}
