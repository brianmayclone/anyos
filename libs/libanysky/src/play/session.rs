//! One player at one island.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::act::{Act, Tool, Window};
use super::settings::{Setting, Settings};
use super::shelf::{Folder, Shelf};
use super::voyage::Voyage;
use super::{Button, Input, Key, Pocket};
use crate::math::floor;
use crate::rules::mood::Lack;
use crate::rules::goods;
use crate::rules::lotse::LIST;
use crate::rules::pleas::WISHES;
use crate::rules::projects::NAMES;
use crate::rules::island::{Ground, Top, BURIED, CABLE, PIPE, PYLON, STATION};
use crate::rules::land::{Lie, BASE};
use crate::rules::research::TOPICS;
use crate::rules::sites::Site;
use crate::rules::springs::Pull;
use crate::rules::world::Note;
use crate::sound::{Effect, Sound};
use crate::rules::{Command, Refused, World};
use crate::view::camera::Camera;
use crate::view::gl::Gl;
use crate::view::letters::{Letters, Pen};
use crate::view::plates::{Area, Color, Plates, GOLD, GREEN, INK, RED};
use crate::view::scene::{Craft, Ghost, Painter};
use crate::words::{self, Tongue};

pub struct Report {
    pub away: u64,
    pub made: [u64; goods::COUNT],
    pub earned: i64,
}

/// Transient mechanics run on the UI clock even while the simulation pauses.
#[derive(Default)]
pub struct Press {
    pub(crate) projection: Option<crate::view::reader::Reader>,
    pub(crate) hits: Vec<(usize,Area)>,
    pub yaw: f32,
    pub pitch: f32,
    pub grip: Option<f32>,
    pub lens: Option<u8>,
    pub focus: [f32; 2],
    pub swing: f32,
    pub turn: Option<(f32, i8, usize, u8)>,
}

pub struct Session {
    pub press: Press,
    pub world: World,
    pub cam: Camera,
    pub painter: Painter,
    pub tool: Option<Tool>,
    pub turn: u8,
    /// How far above the shore new land shall be.
    pub rise: i8,
    pub group: Option<usize>,
    pub window: Option<Window>,
    pub naming_paper: bool,
    /// Which buildings the list shows, and from which row on.
    pub filter: usize,
    pub(super) row_at: usize,
    pub chosen: Option<u16>,
    /// A car of the town that was clicked at.
    pub car: Option<super::cars::Car>,
    /// Houses that go without this are marked.
    pub sought: Option<Lack>,
    pub speed: u32,
    pub signal: bool,
    /// Keep the filter when leaving and returning to the signal view.
    pub hide_green: bool,
    /// Without the plates in front, for pictures.
    pub bare: bool,
    /// 1 is the works, 0 the signal view; in between one fades into the other.
    fade: f32,
    pub mouse: [f32; 2],
    held: Vec<Button>,
    keys: Vec<Key>,
    /// The last field a line was pulled over.
    pub(super) pulled: Option<[i32; 2]>,
    turned: f32,
    pub toasts: VecDeque<(String, Color, f32)>,
    /// Where buttons were in the last picture.
    pub spots: Vec<(Area, Act)>,
    pub report: Option<Report>,
    /// On the way to another isle.
    pub(super) voyage: Option<Voyage>,
    pub scale: f32,
    pub(super) rest: f32,
    pub fps: f32,

    /// The start screen. The world behind it belongs to nobody.
    pub title: bool,
    pub shelf: Shelf,
    pub settings: Settings,
    /// Number and name of the game that is played.
    pub game: Option<u32>,
    pub name: String,
    /// Real seconds since it was saved.
    pub(super) unsaved: f32,
    /// The player wants to leave, everything is saved.
    pub quit: bool,
    /// Without a graphics card.
    pub weak: bool,
    /// A saved game that goes out or comes in, for the program around the game to
    /// take. It says how it went with `arrived`.
    pub parcel: Option<super::parcel::Parcel>,
    pub(super) waits: bool,
    /// How much of the hidden word was typed, see `showcase`.
    pub(super) spelled: usize,
    /// The language of the computer.
    pub tongue: Tongue,

