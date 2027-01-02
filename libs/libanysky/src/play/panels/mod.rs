//! The plates around the picture: numbers above, tools below, stock at the
//! left, what is chosen at the right, and the windows in the middle.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::act::{Act, Closed, Leave, Sure, Tool, Window, GROUPS};
use super::session::Session;
use super::settings::{self, Setting};
use super::shelf;
use crate::rules::energy;
use crate::rules::goods::{self, Good};
use crate::rules::kinds::{self, holds, wants, Kind};
use crate::rules::people::{beds, needs, upgrade, LEVELS};
use crate::rules::rails::Train;
use crate::rules::research::{topic, TOPICS};
use crate::rules::trade::{asks, Deal};
use crate::rules::lotse::{self, Mode, Rule};
use crate::rules::ships::{self, Class};
use crate::rules::sites::{self, Site};
use crate::rules::space::{self, Mission};
use crate::rules::trade::Order;
use crate::rules::{goals, story, weather, Command, Refused};
use crate::math::{cos, floor, mix, sin};
use crate::view::dress::Part;
use crate::view::letters::{Font, Letters};
use crate::view::plates::*;
use crate::words;

mod bar;
mod crops;
mod drones;
mod council;
mod health;
mod security;
mod services;
pub(super) use services::morning;
pub(super) use security::tale;
mod annals;
mod projects;
mod town;
mod digger;
mod maintenance;
mod observatory;
mod paper;
mod press_lens;
mod seasons;
mod bench;
mod books;
mod cards;
mod chosen;
mod fleet;
mod homes;
mod education;
mod isles;
mod mind;
mod plants;
pub mod research;
mod start;
mod tools;

pub use start::sign_place;

type Spots = Vec<(Area, Act)>;

struct Draw<'a> {
    s: &'a Session,
    l: &'a Letters,
    p: &'a mut Plates,
    spots: &'a mut Spots,
    k: f32,
    /// A hint that must lie above everything else.
    late: Option<(f32, f32, String)>,
}

pub fn draw(s: &Session, l: &Letters, p: &mut Plates, spots: &mut Spots) {
    let mut d = Draw { s, l, k: p.scale, p, spots, late: None };
    if s.title {
        if s.window.is_none() {
            d.start();
        }
    } else {
        // Below all plates.
        if let Some(lack) = s.sought {
            d.marks(lack);
        }
        d.repair_marks();
        d.top();
        let stock_width = d.stock();
        if let Some(lack) = s.sought {
            d.sought(lack, stock_width);
        } else if s.settings.get(Setting::Goals) == 1 {
            d.goal(stock_width);
        }
        d.tools();
        d.chosen();
        d.car();
    }
    match s.window {
        Some(Window::Crops(n)) => d.crops(n),
        Some(Window::Drones(n)) => d.drones(n),
        Some(Window::Digger(n)) => d.digger(n),
        Some(Window::Council(n)) => d.council(n),
        Some(Window::Town(n)) => d.town(n),
        Some(Window::Projects(n)) => d.projects(n),
        Some(Window::Services(n)) => d.services(n),
        Some(Window::Purse(n)) => d.purse(n),
        Some(Window::Health) => d.health(),
        Some(Window::Security(n)) => d.security(n),
        Some(Window::Annual(n)) => d.annual(n),
        Some(Window::Maintenance(n)) => d.maintenance(n),
        Some(Window::Observatory(n)) => d.observatory(n),
        Some(Window::Paper) => d.paper(),
        Some(Window::Seasons) => d.seasons(),
        Some(Window::Research) => d.research(),
        Some(Window::Trade) => d.trade(),
        Some(Window::Report) => d.report(),
        Some(Window::Help) => d.help(),
        Some(Window::Plants) => d.plants(),
        Some(Window::Homes) => d.homes(),
        Some(Window::Education) => d.education(),
        Some(Window::Classes) => d.classes(),
        Some(Window::Apprentices(n)) => d.apprentices(n),
        Some(Window::Bench) => d.bench(),
        Some(Window::Plans) => d.plans(),
        Some(Window::Isles) => d.isles(),
        Some(Window::Ships) => d.ships(),
        Some(Window::Space) => d.space(),
        Some(Window::Lotse) => d.lotse(),
        Some(Window::Rules) => d.rules(),
        Some(Window::Cards(deck)) => d.cards(deck),
        Some(Window::Memories) => d.memories(),
        Some(Window::Log) => d.log(),
        Some(Window::Menu) => d.menu(),
        Some(Window::New) => d.new_game(),
        Some(Window::Saves) => d.saves(),
        Some(Window::Name) => d.rename(),
        Some(Window::Settings) => d.settings(),
        Some(Window::Sure(what)) => d.sure(what),
        None => {}
    }
    d.toasts();
    if let Some((x, y, text)) = d.late.take() {
        d.hint(x, y, &text);
    }
}

