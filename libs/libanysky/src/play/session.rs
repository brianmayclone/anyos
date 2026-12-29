//! One player at one island.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::act::{Act, Tool, Window};
use super::{Button, Input, Key};
use crate::math::floor;
use crate::rules::goods;
use crate::rules::lotse::LIST;
use crate::rules::island::{Ground, Top, CABLE, PIPE};
use crate::rules::research::TOPICS;
use crate::rules::trade::{Deal, Order};
use crate::rules::world::Note;
use crate::rules::{Command, Refused, World};
use crate::view::camera::Camera;
use crate::view::gl::Gl;
use crate::view::letters::{Letters, Pen};
use crate::view::plates::{Area, Color, Plates, GOLD, GREEN, INK, RED};
use crate::view::scene::{Craft, Ghost, Painter};

pub struct Report {
    pub away: u64,
    pub made: [u64; goods::COUNT],
    pub earned: i64,
}

pub struct Session {
    pub world: World,
    pub cam: Camera,
    painter: Painter,
    pub tool: Option<Tool>,
    pub turn: u8,
    pub group: Option<usize>,
    pub window: Option<Window>,
    pub chosen: Option<u16>,
    pub speed: u32,
    pub signal: bool,
    /// Without the plates in front, for pictures.
    pub bare: bool,
    /// 1 is the works, 0 the signal view; in between one fades into the other.
    fade: f32,
    pub mouse: [f32; 2],
    held: Vec<Button>,
    keys: Vec<Key>,
    /// The last field a line was pulled over.
    pulled: Option<[i32; 2]>,
    turned: f32,
    pub toasts: VecDeque<(String, Color, f32)>,
    /// Where buttons were in the last picture.
    pub spots: Vec<(Area, Act)>,
    pub report: Option<Report>,
    pub scale: f32,
    rest: f32,
    pub fps: f32,
    pub show_fps: bool,
}

/// How large plates and letters are in a window of this size.
pub fn scale_for(size: [f32; 2]) -> f32 {
    (floor((size[1] / 800.0).min(size[0] / 1180.0) * 4.0) / 4.0).clamp(1.0, 3.0)
}

impl Session {
    pub fn new(world: World, gl: &mut dyn Gl, pen: &mut dyn Pen, size: [f32; 2]) -> Session {
        let scale = scale_for(size);
        let mut cam = Camera::new();
        cam.size = size;
        Session {
            bare: false, world, cam, painter: Painter::new(gl, Letters::new(pen, scale)), tool: None, turn: 0, group: Some(1), window: None, chosen: None,
            speed: 1, signal: false, fade: 1.0, mouse: [0.0; 2], held: Vec::new(), keys: Vec::new(), pulled: None, turned: 0.0,
            toasts: VecDeque::new(), spots: Vec::new(), report: None, scale, rest: 0.0, fps: 0.0, show_fps: false,
        }
    }

    /// Put an engine or a ship somewhere, to look at it.
    pub fn show(&mut self, craft: Craft, at: [f32; 3], turn: f32, roll: f32) {
        self.painter.shown.push((craft, at, turn, roll));
    }
    pub fn set_simple(&mut self, simple: bool) {
        self.painter.set_simple(simple);
    }