    // What the windows show.
    pub page: usize,
    /// The project that is looked at, and the number of its place.
    pub project: (u8, usize),
    /// The stock panel pages independently of the open window.
    pub stock_page: usize,
    /// What of the plan of all research is at the upper left, and whether the
    /// mouse holds it.
    pub plan_at: [f32; 2],
    pub(super) slides: bool,
    pub place: Site,
    pub ship: Option<u16>,
    /// The ship whose name is written.
    pub christens: Option<u16>,
    pub entry: usize,
    /// The game chosen in the list.
    pub row: Option<u32>,
    /// What is typed into a name plate, and the sky of a new game.
    pub field: String,
    pub draft: crate::rules::bench::Design,
    /// A plan being revised, otherwise a new machine.
    pub revising: Option<u8>,
    /// The punched card on the bench, and which one of the stack it was.
    pub card: crate::rules::cards::Card,
    pub picked: Option<u8>,
    /// The old stack that is sorted, and how its cards lie.
    pub stack: usize,
    pub order: crate::rules::memory::Order,
    /// The name is only a proposal, the first letter takes its place.
    pub fresh: bool,
    pub sky: u32,
    /// Seconds since the start, for lights and gears.
    pub clock: f32,

    /// Whoever shows the pictures fetches the sound here.
    pub sound: Sound,
    pub(super) heard_at: f32,
    /// For which building, and whether on a flight, the last look was.
    pub(super) heard_for: (Option<u16>, bool),
    /// A train was already rolling nearby.
    pub(super) rolled: bool,
}

/// How large plates and letters are in a window of this size.
pub fn scale_for(size: [f32; 2]) -> f32 {
    (floor((size[1] / 800.0).min(size[0] / 1180.0) * 4.0) / 4.0).clamp(1.0, 3.0)
}

/// No larger than this, or the plates would not fit into the window.
fn most_scale(size: [f32; 2]) -> f32 {
    (floor((size[1] / 600.0).min(size[0] / 800.0) * 4.0) / 4.0).clamp(1.0, 3.0)
}

impl Session {
    /// Play this world at once. Whatever is saved is gone afterwards.
    pub fn new(world: World, gl: &mut dyn Gl, pen: &mut dyn Pen, size: [f32; 2]) -> Session {
        let shelf = Shelf::new(Box::new(Pocket::default()));
        Session::with(world, shelf, Settings::default(), gl, pen, size)
    }

    /// Begin at the start screen with the games in this folder.
    pub fn open(folder: Box<dyn Folder>, gl: &mut dyn Gl, pen: &mut dyn Pen, size: [f32; 2]) -> Session {
        let mut shelf = Shelf::new(folder);
        let mut settings = shelf.settings();
        shelf.look();
        shelf.move_in(&mut settings);
        let mut s = Session::with(super::title::world(), shelf, settings, gl, pen, size);
        // Other music than the last time.
        let now = s.shelf.now() as u32;
        s.sound.seed(now);
        s.show_title();
        s
    }

    fn with(world: World, shelf: Shelf, settings: Settings, gl: &mut dyn Gl, pen: &mut dyn Pen, size: [f32; 2]) -> Session {
        let scale = settings.scale().unwrap_or(scale_for(size)).min(most_scale(size));
        let mut cam = Camera::new();
        cam.size = size;
        Session {
            bare: false, world, cam, painter: Painter::new(gl, Letters::new(pen, scale)), tool: None, turn: 0, rise: 0, group: Some(1), window: None, naming_paper: false, filter: 0, row_at: 0, chosen: None, car: None, sought: None,
            speed: 1, signal: false, hide_green: false, fade: 1.0, mouse: [0.0; 2], held: Vec::new(), keys: Vec::new(), pulled: None, turned: 0.0,
            toasts: VecDeque::new(), spots: Vec::new(), report: None, voyage: None, scale, rest: 0.0, fps: 0.0,
            title: false, shelf, settings, game: None, name: String::from("Werkstatt"), unsaved: 0.0, quit: false, weak: false, parcel: None, waits: false, spelled: 0, tongue: Tongue::German,
            press: Press::default(), page: 0, project: (0, 0), stock_page: 0, plan_at: [0.0; 2], slides: false, place: Site::Home, ship: None, christens: None, entry: 0, row: None, field: String::new(), draft: Default::default(), revising: None, card: Default::default(), picked: None, stack: 0, order: Default::default(), fresh: false, sky: 1, clock: 0.0,
            sound: Sound::default(), heard_at: 0.0, heard_for: (None, false), rolled: true,
        }
    }

    /// Put an engine or a ship somewhere, to look at it.
    pub fn show(&mut self, craft: Craft, at: [f32; 3], turn: f32, roll: f32) {
        self.painter.shown.push((craft, at, turn, roll));
    }

    /// Let the time pass that the game was closed, and tell about it.
    pub fn welcome_back(&mut self, away: u64) {
        let (made, earned) = (self.world.made, self.world.earned);
        let away = self.world.catch_up(away);
        self.world.notes.retain(|n| *n == Note::Litter);
        if away >= 60_000 {
            let made = core::array::from_fn(|i| self.world.made[i] - made[i]);
            self.report = Some(Report { away, made, earned: self.world.earned - earned });
            self.window = Some(Window::Report);
        }
    }