/// 12345 as 12.345.
fn number(n: i64) -> String {
    let a = n.unsigned_abs();
    let dot = words::thousands();
    let text = if a >= 1_000_000 { format!("{}{dot}{:03}{dot}{:03}", a / 1_000_000, a / 1000 % 1000, a % 1000) } else if a >= 1000 { format!("{}{dot}{:03}", a / 1000, a % 1000) } else { format!("{a}") };
    if n < 0 { format!("-{text}") } else { text }
}
pub(super) fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{} h {:02} min", s / 3600, s / 60 % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Draw<'_> {
    fn width(&self) -> f32 {
        self.p.size[0]
    }

    fn narrow(&self) -> bool {
        self.width() < 1500.0 * self.k + self.slide_width()
    }

    fn high(&self, font: Font) -> f32 {
        self.l.height[font as usize]
    }

    fn text(&mut self, font: Font, x: f32, y: f32, c: Color, text: &str) -> f32 {
        self.p.text(self.l, font, [x, y], c, text)
    }

    fn centered(&mut self, font: Font, a: Area, c: Color, text: &str) {
        let (w, h) = (self.l.width(font, text), self.high(font));
        self.text(font, a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, c, text);
    }

    fn plate(&mut self, a: Area) {
        self.p.plate(a);
        self.spots.push((a, Act::Nothing));
    }

    fn hot(&self, a: Area) -> bool {
        a.has(self.s.mouse)
    }

    fn button(&mut self, a: Area, act: Act, on: bool, text: &str) {
        let hot = self.hot(a);
        self.p.button(a, hot, on);
        self.centered(Font::Text, a, if on { [0.10, 0.06, 0.03, 1.0] } else { INK }, text);
        self.spots.push((a, act));
    }

    /// Windows that belong together, one beside the other.
    fn tabs(&mut self, a: Area, list: &[(&str, Window)]) {
        let k = self.k;
        let mut x = a.x;
        for (name, w) in list {
            let wide = self.l.width(Font::Text, name) + 28.0 * k;
            let on = self.s.window == Some(*w);
            self.button(Area::new(x, a.y, wide, 25.0 * k), if on { Act::Nothing } else { Act::Open(*w) }, on, name);
            x += wide + 5.0 * k;
        }
    }
    /// Buttons to turn pages, at the lower right corner. Returns the page.
    fn pages(&mut self, a: Area, pages: usize) -> usize {
        let k = self.k;
        let page = self.s.page.min(pages.max(1) - 1);
        if pages > 1 {
            let y = a.y + a.h - 25.0 * k;
            let x = a.x + a.w - 160.0 * k;
            self.button(Area::new(x, y, 34.0 * k, 25.0 * k), if page > 0 { Act::Page(-1) } else { Act::Nothing }, false, "<");
            self.centered(Font::Text, Area::new(x + 34.0 * k, y, 92.0 * k, 25.0 * k), INK, &say!("Seite {} / {}", page + 1, pages));
            self.button(Area::new(x + 126.0 * k, y, 34.0 * k, 25.0 * k), if page + 1 < pages { Act::Page(1) } else { Act::Nothing }, false, ">");
        }
        page
    }
    /// A button that cannot be used now says why below the mouse.
    fn deed(&mut self, a: Area, act: Act, why: Result<(), Refused>, text: &str) {
        self.button(a, act, why.is_ok(), text);
        if let (Err(why), true) = (why, self.hot(a)) {
            let wide = self.l.width(Font::Text, why.text()) + 28.0 * self.k;
            self.late = Some((a.x.min(self.width() - wide), a.y - 34.0 * self.k, String::from(why.text())));
        }
    }
    fn hint(&mut self, x: f32, y: f32, text: &str) {
        let k = self.k;
        let a = Area::new(x, y, self.l.width(Font::Text, text) + 20.0 * k, self.high(Font::Text) + 10.0 * k);
        self.plate(a);
        self.text(Font::Text, a.x + 10.0 * k, a.y + 5.0 * k, INK, text);
    }

    /// One good with its picture and name. Returns how wide it is.
    fn good(&mut self, x: f32, y: f32, good: Good, n: u16, c: Color, named: bool) -> f32 {
        let k = self.k;
        let mut at = x;
        if n > 1 || !named {
            at += self.text(Font::Text, at, y, c, &format!("{}", n)) + 3.0 * k;
        }
        let icon = Area::new(at, y - 2.0 * k, 20.0 * k, 20.0 * k);
        self.p.icon(good_icon(good), icon, 1.0);
        at += 22.0 * k;
        if named {
            at += self.text(Font::Text, at, y, c, good.name());
        }
        at - x
    }

    /// A price. Where there is no room for names, they appear below the mouse.
    fn cost(&mut self, x: f32, y: f32, crowns: i64, list: &[(Good, u16)], named: bool) {
        let k = self.k;
        let w = &self.s.world;
        if crowns == 0 && list.is_empty() {
            self.text(Font::Text, x, y, GREEN, "kostenlos");
            return;
        }
        let mut at = x + self.text(Font::Text, x, y, if w.crowns < crowns { RED } else { GOLD }, &say!("{} Kronen", number(crowns)));
        for (good, n) in list {
            at += 10.0 * k;
            let c = if w.stock[*good as usize] < i32::from(*n) { RED } else { INK };
            let wide = self.good(at, y, *good, *n, c, named);
            if !named && self.hot(Area::new(at, y - 4.0 * k, wide, 24.0 * k)) {
                self.late = Some((at, y - 34.0 * k, say!("{} {}, vorhanden: {}", n, good.name(), w.stock[*good as usize])));
            }
            at += wide;
        }
    }

    fn recipe(&mut self, x: f32, y: f32, kind: Kind, speed: i32) {
        let k = self.k;
        let Some(r) = &kind.spec().recipe else { return };
        let mut at = x;
        for (i, (good, n)) in r.takes.iter().enumerate() {
            if i > 0 {
                at += self.text(Font::Text, at + 5.0 * k, y, PALE, "+") + 10.0 * k;
            }
            at += self.good(at, y, *good, *n, INK, true);
        }
        at += self.text(Font::Text, at + 6.0 * k, y, GOLD, "→") + 12.0 * k;
        for (i, (good, n)) in r.gives.iter().enumerate() {
            if i > 0 {
                at += self.text(Font::Text, at + 5.0 * k, y, PALE, "+") + 10.0 * k;
            }
            at += self.good(at, y, *good, *n, INK, true);
        }
        if let Some(most) = kind.boils() {
            at += self.text(Font::Text, at, y, INK, &say!("{} kW Dampf", most));
        }
        // The cycle on the plate assumes a full supply.
        let tenths = (r.ms + speed as u32 / 2) / speed as u32;
        let seconds = if tenths % 10 == 0 { format!("{}", tenths / 10) } else { format!("{}{}{}", tenths / 10, words::comma(), tenths % 10) };
        self.text(Font::Small, at + 8.0 * k, y + 2.0 * k, PALE, &say!("alle {} s", seconds));
    }

    /// A window in the middle, a machine of its own: works above, glass for the
    /// content, switches below. Returns where the content begins; `w` and `h`
    /// are what it needs, `note` something important for the plate below.
    fn window(&mut self, w: f32, h: f32, title: &str, note: &str) -> Area {
        let k = self.k;
        const TOP: f32 = 58.0;
        let from = 50.0 * k;
        let (w, h) = (((w + 68.0) * k).min(self.width() - 8.0 * k), h * k);
        let foot = if self.p.size[1] - from >= h + (TOP + 58.0) * k { 40.0 } else { 14.0 };
        let all = h + (TOP + 18.0 + foot) * k;
        let a = Area::new(floor((self.width() - w) / 2.0), floor(((self.p.size[1] - all) / 2.0).max(from)), floor(w), floor(all));
        self.p.fill(Area::new(a.x + 5.0 * k, a.y + 7.0 * k, a.w, a.h), [0.0, 0.0, 0.0, 0.45]);
        self.p.iron(a.inner(3.0 * k));
        self.spots.push((a, Act::Nothing));
        let (l, r, b) = (a.x, a.x + a.w, a.y + a.h);
        // Strips of old copper at both sides, gears that turn in the corners.
        for x in [l + 7.0 * k, r - 21.0 * k] {
            self.p.part(Part::Patina, Area::new(x, a.y + TOP * k, 14.0 * k, a.h - (TOP + foot) * k), 0.95);
        }
        for (part, x, y) in [(Part::Gear, l + 40.0 * k, a.y + 36.0 * k), (Part::Small, l + 82.0 * k, a.y + 24.0 * k)] {
            self.p.piece(part, [x + 2.0 * k, y + 3.0 * k], 0.12);
            self.p.piece(part, [x, y], 0.95);
        }
        let glass = Area::new(l + 22.0 * k, a.y + TOP * k, a.w - 44.0 * k, h + 18.0 * k);
        self.p.glass(glass.inner(2.0 * k));
        self.p.frame(glass, false);
        // The name on its plate, a lamp beside it, a dial.
        let wide = self.l.width(Font::Title, title) + 56.0 * k;
        let name = Area::new(l + 108.0 * k, a.y + 14.0 * k, wide, 34.0 * k);
        self.p.name(name);
        self.centered(Font::Title, name, [0.16, 0.10, 0.05, 1.0], title);
        let free = r - 100.0 * k - (name.x + name.w);
        if free > 110.0 * k {
            self.p.vessel([name.x + name.w + free / 2.0, a.y + 31.0 * k], 100.0 * k, self.s.clock);
        }
        self.p.gauge([r - 74.0 * k, a.y + 31.0 * k], 20.0 * k, 0.45 + 0.05 * sin(self.s.clock * 2.1));
        if foot > 20.0 {
            let y = b - 22.0 * k;
            self.p.piece(Part::Knob, [l + 60.0 * k, y], 1.0);
            self.p.piece(Part::Amber, [l + 96.0 * k, y], 1.0);
            self.p.piece(Part::Green, [l + 114.0 * k, y], 1.0);
            // Without anything to say it bears the name of the maker.
            let (note, ink) = if note.is_empty() { ("anySky", [0.20, 0.13, 0.06, 1.0]) } else { (note, [0.42, 0.05, 0.02, 1.0]) };
            let wide = self.l.width(Font::Text, note).max(74.0 * k) + 46.0 * k;
            let plate = Area::new(a.x + (a.w - wide) / 2.0, y - 13.0 * k, wide, 26.0 * k);
            self.p.name(plate);
            self.centered(Font::Text, plate, ink, note);
            self.p.piece(Part::Green, [r - 116.0 * k, y], 0.45);
            self.p.piece(Part::Amber, [r - 98.0 * k, y], 1.0);
            self.p.piece(Part::Lever, [r - 62.0 * k, y - 2.0 * k], 1.0);
        }
        self.p.frame(a, true);
        self.button(Area::new(r - 46.0 * k, a.y + 32.0 * k, 26.0 * k, 24.0 * k), Act::Close, false, "×");
        Area::new(glass.x + 12.0 * k, glass.y + 10.0 * k, glass.w - 24.0 * k, h)
    }
}
