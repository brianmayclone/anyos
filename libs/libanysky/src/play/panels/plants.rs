//! The window with all buildings, their switches and what they do.

use super::*;
use crate::play::plants::{filter_name, FILTERS, OFF, ROWS, TROUBLE};

/// Where the columns begin.
const BUSY: f32 = 232.0;
const GOODS: f32 = 316.0;
const ENERGY: f32 = 474.0;
const COST: f32 = 574.0;
const SWITCH: f32 = 648.0;
const WIDE: f32 = 706.0;

/// Tenths with a comma, 75 as 7,5.
fn tenths(n: u32) -> String {
    if n % 10 == 0 { format!("{}", n / 10) } else { format!("{}{}{}", n / 10, words::comma(), n % 10) }
}

impl Draw<'_> {
    pub(super) fn plants(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let list = self.s.listed(self.s.filter);
        let first = self.s.first_row(list.len());
        let troubled = self.s.listed(TROUBLE).len();
        let note = if troubled > 0 { say!("Gebäude mit Störung: {}", troubled) } else { String::new() };
        let a = self.window(WIDE, 452.0, "Gebäude", &note);

        // The states above, the groups of the tools below: one line is too short for both.
        let (mut x, mut y) = (a.x, a.y - 2.0 * k);
        for filter in 0..FILTERS {
            if filter == OFF + 1 {
                (x, y) = (a.x, y + 28.0 * k);
            }
            let name = filter_name(filter);
            let wide = self.l.width(Font::Text, name) + 15.0 * k;
            self.button(Area::new(x, y, wide, 25.0 * k), Act::Filter(filter), self.s.filter == filter, name);
            x += wide + 3.0 * k;
        }
        for (at, name) in [(28.0, "Gebäude"), (BUSY, "Auslastung"), (GOODS, "Je Minute"), (ENERGY, "Energie"), (COST, "Betrieb")] {
            self.text(Font::Small, a.x + at * k, a.y + 56.0 * k, PALE, name);
        }

        let high = 43.0 * k;
        for (i, n) in list.iter().skip(first).take(ROWS).enumerate() {
            self.plant(Area::new(a.x, a.y + 74.0 * k + i as f32 * high, WIDE.min(a.w / k) * k, high - 3.0 * k), *n);
        }
        if list.is_empty() {
            let text = if self.s.filter == TROUBLE { "Alles läuft." } else { "Hier steht nichts." };
            self.text(Font::Text, a.x + 28.0 * k, a.y + 83.0 * k, PALE, text);
        }

        let y = a.y + a.h - 27.0 * k;
        let last = (first + ROWS).min(list.len());
        let mut x = a.x;
        if list.len() > ROWS {
            self.button(Area::new(x, y, 66.0 * k, 25.0 * k), Act::Rows(-(ROWS as i32)), false, "Zurück");
            self.button(Area::new(x + 70.0 * k, y, 66.0 * k, 25.0 * k), Act::Rows(ROWS as i32), false, "Weiter");
            x += 146.0 * k;
        }
        let upkeep: i64 = list.iter().filter_map(|n| w.building(*n)).filter(|b| b.on).map(|b| b.kind.spec().upkeep).sum();
        let range = if list.len() > ROWS { say!("{} bis {} von {}", first + 1, last, list.len()) } else { say!("{} Gebäude", list.len()) };
        self.text(Font::Text, x, y + 4.0 * k, INK, &say!("{}, Unterhalt {} Kronen", range, number(upkeep)));
        if self.s.together() && list.iter().any(|n| w.building(*n).is_some_and(|b| b.kind.switched())) {
            let r = a.x + WIDE.min(a.w / k) * k;
            self.button(Area::new(r - 124.0 * k, y, 124.0 * k, 25.0 * k), Act::SwitchListed(true), false, "Alle anschalten");
            self.button(Area::new(r - 242.0 * k, y, 114.0 * k, 25.0 * k), Act::SwitchListed(false), false, "Alle anhalten");
        }
    }

    /// One building in two lines.
    fn plant(&mut self, a: Area, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let Some(b) = w.building(n) else { return };
        let spec = b.kind.spec();
        let (y1, y2) = (a.y + 3.0 * k, a.y + 23.0 * k);
        let hot = self.hot(a);
        self.p.fill(a, if hot { [0.95, 0.75, 0.35, 0.16] } else { [1.0, 0.9, 0.7, 0.05] });
        self.spots.push((a, Act::GoTo(n)));

        let light = if b.on { 1.0 } else { 0.45 };
        self.p.icon(kind_icon(b.kind), Area::new(a.x + 3.0 * k, a.y + 5.0 * k, 32.0 * k, 32.0 * k), light);
        let x = a.x + 40.0 * k;
        self.text(Font::Text, x, y1, if b.on { GOLD } else { PALE }, if b.kind == Kind::Council { crate::rules::council::title(b.level) } else { spec.name });
        let (state, c) = match goals::trouble(w, n) {
            _ if !b.on && !w.fusion_locked(n) => (String::from(match b.paused { 0 => "Abgeschaltet", 9 => "Von einer Regel angehalten", _ => "Von LOTSE angehalten" }), PALE),
            Some((text, good)) => (good.map_or(String::from(text), |g| say!("{} {}", text, g.name())), RED),
            None if b.kind == Kind::House => (say!("{}: {}", homes::feeling_name(b.mood), b.mood), homes::feeling(b.mood.into())),
            None => (String::from("Läuft"), GREEN),
        };
        self.text(Font::Small, x, y2, c, &state);

        let x = a.x + BUSY * k;
        if let Some(busy) = w.busy(n) {
            self.text(Font::Text, x, y1, if b.on { INK } else { PALE }, &say!("{} %", busy / 10));
            // Little to do is nothing bad, only trouble is.
            let c = if goals::trouble(w, n).is_none() { GREEN } else if busy >= 400 { GOLD } else { RED };
            self.p.bar(Area::new(x, y2 + 4.0 * k, 68.0 * k, 8.0 * k), f32::from(busy) / 1000.0, c);
        }

        let x = a.x + GOODS * k;
        if let Some(r) = w.recipe(n) {
            for (goods, sign, c, y) in [(r.gives, "+", GREEN, y1), (r.takes, "-", INK, y2)] {
                let mut at = x;
                for (good, _) in goods {
                    let rate = b.recipe_per_minute(&r, *good);
                    let n = if b.kind == Kind::Acre && sign == "+" {
                        rate * u32::from(w.crop_status(n).yield_percent) / 100
                    } else { rate };
                    let from = at;
                    at += self.text(Font::Small, at, y + 1.0 * k, if n == 0 { PALE } else { c }, &say!("{}{}", if n == 0 { "" } else { sign }, tenths(n))) + 2.0 * k;
                    self.p.icon(good_icon(*good), Area::new(at, y - 1.0 * k, 18.0 * k, 18.0 * k), light);
                    at += 24.0 * k;
                    if self.hot(Area::new(from, y, at - from, 18.0 * k)) {
                        self.late = Some((from, a.y - 30.0 * k, String::from(good.name())));
                    }
                }
            }
        } else {
            let text = match b.kind {
                Kind::House => say!("{} von {} Bewohnern", b.people, beds(b.level)),
                Kind::Depot => say!("{} von {} Karren fahren", b.driving(), b.carts.len()),
                Kind::SteamTank | Kind::Battery => say!("{} kJ", number(b.charge.into())),
                _ => String::new(),
            };
            self.text(Font::Small, x, y1 + 1.0 * k, INK, &text);
        }

        let mut y = y1;
        for d in w.drafts(n).into_iter().flatten() {
            let c = if d.kw == 0 { PALE } else if d.kw > 0 { GREEN } else if d.share < 990 { RED } else { INK };
            self.text(Font::Small, a.x + ENERGY * k, y + 1.0 * k, c, &say!("{} kW {}", format!("{:+}", d.kw), if d.power { "Strom" } else { "Dampf" }).replace("+0", "0"));
            y = y2;
        }

        let x = a.x + COST * k;
        if spec.upkeep > 0 {
            self.text(Font::Small, x, y1 + 1.0 * k, if b.on { INK } else { PALE }, &if spec.upkeep == 1 { String::from("1 Krone") } else { say!("{} Kronen", spec.upkeep) });
        }
        if spec.workers > 0 {
            self.text(Font::Small, x, y2, if b.on { INK } else { PALE }, &if spec.workers == 1 { String::from("1 Stelle") } else { say!("{} Stellen", spec.workers) });
        }
        if b.kind.switched() {
            self.button(Area::new(a.x + SWITCH * k, a.y + 8.0 * k, 52.0 * k, 26.0 * k), Act::Do(Command::Switch { building: n }), b.on, if b.on { "An" } else { "Aus" });
        }
    }
}