    /// Show another world.
    pub(super) fn turn_to(&mut self, mut world: World) {
        // So that nobody takes it for the one before.
        world.changed = self.world.changed.wrapping_add(1);
        world.notes.retain(|n| *n == Note::Litter);
        self.world = world;
        self.stock_page = 0;
        (self.tool, self.chosen, self.window, self.report, self.pulled) = (None, None, None, None, None);
        (self.speed, self.signal, self.rest, self.unsaved) = (1, false, 0.0, 0.0);
        (self.page, self.place, self.ship, self.entry, self.project) = (0, Site::Home, None, 0, (0, 0));
        (self.filter, self.row_at, self.sought) = (0, 0, None);
        self.toasts.clear();
        self.voyage = None;
        self.look_home();
    }
    pub(super) fn look_home(&mut self) {
        let size = self.cam.size;
        self.cam = Camera::new();
        self.cam.size = size;
        self.cam.follow(&self.world);
        self.cam.at = self.cam.goal.0;
    }

    pub fn toast(&mut self, text: String, color: Color) {
        if self.toasts.back().is_some_and(|t| t.0 == text && t.2 > 2.5) {
            return;
        }
        if self.toasts.len() >= 4 {
            self.toasts.pop_front();
        }
        self.toasts.push_back((text, color, 5.0));
    }

    pub(super) fn refuse(&mut self, why: Refused) {
        self.sound.play(Effect::Refuse);
        let text = match why {
            Refused::Missing(good) => say!("Es fehlt {}", good.name()),
            _ => String::from(why.text()),
        };
        self.toast(text, RED);
    }

    /// The field below the mouse.
    pub fn below(&self) -> Option<[i32; 2]> {
        self.cam.below(&self.world, self.mouse[0], self.mouse[1]).map(|[x, y]| [floor(x) as i32, floor(y) as i32])
    }

    fn corner(&self, kind: crate::rules::Kind, [x, y]: [i32; 2]) -> [i32; 2] {
        let [w, h] = kind.size(self.turn);
        [x - (w - 1) / 2, y - (h - 1) / 2]
    }

    /// The height a building would have here.
    fn floor(&self, kind: crate::rules::Kind, x: i32, y: i32) -> u8 {
        let b = crate::rules::world::Building::new(kind, x, y, self.turn % 4);
        b.fields().filter(|[x, y]| self.world.field(*x, *y).ground != Ground::Sky).flat_map(|[x, y]| self.world.corners(x, y)).max().unwrap_or(BASE)
    }

    pub fn ghost(&self) -> Option<Ghost> {
        let tool = self.tool?;
        if self.title || self.spots.iter().any(|s| s.0.has(self.mouse)) {
            return None;
        }
        let at = self.below()?;
        let [x, y] = at;
        let w = &self.world;
        let open = |t: Tool| t.closed(w).is_none();
        Some(match tool {
            Tool::Build(kind) if tool.draws() => {
                let s = self.sketch()?;
                Ghost { kind: Some(kind), at: s.at, size: s.size, turn: 0, level: s.level, fits: open(tool) && s.why.is_none(), marks: s.marks }
            }
            Tool::Build(kind) | Tool::Plan(_, kind) => {
                let [x, y] = self.corner(kind, at);
                let s = kind.spec();
                let (allowed, price) = match tool {
                    Tool::Plan(i, _) => (w.can_build_plan(i, x, y, self.turn), Some(w.plans.get(i as usize)?.design.price())),
                    _ => (w.can_build(kind, x, y, self.turn), None),
                };
                let goods = price.as_deref().unwrap_or(s.goods);
                let fits = open(tool) && allowed.is_ok() && w.crowns >= s.crowns && goods.iter().all(|t| w.stock[t.0 as usize] >= i32::from(t.1));
                Ghost { kind: Some(kind), at: [x, y], size: kind.size(self.turn), turn: self.turn, level: self.floor(kind, x, y), fits, marks: Vec::new() }
            }
            Tool::Unload(ship, kind) => {
                let [x, y] = self.corner(kind, at);
                let fits = match w.ship(ship)?.kit?.plan {
                    Some(i) => w.can_build_plan(i, x, y, self.turn),
                    None => w.can_build(kind, x, y, self.turn),
                }.is_ok();
                Ghost { kind: Some(kind), at: [x, y], size: kind.size(self.turn), turn: self.turn, level: self.floor(kind, x, y), fits, marks: Vec::new() }
            }
            Tool::Platform => Ghost { kind: None, at: World::piece(x, y), size: [4, 4], turn: 0, level: w.deck_level(x, y), fits: w.can_lay_platform(x, y).is_ok(), marks: Vec::new() },
            Tool::Clear => {
                let (at, size) = w.covered(x, y);
                Ghost { kind: None, at, size, turn: 0, level: w.corners(x, y)[0], fits: false, marks: Vec::new() }
            }
            tool if tool.draws() => {
                let s = self.sketch()?;
                Ghost { kind: None, at: s.at, size: s.size, turn: 0, level: s.level, fits: open(tool) && s.why.is_none(), marks: s.marks }
            }
            _ => {
                let f = w.field(x, y);
                let free = f.ground != Ground::Sky && f.building == 0;
                let crosses = matches!((tool, f.top), (Tool::Rail, Top::Road) | (Tool::Road, Top::Rail));
                let fits = match tool {
                    Tool::Mast(v) | Tool::Substation(v) => w.grid_cost(x, y, v, matches!(tool, Tool::Substation(_))).is_ok_and(|cost| w.crowns >= cost),
                    Tool::SteamRoad => w.steam_road_price(x, y).is_ok_and(|cost| w.crowns >= cost),
                    _ => open(tool) && free && f.above & (PYLON | STATION) == 0 &&
                        (matches!(tool, Tool::Pipe | Tool::Cable) || ((f.top == Top::Free || crosses) && !matches!(w.lie(x, y), Lie::Rough | Lie::Cliff))),
                };
                Ghost { kind: None, at, size: [1, 1], turn: 0, level: BASE, fits, marks: Vec::new() }
            }
        })
    }