    /// Let the time pass that the game was closed, and tell about it.
    pub fn welcome_back(&mut self, away: u64) {
        let (made, earned) = (self.world.made, self.world.earned);
        let away = self.world.catch_up(away);
        self.world.notes.clear();
        if away >= 60_000 {
            let made = core::array::from_fn(|i| self.world.made[i] - made[i]);
            self.report = Some(Report { away, made, earned: self.world.earned - earned });
            self.window = Some(Window::Report);
        }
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

    fn refuse(&mut self, why: Refused) {
        let text = match why {
            Refused::Missing(good) => format!("Es fehlt {}", good.name()),
            _ => String::from(why.text()),
        };
        self.toast(text, RED);
    }

    /// The field below the mouse.
    pub fn below(&self) -> Option<[i32; 2]> {
        self.cam.ground(self.mouse[0], self.mouse[1]).map(|[x, y]| [floor(x) as i32, floor(y) as i32])
    }

    fn corner(&self, kind: crate::rules::Kind, [x, y]: [i32; 2]) -> [i32; 2] {
        let [w, h] = kind.size(self.turn);
        [x - (w - 1) / 2, y - (h - 1) / 2]
    }

    pub fn ghost(&self) -> Option<Ghost> {
        let tool = self.tool?;
        if self.spots.iter().any(|s| s.0.has(self.mouse)) {
            return None;
        }
        let at = self.below()?;
        let [x, y] = at;
        let w = &self.world;
        let open = |t: Tool| t.topic().is_none_or(|t| w.knows(t));
        Some(match tool {
            Tool::Build(kind) => {
                let [x, y] = self.corner(kind, at);
                let s = kind.spec();
                let fits = w.can_build(kind, x, y, self.turn).is_ok() && w.crowns >= s.crowns && s.goods.iter().all(|t| w.stock[t.0 as usize] >= i32::from(t.1));
                Ghost { kind: Some(kind), at: [x, y], size: kind.size(self.turn), turn: self.turn, fits }
            }
            Tool::Platform => Ghost { kind: None, at: World::piece(x, y), size: [4, 4], turn: 0, fits: w.can_lay_platform(x, y).is_ok() },
            Tool::Clear => {
                let (at, size) = w.covered(x, y);
                Ghost { kind: None, at, size, turn: 0, fits: false }
            }
            _ => {
                let f = w.field(x, y);
                let free = f.ground != Ground::Sky && f.building == 0;
                let crosses = matches!((tool, f.top), (Tool::Rail, Top::Road) | (Tool::Road, Top::Rail));
                let fits = open(tool) && free && (matches!(tool, Tool::Pipe | Tool::Cable) || f.top == Top::Free || crosses);
                Ghost { kind: None, at, size: [1, 1], turn: 0, fits }
            }
        })
    }

    pub fn input(&mut self, input: Input) {
        match input {
            Input::Size(w, h) => self.cam.size = [w.max(1.0), h.max(1.0)],
            Input::Move(x, y) => {
                let d = [x - self.mouse[0], y - self.mouse[1]];
                self.mouse = [x, y];
                if self.held.contains(&Button::Right) || self.held.contains(&Button::Middle) {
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
                    if self.tool.is_none() && self.pulled.is_some() && self.turned < 6.0 {
                        self.choose();
                    }
                    self.pulled = None;
                }
            }
            Input::Wheel(d) => self.cam.goal.3 *= if d > 0.0 { 0.87 } else { 1.15 },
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

    fn key(&mut self, key: Key) {
        match key {
            Key::Escape => self.back(),
            Key::Tab => self.act(Act::View),
            Key::Space => self.act(Act::Speed(if self.speed == 0 { 1 } else { 0 })),
            Key::Rate => self.show_fps = !self.show_fps,
            Key::Delete => self.act(Act::Pick(Tool::Clear)),
            Key::Char(c) => match c {
                'r' => self.turn = (self.turn + 1) % 4,
                'x' => self.act(Act::Pick(Tool::Clear)),
                'f' => self.act(Act::Open(Window::Research)),
                'h' => self.act(Act::Open(Window::Trade)),
                '?' => self.act(Act::Open(Window::Help)),
                '1'..='5' => self.act(Act::Group(c as usize - '1' as usize)),
                _ => {}
            },
            _ => {}
        }
    }

    /// One step back: tool, window, choice.
    fn back(&mut self) {
        if self.tool.take().is_none() && self.window.take().is_none() {
            self.chosen = None;
        }
    }

    fn click(&mut self) {
        // The last one drawn lies on top.
        if let Some((_, act)) = self.spots.iter().rev().find(|s| s.0.has(self.mouse)).copied() {
            return self.act(act);
        }
        let Some([x, y]) = self.below() else { return };
        self.pulled = Some([x, y]);
        match self.tool {
            None => {}
            Some(Tool::Build(kind)) => {
                let [x, y] = self.corner(kind, [x, y]);
                if self.run(Command::Build { kind, x, y, turn: self.turn }) {
                    self.chosen = None;
                }
            }
            Some(Tool::Splitter) => {
                self.run(Command::Splitter { x, y, to: self.turn });
            }
            Some(tool) => self.touch(tool, [x, y], None),
        }
    }

    fn choose(&mut self) {
        self.chosen = self.below().and_then(|[x, y]| self.world.field(x, y).building.checked_sub(1));
    }

    fn run(&mut self, command: Command) -> bool {
        match self.world.run(command) {
            Ok(()) => true,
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
            Tool::Road => Command::Road { x, y },
            Tool::Belt => Command::Belt { x, y, to: to.unwrap_or(self.turn) },
            Tool::Pipe => Command::Pipe { x, y },
            Tool::Cable => Command::Cable { x, y },
            Tool::Platform => Command::Platform { x, y },
            Tool::Clear => Command::Clear { x, y },
            Tool::Rail => Command::Rail { x, y },
            Tool::Build(_) | Tool::Splitter => return,
        };
        // Lines often begin where another one ends.
        let f = self.world.field(x, y);
        let there = match tool {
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
            Ok(()) => {}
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

    pub fn act(&mut self, act: Act) {
        match act {
            Act::Nothing => {}
            Act::Group(n) => {
                self.group = if self.group == Some(n) { None } else { Some(n) };
            }
            Act::Pick(tool) => {
                if tool.topic().is_some_and(|t| !self.world.knows(t)) && !(tool == Tool::Cable && self.world.knows(crate::rules::research::Topic::Turbines)) {
                    let name = TOPICS[tool.topic().map_or(0, |t| t as usize)].name;
                    return self.toast(format!("Erst erforschen: {name}"), RED);
                }
                self.tool = if self.tool == Some(tool) { None } else { Some(tool) };
                self.window = None;
            }
            Act::Open(w) => {
                self.window = if self.window == Some(w) { None } else { Some(w) };
                self.tool = None;
            }
            Act::Close => self.window = None,
            Act::Speed(n) => self.speed = n,
            Act::View => self.signal = !self.signal,
            Act::Study(topic) => {
                self.run(Command::Study(topic));
            }
            Act::Deal(good) => {
                let o = self.world.orders[good as usize];
                let deal = match o.deal { Deal::None => Deal::Sell, Deal::Sell => Deal::Buy, Deal::Buy => Deal::None };
                self.run(Command::Trade { good, order: Order { deal, ..o } });
            }
            Act::Level(good, d) => {
                let o = self.world.orders[good as usize];
                self.run(Command::Trade { good, order: Order { level: o.level.saturating_add_signed(d).min(2000), ..o } });
            }
            Act::Switch => {
                if let Some(building) = self.chosen {
                    self.run(Command::Switch { building });
                }
            }
            Act::Upgrade => {
                if let Some(building) = self.chosen {
                    self.run(Command::Upgrade { building });
                }
            }
            Act::Train(large) => {
                if let Some(station) = self.chosen {
                    self.run(Command::Train { station, large });
                }
            }
            Act::SellTrain => {
                if let Some(station) = self.chosen {
                    self.run(Command::SellTrain { station });
                }
            }
            Act::Remove => {
                if let Some(b) = self.chosen.and_then(|n| self.world.building(n)) {
                    let (x, y) = (b.x, b.y);
                    if self.run(Command::Clear { x, y }) {
                        self.chosen = None;
                    }
                }
            }
        }
    }

    fn read_notes(&mut self) {
        for note in core::mem::take(&mut self.world.notes) {
            match note {
                Note::Studied(t) => self.toast(format!("Erforscht: {}", TOPICS[t as usize].name), GREEN),
                Note::Traded(n) => self.toast(format!("Handel: {n:+} Kronen"), GOLD),
                Note::Storm(n) => self.toast(String::from(["", "Schwacher Sturm zieht auf", "Sturm zieht auf: Halbe Kraft für alles mit Strom", "Schwerer Sturm: Der Strom wird ausfallen, Dampf läuft weiter"][n as usize & 3]), RED),
                Note::Calm => self.toast(String::from("Der Sturm ist vorbei"), INK),
                Note::Settled(site) => self.toast(format!("Siedler sind angekommen: {}", site.place().name), GOLD),
                Note::Launched(class) => self.toast(format!("Von der Helling gelaufen: {}", class.design().name), GOLD),
                Note::Flown(m) => self.toast(format!("Mission erfüllt: {}", m.plan().name), GOLD),
                Note::Wish(task) => self.toast(format!("LOTSE hat einen Vorschlag: {}", LIST[task as usize % LIST.len()].name), GREEN),
                Note::Project(done) => self.toast(String::from(if done { "LOTSE hat jetzt einen eigenen Speicher" } else { "LOTSE hat sich einen Rechenkern genommen" }), GREEN),
                Note::Broke => self.toast(String::from("Die Kasse ist fast leer"), RED),
            }
        }
    }

    /// One picture, `dt` seconds after the last one.
    pub fn frame(&mut self, gl: &mut dyn Gl, pen: &mut dyn Pen, dt: f32) {
        let real = dt;
        let dt = dt.clamp(0.0, 0.25);
        if real > 0.0 {
            self.fps += (1.0 / real.max(0.001) - self.fps) * 0.1;
        }
        let scale = scale_for(self.cam.size);
        if scale != self.scale {
            self.scale = scale;
            self.painter.set_letters(gl, Letters::new(pen, scale));
        }
        // Whole milliseconds, what is left counts next time.
        let run = real.clamp(0.0, 2.0) * 1000.0 * self.speed as f32 + self.rest;
        self.rest = run - floor(run);
        self.world.advance(run as u64);
        self.read_notes();
        let step = self.cam.far * 0.75 * dt;
        let has = |keys: &[Key], list: [Key; 2]| keys.iter().any(|k| list.contains(k));
        for (list, x, y) in [([Key::Left, Key::Char('a')], -1.0, 0.0), ([Key::Right, Key::Char('d')], 1.0, 0.0), ([Key::Up, Key::Char('w')], 0.0, -1.0), ([Key::Down, Key::Char('s')], 0.0, 1.0)] {
            if has(&self.keys, list) {
                self.cam.slide(x * step, y * step);
            }
        }
        for (key, k) in [('q', 1.8), ('e', -1.8)] {
            if self.keys.contains(&Key::Char(key)) {
                self.cam.goal.1 += k * dt;
            }
        }
        self.cam.step(dt);
        let goal = if self.signal { 0.0 } else { 1.0 };
        self.fade += (goal - self.fade).clamp(-dt * 3.0, dt * 3.0);
        for t in self.toasts.iter_mut() {
            t.2 -= dt;
        }
        self.toasts.retain(|t| t.2 > 0.0);
        if self.chosen.is_some_and(|n| self.world.building(n).is_none()) {
            self.chosen = None;
        }

        let ghost = self.ghost();
        let mut plates = Plates::new(self.cam.size, self.scale);
        // The change of view is a short flash of green.
        let flash = 1.0 - (self.fade * 2.0 - 1.0).abs();
        if flash > 0.02 {
            plates.fill(Area::new(0.0, 0.0, self.cam.size[0], self.cam.size[1]), [0.25, 1.0, 0.5, flash * 0.75]);
        }
        let mut spots = Vec::new();
        if !self.bare {
            super::panels::draw(self, &self.painter.letters, &mut plates, &mut spots);
        }
        self.spots = spots;
        self.painter.draw(gl, &self.world, &self.cam, dt * self.speed as f32, 1.0 - self.fade, self.chosen, ghost.as_ref(), &plates);
    }
}
