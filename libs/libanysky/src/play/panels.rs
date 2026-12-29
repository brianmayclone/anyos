//! The plates around the picture: numbers above, tools below, stock at the
//! left, what is chosen at the right, and the windows in the middle.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::act::{Act, Tool, Window, GROUPS};
use super::session::Session;
use crate::rules::energy::BOILER;
use crate::rules::goods::{self, Good};
use crate::rules::kinds::{holds, wants, Kind};
use crate::rules::people::{beds, needs, upgrade, LEVELS};
use crate::rules::rails::Train;
use crate::rules::research::{topic, TOPICS};
use crate::rules::trade::{asks, Deal};
use crate::rules::{goals, weather, World};
use crate::math::{floor, sin};
use crate::view::dress::Part;
use crate::view::letters::{Font, Letters};
use crate::view::plates::*;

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
    d.top();
    d.stock();
    d.goal();
    d.tools();
    d.chosen();
    d.toasts();
    match s.window {
        Some(Window::Research) => d.research(),
        Some(Window::Trade) => d.trade(),
        Some(Window::Report) => d.report(),
        Some(Window::Help) => d.help(),
        None => {}
    }
    if let Some((x, y, text)) = d.late.take() {
        d.hint(x, y, &text);
    }
}

/// 12345 as 12.345.
fn number(n: i64) -> String {
    let a = n.unsigned_abs();
    let text = if a >= 1_000_000 { format!("{}.{:03}.{:03}", a / 1_000_000, a / 1000 % 1000, a % 1000) } else if a >= 1000 { format!("{}.{:03}", a / 1000, a % 1000) } else { format!("{a}") };
    if n < 0 { format!("-{text}") } else { text }
}
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{} h {:02} min", s / 3600, s / 60 % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Draw<'_> {
    fn width(&self) -> f32 {
        self.p.size[0]
    }
    fn narrow(&self) -> bool {
        self.width() < 1080.0 * self.k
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

    fn top(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let h = 46.0 * k;
        // In narrow windows the buttons get a row of their own.
        let below = self.narrow();
        let bar = Area::new(-8.0 * k, -12.0 * k, self.width() + 16.0 * k, h + 14.0 * k);
        self.p.fill(Area::new(0.0, h + 2.0 * k, self.width(), 4.0 * k), [0.0, 0.0, 0.0, 0.35]);
        self.p.iron(bar);
        self.p.frame(bar, false);
        self.spots.push((bar, Act::Nothing));
        let mut x = 12.0 * k;
        let (y1, y2) = (6.0 * k, 22.0 * k);
        let mut pair = |d: &mut Self, name: &str, value: &str, c: Color, least: f32| {
            let a = d.text(Font::Small, x, y1, PALE, name);
            let b = d.text(Font::Text, x, y2, c, value);
            x += a.max(b).max(least * k) + 16.0 * k;
        };
        pair(self, "Kronen", &number(w.crowns), GOLD, 52.0);
        for (level, name) in LEVELS.iter().enumerate() {
            let (people, jobs) = (w.people(level as u8 + 1), w.jobs(level as u8));
            if level > 0 && people == 0 && jobs == 0 {
                continue;
            }
            pair(self, name, &format!("{people} / {jobs}"), if people < jobs { RED } else { INK }, 54.0);
        }
        let (tons, most) = w.weight();
        let sum = |power: bool| w.nets.iter().filter(|n| n.power == power).fold((0, 0), |a, n| (a.0 + n.supply, a.1 + n.demand));
        for (name, (supply, demand)) in [("Dampf", sum(false)), ("Strom", sum(true)), ("Last", (most, tons))] {
            if supply == 0 && demand == 0 {
                continue;
            }
            let r = 16.0 * k;
            let short = demand > supply;
            self.p.gauge([x + r, 22.0 * k], r, demand as f32 / supply.max(1) as f32 * 0.8, short);
            let unit = if name == "Last" { "t" } else { "kW" };
            let a = self.text(Font::Small, x + 2.4 * r, y1, PALE, name);
            let b = self.text(Font::Text, x + 2.4 * r, y2, if short { RED } else { INK }, &format!("{demand} / {supply} {unit}"));
            x += 2.4 * r + a.max(b) + 16.0 * k;
        }

        self.ornaments(x, h);
        let by = if below { h + 8.0 * k } else { 8.0 * k };
        let mut x = self.width() - 10.0 * k;
        let bh = 28.0 * k;
        let mut right = |d: &mut Self, text: &str, act: Act, on: bool| {
            let w = d.l.width(Font::Text, text) + 16.0 * k;
            x -= w;
            d.button(Area::new(x, by, w, bh), act, on, text);
            x -= 5.0 * k;
        };
        right(self, "?", Act::Open(Window::Help), self.s.window == Some(Window::Help));
        right(self, "Signal", Act::View, self.s.signal);
        right(self, "Handel", Act::Open(Window::Trade), self.s.window == Some(Window::Trade));
        right(self, "Forschung", Act::Open(Window::Research), self.s.window == Some(Window::Research));
        for (n, name) in [(4, "×4"), (2, "×2"), (1, "×1"), (0, "II")] {
            right(self, name, Act::Speed(n), self.s.speed == n);
        }
        // Weather and storm warning below the bar.
        let now = w.now;
        let (begin, end, strength) = weather::next_storm(w.seed, now);
        let name = ["", "Schwacher Sturm", "Sturm", "Schwerer Sturm"][strength as usize & 3];
        let (text, c) = if now >= begin && now < end { (format!("{name}: noch {}", clock(end - now)), RED) } else if begin - now < 180_000 { (format!("{name} in {}", clock(begin - now)), GOLD) } else {
            let day = now / weather::DAY + 1;
            (format!("Tag {day}, {}, Wind {} kW", if weather::sun(now) > 0 { "hell" } else { "Nacht" }, weather::wind(w.seed, now)), INK)
        };
        let wide = self.l.width(Font::Small, &text) + 20.0 * k;
        let a = Area::new(self.width() - wide - 8.0 * k, if below { by + bh } else { h } + 6.0 * k, wide, self.high(Font::Small) + 10.0 * k);
        self.plate(a);
        self.text(Font::Small, a.x + 10.0 * k, a.y + 5.0 * k, c, &text);
        if self.s.show_fps {
            self.text(Font::Small, a.x, a.y + a.h + 4.0 * k, INK, &format!("{:.0} FPS", self.s.fps));
        }
    }

    /// Works between the numbers and the buttons, as far as there is room.
    fn ornaments(&mut self, left: f32, h: f32) {
        let k = self.k;
        let right = self.width() - if self.narrow() { 6.0 } else { 408.0 } * k;
        let (mid, y) = ((left + right) / 2.0, h / 2.0 - 1.0 * k);
        if right - left > 120.0 * k {
            self.p.piece(Part::Tube, [mid, y], 1.0);
        }
        if right - left > 230.0 * k {
            for (x, dy, part) in [(-78.0, 3.0, Part::Small), (78.0, 3.0, Part::Small), (-50.0, 0.0, Part::Screw), (50.0, 0.0, Part::Screw)] {
                self.p.piece(part, [mid + x * k, y + dy * k], 0.9);
            }
        }
    }

    fn stock(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let show: Vec<Good> = goods::ALL.into_iter().filter(|g| w.stock[*g as usize] > 0 || w.made[*g as usize] > 0).collect();
        let row = 22.0 * k;
        let a = Area::new(8.0 * k, 54.0 * k, self.stock_width(), row * show.len() as f32 + 26.0 * k);
        self.plate(a);
        let room = w.room();
        for (i, good) in show.into_iter().enumerate() {
            let y = a.y + 13.0 * k + i as f32 * row;
            let n = w.stock[good as usize];
            self.p.icon(good_icon(good), Area::new(a.x + 14.0 * k, y, 20.0 * k, 20.0 * k), 1.0);
            let c = if n == 0 { RED } else if n >= room { GOLD } else { INK };
            self.text(Font::Text, a.x + 39.0 * k, y + 1.0 * k, if n == 0 { PALE } else { INK }, good.name());
            let count = format!("{n}");
            let wide = self.l.width(Font::Text, &count);
            self.text(Font::Text, a.x + a.w - 15.0 * k - wide, y + 1.0 * k, c, &count);
            let line = Area::new(a.x, y, a.w, row);
            if self.hot(line) {
                let text = format!("{}: {n} von {room}", good.name());
                self.hint(a.x + a.w + 6.0 * k, y, &text);
            }
        }
    }
    /// Wide enough for every name and a number beside it.
    fn stock_width(&self) -> f32 {
        let name = goods::ALL.iter().map(|g| self.l.width(Font::Text, g.name())).fold(0.0f32, f32::max);
        name + self.l.width(Font::Text, "0000") + 64.0 * self.k
    }
    fn hint(&mut self, x: f32, y: f32, text: &str) {
        let k = self.k;
        let a = Area::new(x, y, self.l.width(Font::Text, text) + 20.0 * k, self.high(Font::Text) + 10.0 * k);
        self.plate(a);
        self.text(Font::Text, a.x + 10.0 * k, a.y + 5.0 * k, INK, text);
    }

    fn goal(&mut self) {
        let k = self.k;
        let Some((n, goal)) = goals::next(&self.s.world) else { return };
        // In narrow windows the buttons are beside it.
        let a = Area::new(14.0 * k + self.stock_width(), 54.0 * k, if self.narrow() { 192.0 } else { 300.0 } * k, 0.0);
        // Measure first: the plate must lie below its text.
        let mut probe = Plates::new(self.p.size, k);
        let high = probe.block(self.l, Font::Small, [0.0; 2], a.w - 34.0 * k, INK, goal.text);
        let a = Area { h: high + self.high(Font::Text) + 28.0 * k, ..a };
        self.plate(a);
        let x = a.x + 18.0 * k;
        self.text(Font::Text, x, a.y + 12.0 * k, GOLD, &format!("{}. {}", n + 1, goal.title));
        self.p.block(self.l, Font::Small, [x, a.y + 14.0 * k + self.high(Font::Text)], a.w - 34.0 * k, INK, goal.text);
    }

    /// One good with its picture and name. Returns how wide it is.
    fn good(&mut self, x: f32, y: f32, good: Good, n: u16, c: Color, named: bool) -> f32 {
        let k = self.k;
        let mut at = x;
        if n > 1 || !named {
            at += self.text(Font::Text, at, y, c, &format!("{n}")) + 3.0 * k;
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
        let mut at = x + self.text(Font::Text, x, y, if w.crowns < crowns { RED } else { GOLD }, &format!("{} Kronen", number(crowns)));
        for (good, n) in list {
            at += 10.0 * k;
            let c = if w.stock[*good as usize] < i32::from(*n) { RED } else { INK };
            let wide = self.good(at, y, *good, *n, c, named);
            if !named && self.hot(Area::new(at, y - 4.0 * k, wide, 24.0 * k)) {
                self.late = Some((at, y - 34.0 * k, format!("{n} {}, vorhanden: {}", good.name(), w.stock[*good as usize])));
            }
            at += wide;
        }
    }

    fn recipe(&mut self, x: f32, y: f32, kind: Kind) {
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
        if kind == Kind::Boiler {
            at += self.text(Font::Text, at, y, INK, "100 kW Dampf");
        }
        self.text(Font::Small, at + 8.0 * k, y + 2.0 * k, PALE, &format!("alle {} s", r.ms / 1000));
    }

    fn tools(&mut self) {
        let k = self.k;
        let (size, gap) = (52.0 * k, 5.0 * k);
        let tab = 26.0 * k;
        let bottom = self.p.size[1] - 8.0 * k;
        let tabs = 104.0 * k * GROUPS.len() as f32;
        let x0 = (self.width() - tabs) / 2.0;
        let foot = Area::new(x0 - 12.0 * k, bottom - tab - 9.0 * k, tabs + 20.0 * k, tab + 18.0 * k);
        self.p.iron(foot.inner(3.0 * k));
        self.p.frame(foot, false);
        self.spots.push((foot, Act::Nothing));
        for (i, g) in GROUPS.iter().enumerate() {
            let a = Area::new(x0 + i as f32 * 104.0 * k, bottom - tab, 100.0 * k, tab);
            self.button(a, Act::Group(i), self.s.group == Some(i), g.name);
        }
        let Some(g) = self.s.group.and_then(|n| GROUPS.get(n)) else { return };
        let wide = (size + gap) * g.tools.len() as f32 - gap;
        let a = Area::new((self.width() - wide) / 2.0 - 10.0 * k, bottom - tab - size - 33.0 * k, wide + 20.0 * k, size + 18.0 * k);
        self.p.iron(a.inner(3.0 * k));
        self.p.frame(a, false);
        self.spots.push((a, Act::Nothing));
        let mut about = None;
        for (i, tool) in g.tools.iter().enumerate() {
            let c = Area::new(a.x + 10.0 * k + i as f32 * (size + gap), a.y + 9.0 * k, size, size);
            let hot = self.hot(c);
            let open = tool.topic().is_none_or(|t| self.s.world.knows(t)) || (*tool == Tool::Cable && self.s.world.knows(crate::rules::research::Topic::Turbines));
            self.p.slot(c, hot, self.s.tool == Some(*tool));
            self.p.icon(tool.icon(), c.inner(6.0 * k), if open { 1.0 } else { 0.28 });
            self.spots.push((c, Act::Pick(*tool)));
            if hot {
                about = Some(*tool);
            }
        }
        if let Some(tool) = about.or(self.s.tool) {
            self.about(tool, a.y - 8.0 * k);
        }
    }

    /// What a tool is good for, above the tools.
    fn about(&mut self, tool: Tool, bottom: f32) {
        let k = self.k;
        let wide = 450.0 * k;
        let spec = if let Tool::Build(kind) = tool { Some((kind, kind.spec())) } else { None };
        let (title, line) = (self.high(Font::Title), self.high(Font::Text) + 6.0 * k);
        let mut probe = Plates::new(self.p.size, k);
        let words = probe.block(self.l, Font::Text, [0.0; 2], wide - 40.0 * k, INK, tool.text());
        let locked = tool.topic().filter(|t| !self.s.world.knows(*t) && !(tool == Tool::Cable && self.s.world.knows(crate::rules::research::Topic::Turbines)));
        let rows = spec.map_or(0.0, |(_, s)| 2.0 + f32::from(u8::from(s.recipe.is_some()))) + f32::from(u8::from(locked.is_some()));
        let h = title + words + rows * line + 32.0 * k;
        let a = Area::new((self.width() - wide) / 2.0, bottom - h, wide, h);
        self.plate(a);
        let x = a.x + 20.0 * k;
        let mut y = a.y + 13.0 * k;
        self.text(Font::Title, x, y, GOLD, tool.name());
        y += title + 2.0 * k;
        y += self.p.block(self.l, Font::Text, [x, y], wide - 40.0 * k, INK, tool.text()) + 5.0 * k;
        if let Some((kind, s)) = spec {
            if s.recipe.is_some() {
                self.recipe(x, y, kind);
                y += line;
            }
            let mut parts: Vec<String> = Vec::new();
            for (n, unit) in [(s.steam, "kW Dampf"), (s.power, "kW Strom"), (i32::from(s.workers), LEVELS[usize::from(s.crew)]), (s.tons, "t"), (s.upkeep as i32, "Kronen/min")] {
                if n > 0 {
                    parts.push(format!("{n} {unit}"));
                }
            }
            self.text(Font::Small, x, y + 2.0 * k, PALE, &parts.join("  ·  "));
            y += line;
            self.cost(x, y, s.crowns, s.goods, true);
            y += line;
        }
        if let Some(t) = locked {
            self.text(Font::Text, x, y, RED, &format!("Erst erforschen: {}", TOPICS[t as usize].name));
        }
    }

    fn chosen(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let Some((n, b)) = self.s.chosen.and_then(|n| Some((n, w.building(n)?))) else { return };
        let spec = b.kind.spec();
        let wide = 280.0 * k;
        let line = self.high(Font::Text) + 7.0 * k;
        let house = b.kind == Kind::House;
        let trouble = goals::trouble(w, n);
        let rows = 1.0
            + spec.recipe.as_ref().map_or(0.0, |r| (r.takes.len() + r.gives.len()) as f32 + 1.0)
            + if house { needs(b.level).len() as f32 + 1.0 } else { 0.0 }
            + f32::from(u8::from(b.kind == Kind::Depot))
            + if b.kind == Kind::Station { 7.0 } else { 0.0 }
            + f32::from(u8::from(spec.steam > 0 || spec.power > 0))
            + if b.kind == Kind::Boiler { 3.0 } else { 0.0 };
        let better = if house { upgrade(b.level) } else { None };
        let h = self.high(Font::Title) + rows * line + 72.0 * k + if better.is_some() { line * 2.0 } else { 0.0 };
        let a = Area::new(self.width() - wide - 8.0 * k, if self.narrow() { 120.0 } else { 92.0 } * k, wide, h);
        self.plate(a);
        let x = a.x + 20.0 * k;
        let mut y = a.y + 14.0 * k;
        self.p.piece(Part::Dial, [a.x + a.w - 34.0 * k, a.y + 34.0 * k], 1.0);
        let speed = if b.kind == Kind::Boiler { boiler_load(w, n) as f32 / BOILER as f32 } else if !b.on { 0.0 } else if b.runs() { if spec.recipe.is_some() { f32::from(b.rate) / 1000.0 } else { 1.0 } } else { 0.0 };
        self.p.needle([a.x + a.w - 34.0 * k, a.y + 34.0 * k], 20.0 * k, speed, false);
        self.text(Font::Title, x, y, GOLD, &if house { format!("Haus: {}", LEVELS[usize::from(b.level.clamp(1, 4)) - 1]) } else { String::from(spec.name) });
        y += self.high(Font::Title) + 4.0 * k;
        match trouble {
            Some((text, good)) => {
                let t = good.map_or(String::from(text), |g| format!("{text} {}", g.name()));
                self.text(Font::Text, x, y, if b.on { RED } else { PALE }, &t);
            }
            None => { self.text(Font::Text, x, y, GREEN, if house { "Zufrieden" } else { "Läuft" }); }
        }
        y += line;
        if let Some(r) = &spec.recipe {
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), b.progress(w.now), [0.92, 0.64, 0.24, 1.0]);
            y += line;
            let rows = r.takes.iter().zip(b.has).map(|(t, n)| (t.0, n, wants(b.kind, t.0))).chain(r.gives.iter().zip(b.done).map(|(t, n)| (t.0, n, holds(b.kind, t.0))));
            for (good, n, most) in rows.collect::<Vec<_>>() {
                self.p.icon(good_icon(good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), 1.0);
                self.text(Font::Text, x + 26.0 * k, y, INK, good.name());
                self.text(Font::Text, x + 180.0 * k, y, PALE, &format!("{n} / {most}"));
                y += line;
            }
        }
        if spec.steam > 0 || spec.power > 0 {
            let power = spec.power > 0;
            let (need, name) = if power { (spec.power, "Strom") } else { (spec.steam, "Dampf") };
            let share = w.net_of(n, power).map_or(0, |t| t.share) / 10;
            self.text(Font::Text, x, y, INK, &format!("{name}: {need} kW, bekommt {share} %"));
            y += line;
        }
        if b.kind == Kind::Boiler {
            let load = boiler_load(w, n);
            let (demand, supply) = w.net_of(n, false).map_or((0, 0), |t| (t.demand, t.supply));
            let short = demand > supply;
            self.text(Font::Text, x, y, INK, &format!("Abgerufen: {load} von {BOILER} kW"));
            y += line;
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), load as f32 / BOILER as f32, if short { RED } else { GREEN });
            y += line;
            self.text(Font::Text, x, y, if short { RED } else { PALE }, &format!("Bedarf im Netz: {demand} von {supply} kW"));
            y += line;
        }
        if b.kind == Kind::Depot {
            let busy = b.carts.iter().filter(|c| c.trip != crate::rules::carts::Trip::Idle).count();
            self.text(Font::Text, x, y, INK, &format!("{busy} von {} Karren unterwegs", b.carts.len()));
            y += line;
        }
        if b.kind == Kind::Station {
            self.station(x, y, wide - 40.0 * k, line, n);
        }
        if house {
            self.text(Font::Text, x, y, INK, &format!("{} von {} Bewohnern", b.people, beds(b.level)));
            y += line;
            for (i, (good, _)) in needs(b.level).iter().enumerate() {
                let there = b.content & (1 << i) != 0;
                self.p.icon(good_icon(*good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), if there { 1.0 } else { 0.4 });
                self.text(Font::Text, x + 26.0 * k, y, if there { INK } else { RED }, good.name());
                y += line;
            }
        }
        if let Some((crowns, goods, _)) = better {
            self.cost(x, y, crowns, &goods, false);
            y += line;
            if let Err(why) = w.can_upgrade(n) {
                self.text(Font::Small, x, y, PALE, why.text());
            }
        }
        let by = a.y + a.h - 42.0 * k;
        let half = (wide - 46.0 * k) / 2.0;
        if better.is_some() {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Upgrade, w.can_upgrade(n).is_ok(), "Aufwerten");
        } else if spec.workers > 0 {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Switch, false, if b.on { "Anhalten" } else { "Anschalten" });
        }
        if b.kind != Kind::Heart {
            self.button(Area::new(x + half + 6.0 * k, by, half, 26.0 * k), Act::Remove, false, "Abreißen");
        }
    }

    /// The train on the line of this station, or those that can be bought.
    fn station(&mut self, x: f32, y: f32, wide: f32, line: f32, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let mut y = y;
        if let Some(t) = w.line_of(n).and_then(|l| w.train(l.train?)) {
            let name = if t.large { "Große Lok" } else { "Kleine Lok" };
            let what = if !t.stands { "fährt" } else if t.shunts > 0 { "rangiert" } else { "hält" };
            self.text(Font::Text, x, y, GOLD, &format!("{name} {what}"));
            y += line;
            self.text(Font::Text, x, y, INK, &format!("Ladung: {} von {}", t.count(), Train::space(t.large)));
            y += line;
            let mut list: Vec<(u16, Good)> = goods::ALL.into_iter().map(|g| (t.load[g as usize], g)).filter(|l| l.0 > 0).collect();
            list.sort_unstable_by(|a, b| b.cmp(a));
            for (i, (n, good)) in list.into_iter().take(6).enumerate() {
                self.good(x + (i % 2) as f32 * wide / 2.0, y + (i / 2) as f32 * line, good, n.max(2), INK, true);
            }
            y += 3.0 * line;
            self.button(Area::new(x, y, wide, 24.0 * k), Act::SellTrain, false, "Zug verkaufen");
            return;
        }
        for (large, name) in [(false, "Kleine Lok"), (true, "Große Lok")] {
            let (crowns, list) = Train::price(large);
            let why = w.can_buy_train(n, large).err();
            self.button(Area::new(x, y, wide, 24.0 * k), Act::Train(large), why.is_none(), &format!("{name}, {} Waren", Train::space(large)));
            y += line + 6.0 * k;
            match why {
                Some(why) => { self.p.block(self.l, Font::Small, [x, y], wide, PALE, why.text()); }
                None => self.cost(x, y, crowns, list, false),
            }
            y += line;
        }
    }

    fn toasts(&mut self) {
        let k = self.k;
        let mut y = 124.0 * k;
        for (text, c, left) in self.s.toasts.iter().rev() {
            let w = self.l.width(Font::Text, text) + 28.0 * k;
            let a = Area::new((self.width() - w) / 2.0, y, w, self.high(Font::Text) + 12.0 * k);
            self.p.plate(a);
            self.text(Font::Text, a.x + 14.0 * k, a.y + 6.0 * k, [c[0], c[1], c[2], left.min(1.0)], text);
            y += a.h + 6.0 * k;
        }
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
            self.p.piece(Part::Tube, [name.x + name.w + free / 2.0, a.y + 31.0 * k], 1.0);
        }
        self.p.gauge([r - 74.0 * k, a.y + 31.0 * k], 20.0 * k, 0.45 + 0.05 * sin((self.s.world.now % 600_000) as f32 * 0.0021), false);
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

    fn research(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let note = if w.count(Kind::Lab) == 0 { "Dafür brauchst du ein Labor." } else { "" };
        let a = self.window(760.0, 420.0, "Forschung", note);
        let (cw, ch) = ((a.w - 20.0 * k) / 3.0, 78.0 * k);
        for (i, t) in TOPICS.iter().enumerate() {
            let Some(id) = topic(i as u8) else { continue };
            let c = Area::new(a.x + (i % 3) as f32 * (cw + 10.0 * k), a.y + (i / 3) as f32 * (ch + 7.0 * k), cw, ch);
            let known = w.knows(id);
            let open = t.after.is_none_or(|t| w.knows(t));
            let busy = w.studying.filter(|s| s.0 == id);
            let hot = self.hot(c) && open && !known;
            self.p.button(c, hot, false);
            if known {
                self.p.fade(c.inner(4.0 * k), [0.13, 0.22, 0.13, 1.0], [0.09, 0.15, 0.09, 1.0]);
            }
            let dim = if open || known { INK } else { [0.48, 0.43, 0.36, 1.0] };
            let x = c.x + 9.0 * k;
            self.text(Font::Text, x, c.y + 5.0 * k, if known { GREEN } else if open { GOLD } else { dim }, t.name);
            self.p.block(self.l, Font::Small, [x, c.y + 22.0 * k], cw - 14.0 * k, dim, t.text);
            if let Some((_, since, until)) = busy {
                self.p.bar(Area::new(x, c.y + 58.0 * k, cw - 18.0 * k, 10.0 * k), (w.now - since) as f32 / (until - since).max(1) as f32, [0.45, 0.9, 0.5, 1.0]);
            } else if known {
                self.text(Font::Small, x, c.y + 55.0 * k, GREEN, "Erforscht");
            } else if let Some(after) = t.after.filter(|_| !open) {
                self.text(Font::Small, x, c.y + 55.0 * k, dim, &format!("Nach: {}", TOPICS[after as usize].name));
            } else {
                self.cost(x, c.y + 54.0 * k, t.crowns, t.goods, false);
            }
            self.spots.push((c, if open && !known { Act::Study(id) } else { Act::Nothing }));
        }
    }

    fn trade(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(620.0, 424.0, "Handel", "");
        let hint = if w.count(Kind::Dock) == 0 { "Ohne Lufthafen kommt niemand." } else { "Alle 3 Minuten legt ein Luftschiff an und nimmt oder bringt bis zu 40 Stück je Ware." };
        self.text(Font::Small, a.x, a.y - 4.0 * k, if w.count(Kind::Dock) == 0 { RED } else { PALE }, hint);
        let row = 27.0 * k;
        for (i, good) in goods::ALL.into_iter().enumerate() {
            let y = a.y + 18.0 * k + i as f32 * row;
            let o = w.orders[good as usize];
            self.p.icon(good_icon(good), Area::new(a.x, y, 22.0 * k, 22.0 * k), 1.0);
            self.text(Font::Text, a.x + 30.0 * k, y + 2.0 * k, INK, good.name());
            self.text(Font::Text, a.x + 134.0 * k, y + 2.0 * k, PALE, &format!("{}", w.stock[good as usize]));
            let name = match o.deal { Deal::None => "–", Deal::Sell => "Verkaufen über", Deal::Buy => "Kaufen bis" };
            self.button(Area::new(a.x + 186.0 * k, y, 128.0 * k, 23.0 * k), Act::Deal(good), o.deal != Deal::None, name);
            if o.deal != Deal::None {
                self.button(Area::new(a.x + 324.0 * k, y, 28.0 * k, 23.0 * k), Act::Level(good, -10), false, "–");
                self.centered(Font::Text, Area::new(a.x + 352.0 * k, y, 48.0 * k, 23.0 * k), INK, &format!("{}", o.level));
                self.button(Area::new(a.x + 400.0 * k, y, 28.0 * k, 23.0 * k), Act::Level(good, 10), false, "+");
            }
            let price = match o.deal { Deal::Buy => format!("{} Kronen", asks(good)), _ => format!("{} Kronen", good.price()) };
            self.text(Font::Text, a.x + 446.0 * k, y + 2.0 * k, GOLD, &price);
        }
    }

    fn report(&mut self) {
        let k = self.k;
        let Some(r) = &self.s.report else { return };
        let list: Vec<(Good, u64)> = goods::ALL.into_iter().map(|g| (g, r.made[g as usize])).filter(|t| t.1 > 0).collect();
        let rows = list.len().div_ceil(2) as f32;
        let a = self.window(490.0, 96.0 + rows * 26.0, "Während du weg warst", "");
        self.text(Font::Text, a.x, a.y, INK, &format!("Die Fabrik lief {} ohne dich.", clock(r.away)));
        self.text(Font::Text, a.x, a.y + 24.0 * k, GOLD, &format!("Eingenommen: {} Kronen", number(r.earned)));
        for (i, (good, n)) in list.iter().enumerate() {
            let (x, y) = (a.x + (i % 2) as f32 * 215.0 * k, a.y + 56.0 * k + (i / 2) as f32 * 26.0 * k);
            self.p.icon(good_icon(*good), Area::new(x, y, 22.0 * k, 22.0 * k), 1.0);
            self.text(Font::Text, x + 30.0 * k, y + 2.0 * k, INK, good.name());
            self.text(Font::Text, x + 140.0 * k, y + 2.0 * k, GREEN, &format!("+{}", number(*n as i64)));
        }
        self.button(Area::new(a.x + a.w / 2.0 - 60.0 * k, a.y + a.h - 28.0 * k, 120.0 * k, 28.0 * k), Act::Close, true, "Weiter");
    }

    fn help(&mut self) {
        let k = self.k;
        const KEYS: [(&str, &str); 11] = [
            ("Linke Taste", "wählen, bauen, Wege und Leitungen ziehen, Insel schieben"),
            ("Rechte Taste", "ziehen dreht den Blick, klicken legt das Werkzeug weg"),
            ("Mausrad", "näher und weiter"),
            ("W A S D, Pfeile", "über die Insel fahren"),
            ("Q und E", "Blick drehen"),
            ("R", "Gebäude drehen"),
            ("Tab", "Signalansicht: Grün läuft, Bernstein wartet, Rot steht"),
            ("X", "abreißen"),
            ("F und H", "Forschung und Handel"),
            ("1 bis 5", "Gruppen der Werkzeuge"),
            ("Leertaste", "Zeit anhalten"),
        ];
        let a = self.window(620.0, 276.0, "Bedienung", "");
        for (i, (key, text)) in KEYS.iter().enumerate() {
            let y = a.y + i as f32 * 25.0 * k;
            self.text(Font::Text, a.x, y, GOLD, key);
            self.text(Font::Text, a.x + 136.0 * k, y, INK, text);
        }
    }
}

/// Kilowatts this boiler gives at the moment. All burning boilers of a net
/// carry the same part of the load, with what the pipes lose.
fn boiler_load(w: &World, n: u16) -> i32 {
    let burns = w.building(n).is_some_and(|b| b.work.is_some());
    w.net_of(n, false).filter(|_| burns).map_or(0, |t| {
        // What comes out of the stores is part of the supply, what goes into them of the load.
        let made = t.supply + t.flow.min(0);
        if made > 0 { BOILER * (t.demand + t.flow).clamp(0, made) / made } else { 0 }
    })
}