    pub fn input(&mut self, input: Input) {
        if self.sails() {
            // Whoever is in a hurry clicks, everything else has to wait.
            match input {
                Input::Press(_) | Input::Key(Key::Escape | Key::Space | Key::Enter, true) => return self.land(),
                Input::Key(key, true) => {
                    self.keys.retain(|k| *k != key);
                    return self.keys.push(key);
                }
                Input::Wheel(_) | Input::Text(_) | Input::Chord(_) => return,
                _ => {}
            }
        }
        match input {
            Input::Size(w, h) => self.cam.size = [w.max(1.0), h.max(1.0)],
            Input::Move(x, y) => {
                let d = [x - self.mouse[0], y - self.mouse[1]];
                self.mouse = [x, y];
                if self.title {
                    return;
                }
                if self.slides {
                    return self.slide([-d[0], -d[1]]);
                }
                if self.held.contains(&Button::Right) || self.held.contains(&Button::Middle) {
                    if self.window == Some(Window::Paper) {
                        self.press.yaw = (self.press.yaw + d[0]*0.004/self.scale).clamp(-0.52,0.72);
                        self.press.pitch = (self.press.pitch + d[1]*0.003/self.scale).clamp(-0.32,0.32);
                        self.turned += d[0].abs() + d[1].abs();
                        return;
                    }
                    self.cam.goal.1 -= d[0] * 0.006;
                    self.cam.goal.2 += d[1] * 0.005;
                    self.turned += d[0].abs() + d[1].abs();
                } else if self.held.contains(&Button::Left) {
                    match self.tool {
                        Some(tool) if tool.pulls() && self.pulled.is_some() => self.pull(tool),
                        None if self.pulled.is_some() => {
                            // Without a tool the hand moves the island.
                            let k = self.cam.far * 0.64 / self.cam.size[1];
                            self.cam.slide(-d[0] * k, -d[1] * k / 0.75);
                            self.turned += d[0].abs() + d[1].abs();
                        }
                        _ => {}
                    }
                }
            }
            Input::Press(button) => {
                self.held.push(button);
                self.turned = 0.0;
                if button == Button::Left {
                    self.click();
                }
            }
            Input::Release(button) => {
                self.held.retain(|b| *b != button);
                if button == Button::Right && self.turned < 6.0 {
                    self.back();
                }
                if button == Button::Left {
                    self.slides = false;
                    if let Some(y) = self.press.grip.take() {
                        if self.window == Some(Window::Paper) {
                            self.act(Act::Page(if self.mouse[1] < y - 8.0*self.scale { -1 } else { 1 }));
                            return;
                        }
                    }
                    if self.pulled.is_some() && self.tool.is_some_and(Tool::draws) {
                        self.drawn();
                    }
                    if self.tool.is_none() && self.pulled.is_some() && self.turned < 6.0 {
                        self.choose();
                    }
                    self.pulled = None;
                }
            }
            Input::Wheel(d) if self.window == Some(Window::Research) => self.roll(if (d > 0.0) == (self.settings.get(Setting::Wheel) == 0) { -1.0 } else { 1.0 }),
            Input::Wheel(d) if self.window == Some(Window::Paper) => self.act(Act::Page(if d > 0.0 { -1 } else { 1 })),
            Input::Wheel(d) if self.scrolls() => self.scroll(if (d > 0.0) == (self.settings.get(Setting::Wheel) == 0) { -2 } else { 2 }),
            Input::Wheel(d) if !self.title && self.tool == Some(Tool::Reclaim) => self.lift(if (d > 0.0) == (self.settings.get(Setting::Wheel) == 0) { 1 } else { -1 }),
            Input::Wheel(d) if !self.title => self.cam.goal.3 *= if (d > 0.0) == (self.settings.get(Setting::Wheel) == 0) { 0.87 } else { 1.15 },
            Input::Wheel(_) => {}
            Input::Text(c) => {
                if self.types() && super::shelf::fits(c) && core::mem::take(&mut self.fresh) {
                    self.field.clear();
                }
                let limit = if self.window == Some(Window::Bench) { crate::rules::ships::NAME } else { super::shelf::LONGEST };
                if self.types() && super::shelf::fits(c) && self.field.chars().count() < limit {
                    self.field.push(c);
                }
            }
            Input::Chord(c) => self.spell(c),
            Input::Key(key, down) => {
                self.keys.retain(|k| *k != key);
                if down {
                    self.keys.push(key);
                    self.key(key);
                }
            }
        }
    }

    /// Whether this key is down.
    pub fn holds(&self, key: Key) -> bool {
        self.keys.contains(&key)
    }

    /// A name is being written, so letters are no orders.
    pub fn types(&self) -> bool {
        matches!(self.window, Some(Window::New | Window::Name | Window::Bench))
    }

    fn key(&mut self, key: Key) {
        match key {
            Key::Rate => return self.act(Act::Set(Setting::Rate, 1)),
            Key::Escape => return self.back(),
            Key::Back => {
                if core::mem::take(&mut self.fresh) {
                    self.field.clear();
                }
                self.field.pop();
                return;
            }
            Key::Enter => return match self.window {
                Some(Window::New) => self.act(Act::Begin),
                Some(Window::Name) => self.act(Act::Named),
                Some(Window::Bench) => self.act(Act::Design),
                Some(Window::Report) => self.act(Act::Close),
                None if self.title => self.act(Act::Continue),
                _ => {}
            },
            _ => {}
        }
        if self.types() || self.title {
            return;
        }
        match key {
            Key::Tab => self.act(Act::View),
            Key::Space => self.act(Act::Speed(if self.speed == 0 { 1 } else { 0 })),
            Key::Delete => self.act(Act::Pick(Tool::Clear)),
            Key::Char(c) => match c {
                '+' | '-' if self.tool == Some(Tool::Reclaim) => self.lift(if c == '+' { 1 } else { -1 }),
                'r' => self.turn = (self.turn + 1) % 4,
                'x' => self.act(Act::Pick(Tool::Clear)),
                'f' => self.act(Act::Open(Window::Research)),
                'g' => self.act(Act::Open(Window::Plants)),
                'h' => self.act(Act::Open(Window::Trade)),
                'z' => self.act(Act::Open(Window::Homes)),
                'k' => self.act(Act::Open(Window::Isles)),
                'l' => self.act(Act::Open(Window::Lotse)),
                'c' => self.act(Act::Open(Window::Cards(0))),
                'b' => self.act(Act::Open(Window::Log)),
                'n' => self.act(Act::Open(Window::Paper)),
                '?' => self.act(Act::Open(Window::Help)),
                '1'..='8' => self.act(Act::Group(c as usize - '1' as usize)),
                _ => {}
            },
            _ => {}
        }
    }

    /// One step back: tool, window, choice, and then the menu.
    fn back(&mut self) {
        if self.pulled.is_some() && self.tool.is_some_and(Tool::draws) {
            // Only what was being drawn.
            self.pulled = None;
            return;
        }
        if self.tool.take().is_some() {
            return;
        }
        if self.window.is_some() {
            return self.act(Act::Close);
        }
        if self.chosen.take().is_none() && self.sought.take().is_none() && !self.title && !self.keys.is_empty() && self.keys.last() == Some(&Key::Escape) {
            self.window = Some(Window::Menu);
        }
    }

    fn click(&mut self) {
        // The last one drawn lies on top.
        let local = self.press.projection.map(|r|r.local(self.mouse));
        for (i, &(area, act)) in self.spots.iter().enumerate().rev() {
            let hit = if let Some((point,(_,rect))) = local.zip(self.press.hits.iter().find(|(n,_)| *n == i)) {
                rect.has(point)
            } else {
                area.has(self.mouse)
            };
            if hit { return self.act(act); }
        }
        if self.title {
            return;
        }
        let Some([x, y]) = self.below() else { return };
        self.pulled = Some([x, y]);
        match self.tool {
            None => {}
            Some(Tool::Plan(plan, kind)) => {
                let [x, y] = self.corner(kind, [x, y]);
                if self.run(Command::BuildPlan { plan, x, y, turn: self.turn }) {
                    self.chosen = None;
                }
            }
            // The rest follows when the button comes up.
            Some(tool) if tool.draws() => {}
            Some(Tool::Build(kind)) => {
                let [x, y] = self.corner(kind, [x, y]);
                if self.run(Command::Build { kind, x, y, turn: self.turn }) {
                    self.chosen = None;
                }
            }
            Some(Tool::Unload(ship, kind)) => {
                let [x, y] = self.corner(kind, [x, y]);
                if self.run(Command::SetDown { ship, x, y, turn: self.turn }) {
                    self.tool = None;
                }
            }
            Some(Tool::Splitter) => {
                self.run(Command::Splitter { x, y, to: self.turn });
            }
            Some(tool) => self.touch(tool, [x, y], None),
        }
    }

    pub(super) fn run(&mut self, command: Command) -> bool {
        match self.world.run(command) {
            Ok(()) => {
                self.done(command);
                true
            }
            Err(why) => {
                self.refuse(why);
                false
            }
        }
    }

    /// Use a pulled tool on one field. Obstacles on the way are no reason to
    /// complain.
    fn touch(&mut self, tool: Tool, [x, y]: [i32; 2], to: Option<u8>) {
        let command = match tool {
            Tool::SteamRoad => Command::SteamRoad { x, y },
            Tool::Mast(voltage) => Command::Mast { x, y, voltage },
            Tool::Substation(voltage) => Command::Substation { x, y, voltage },
            Tool::Road => Command::Road { x, y },
            Tool::Belt => Command::Belt { x, y, to: to.unwrap_or(self.turn) },
            Tool::Pipe => Command::Pipe { x, y },
            Tool::Cable => Command::Cable { x, y },
            Tool::Platform => Command::Platform { x, y },
            Tool::Clear => Command::Clear { x, y },
            Tool::Rail => Command::Rail { x, y },
            Tool::Build(_) | Tool::Plan(..) | Tool::Splitter | Tool::Unload(..) | Tool::Shape(_) | Tool::Canal | Tool::Dowse | Tool::Reclaim | Tool::Strip | Tool::Span(_) => return,
        };
        // Lines often begin where another one ends.
        let f = self.world.field(x, y);
        let there = match tool {
            Tool::SteamRoad => f.above & BURIED != 0,
            Tool::Road => f.top.road(),
            Tool::Rail => f.top.rail(),
            Tool::Pipe => f.above & PIPE != 0,
            Tool::Cable => f.above & CABLE != 0,
            _ => false,
        };
        if there {
            return;
        }
        match self.world.run(command) {
            Err(Refused::Taken | Refused::Nothing | Refused::Sky) if to.is_some() || tool == Tool::Clear => {}
            Err(why) => self.refuse(why),
            Ok(()) => self.done(command),
        }
        if tool == Tool::Clear && self.chosen.is_some_and(|n| self.world.building(n).is_none()) {
            self.chosen = None;
        }
    }

    /// Go field by field to where the mouse is now.
    fn pull(&mut self, tool: Tool) {
        let (Some(mut at), Some(goal)) = (self.pulled, self.below()) else { return };
        for _ in 0..200 {
            let d = [goal[0] - at[0], goal[1] - at[1]];
            if d == [0, 0] {
                break;
            }
            let side = if d[0].abs() >= d[1].abs() { if d[0] > 0 { 0 } else { 2 } } else if d[1] > 0 { 1 } else { 3 };
            if tool == Tool::Belt {
                // The piece before now knows where it leads.
                self.touch(tool, at, Some(side));
                self.turn = side;
            }
            at = World::neighbour(at[0], at[1], side);
            self.touch(tool, at, Some(side));
        }
        self.pulled = Some(at);
    }

    fn read_notes(&mut self) {
        for note in core::mem::take(&mut self.world.notes) {
            self.told(note);
            match note {
                Note::Studied(t) => self.toast(say!("Erforscht: {}", TOPICS[t as usize].name), GREEN),
                Note::Traded(n) => self.toast(say!("Handel: {} Kronen", format!("{:+}", n)), GOLD),
                Note::Storm(n) => self.toast(String::from(["", "Schwacher Sturm zieht auf", "Sturm zieht auf: Halbe Kraft für alles mit Strom", "Schwerer Sturm: Der Strom wird ausfallen, Dampf läuft weiter"][n as usize & 3]), RED),
                Note::Calm => self.toast(String::from("Der Sturm ist vorbei"), INK),
                Note::Settled(site) => self.toast(say!("Siedler sind angekommen: {}", site.place().name), GOLD),
                Note::Stack(site) => self.toast(say!("{}: Die Siedler fanden alte Lochkarten", site.place().name), GREEN),
                Note::Launched(class) => self.toast(say!("Von der Helling gelaufen: {}", class.design().name), GOLD),
                Note::Flown(m) => self.toast(say!("Mission erfüllt: {}", m.plan().name), GOLD),
                Note::Wish(task) => self.toast(say!("LOTSE hat einen Vorschlag: {}", LIST[task as usize % LIST.len()].name), GREEN),
                Note::Project(done) => self.toast(String::from(if done { "LOTSE hat jetzt einen eigenen Speicher" } else { "LOTSE hat sich einen Rechenkern genommen" }), GREEN),
                Note::Sighted(site) => self.toast(say!("Das Forschungsschiff meldet eine unbekannte Insel: {}", site.place().name), GREEN),
                Note::Found(good, n) => self.toast(say!("Wrack gefunden: {} {}", n, good.name()), GOLD),
                Note::Plea(site, what) => {
                    let w = &WISHES[usize::from(what) % WISHES.len()];
                    self.toast(say!("{}: Bewohner wünschen sich {} {} {}", site.place().name, w.count, w.good.name(), w.what), GOLD);
                }
                Note::Litter => self.toast(String::from("Ab jetzt füllen sich Mülltonnen: Müllhof und Gemeindebüro halten die Insel sauber"), GOLD),
                Note::Office(site) => self.toast(say!("{}: Die Bürger wünschen sich ein Gemeindebüro", site.place().name), GOLD),
                Note::Watch(site, tale) => { let (text, c, _) = super::panels::tale(tale); self.toast(format!("{}: {}", words::t(site.place().name), text), c) }
                Note::Morning(site, day) => self.toast(say!("{}, der letzte Tag: {}", site.place().name, super::panels::morning(day)), if day[4] > 0 { RED } else { INK }),
                Note::Sick(site) => self.toast(say!("{}: Menschen sind krank", site.place().name), RED),
                Note::Annual(site) => self.toast(say!("{}: Der Jahresbericht der Gemeinde ist da", site.place().name), GOLD),
                Note::Service(site, what, begun) => {
                    let name = NAMES[usize::from(what) % NAMES.len()];
                    if begun { self.toast(say!("{}: {} hat begonnen", site.place().name, name), GREEN) } else { self.toast(say!("{}: {} ist nicht bezahlt", site.place().name, name), RED) }
                }
                Note::Dug => self.toast(String::from("Im Gelände ist alles erledigt"), GREEN),
                Note::Dowsed(pull) => match pull {
                    Pull::Strong => self.toast(String::from("Die Rute schlägt aus: Hier liegt eine Wasserader!"), GREEN),
                    Pull::Weak(_) => self.toast(String::from("Die Rute zuckt. Wähle Wasser suchen, ein Strich zeigt zur Ader."), GOLD),
                    Pull::Still => self.toast(String::from("Die Rute bleibt still: Hier ist kein Wasser"), INK),
                },
                Note::Idea => self.toast(String::from("Im Makerspace ist eine Idee reif. Wähle sie unter Bewohner."), GREEN),
                Note::Broke => self.toast(String::from("Die Kasse ist fast leer"), RED),
            }
        }
    }

    /// Only the time and the sound of a picture.
    pub fn hear(&mut self, dt: f32) {
        self.world.advance((dt * 1000.0) as u64);
        self.read_notes();
        self.listen(dt);
    }

    /// One picture, `dt` seconds after the last one.
    pub fn frame(&mut self, gl: &mut dyn Gl, pen: &mut dyn Pen, dt: f32) {
        let real = dt;
        let dt = dt.clamp(0.0, 0.25);
        if real > 0.0 {
            self.fps += (1.0 / real.max(0.001) - self.fps) * 0.1;
        }
        self.clock += dt;
        words::speak(self.settings.tongue(self.tongue));
        self.painter.set_simple(match self.settings.get(Setting::Picture) { 0 => self.weak, n => n == 2 });
        let scale = self.settings.scale().unwrap_or(scale_for(self.cam.size)).min(most_scale(self.cam.size));
        if scale != self.scale {
            self.scale = scale;
            self.painter.set_letters(gl, Letters::new(pen, scale));
        }
        // Whole milliseconds, what is left counts next time.
        let speed = if self.window.is_some_and(Window::halts) && !self.title { 0 } else { self.speed } as f32;
        let run = real.clamp(0.0, 2.0) * 1000.0 * speed + self.rest;
        self.rest = run - floor(run);
        self.world.advance(run as u64);
        if self.title {
            self.world.notes.clear();
            super::title::look(&mut self.cam, self.clock);
        }
        self.read_notes();
        self.listen(dt);
        self.unsaved += real.max(0.0);
        if !self.title && self.settings.keep().is_some_and(|t| self.unsaved >= t) {
            self.keep();
        }
        let step = if self.types() || self.title || self.sails() { 0.0 } else { self.cam.far * 0.75 * [0.55, 1.0, 1.7, 2.6][usize::from(self.settings.get(Setting::Speed) & 3)] * dt };
        let has = |keys: &[Key], list: [Key; 2]| keys.iter().any(|k| list.contains(k));
        for (list, x, y) in [([Key::Left, Key::Char('a')], -1.0, 0.0), ([Key::Right, Key::Char('d')], 1.0, 0.0), ([Key::Up, Key::Char('w')], 0.0, -1.0), ([Key::Down, Key::Char('s')], 0.0, 1.0)] {
            if has(&self.keys, list) {
                self.cam.slide(x * step, y * step);
            }
        }
        for (key, k) in [('q', 1.8), ('e', -1.8)] {
            if step > 0.0 && self.keys.contains(&Key::Char(key)) {
                self.cam.goal.1 += k * dt;
            }
        }
        if self.sails() {
            self.fly(dt);
        } else {
            if !self.title {
                self.cam.follow(&self.world);
            }
            self.cam.step(dt);
        }
        let goal = if if self.title { super::title::signals(self.clock) } else { self.signal } { 0.0 } else { 1.0 };
        self.fade += (goal - self.fade).clamp(-dt * 3.0, dt * 3.0);
        for t in self.toasts.iter_mut() {
            t.2 -= dt;
        }
        self.toasts.retain(|t| t.2 > 0.0);
        self.forget_car();
        if self.chosen.is_some_and(|n| self.world.building(n).is_none()) {
            self.chosen = None;
        }

        let ghost = self.ghost();
        let mut marked = self.sought.map_or(Vec::new(), |l| self.world.lacking(l));
        if let Some(plea) = self.chosen.and_then(|n| self.world.box_plea(n)) {
            if !marked.contains(&plea.house) {
                marked.push(plea.house);
            }
        }
        let mut plates = Plates::new(self.cam.size, self.scale);
        // The change of view is a short flash of green.
        let flash = 1.0 - (self.fade * 2.0 - 1.0).abs();
        if flash > 0.02 {
            plates.fill(Area::new(0.0, 0.0, self.cam.size[0], self.cam.size[1]), [0.25, 1.0, 0.5, flash * 0.75]);
        }
        let mut spots = Vec::new();
        if !self.bare {
            if let (Some(Tool::Mast(voltage)), None) = (self.tool, self.window) {
                if let Some(g) = ghost.as_ref().filter(|g| g.fits) {
                    let [x, y] = g.at;
                    let project = |a, b, h| self.cam.screen([a as f32 + 0.5, h + self.world.plane(a, b)[0], b as f32 + 0.5]);
                    let height = crate::view::ground::pylons::wire_height(voltage);
                    if let Some(head) = project(x, y, height) {
                        if let Some(foot) = project(x, y, 0.0) {
                            plates.line(foot, head, self.scale, GOLD);
                        }
                        for [a, b] in self.world.spans_at(x, y, voltage) {
                            if let Some(other) = project(a, b, height) {
                                plates.line(head, other, 1.5 * self.scale, GOLD);
                            }
                        }
                    }
                }
            }
            let begin = plates.v.len();
            super::panels::draw(self, &self.painter.letters, &mut plates, &mut spots);
            if let Some(v) = &self.voyage {
                plates.dim(begin, v.plates());
                // Nothing to press before the arrival.
                spots.clear();
            }
        }
        if let Some(v) = &self.voyage {
            v.draw(&self.painter.letters, &mut plates, self.fade < 0.5);
        }
        self.painter.passage = self.voyage.as_ref().map(|v| v.passage(&self.world, self.clock));
        self.press.projection = plates.reader;
        self.press.hits = core::mem::take(&mut plates.paper_hits);
        self.spots = spots;
        let shown = self.title && self.window.is_none() && !self.bare;
        self.painter.sign_at = super::panels::sign_place(self.cam.size, self.scale).filter(|_| shown).map(|a| (a, self.clock));
        self.painter.hide_green = !self.title && self.hide_green;
        self.painter.draw(gl, &self.world, &self.cam, dt * speed, 1.0 - self.fade, self.chosen, &marked, ghost.as_ref(), &plates);
    }
}
