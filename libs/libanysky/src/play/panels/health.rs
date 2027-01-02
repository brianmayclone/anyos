//! The sick of an isle: where they live, who looks after them and how much
//! medicine is left for the houses. And what a car of the town is up to.

use super::*;
use crate::play::cars::Car;
use crate::rules::health::{Care, RESERVES};

const SICK: Color = [0.30, 0.55, 1.0, 1.0];
const WAITS: Color = [1.0, 0.45, 0.25, 1.0];
const PLACE: Color = [0.30, 0.78, 0.50, 1.0];
const CARS: Color = [1.0, 0.95, 0.80, 1.0];
/// Cases that are listed at once.
const LIST: usize = 4;

impl Draw<'_> {
    /// Beds that are used, kept and free, for one place or for all of them.
    pub(super) fn beds(&self, place: Option<u16>) -> [usize; 3] {
        let w = &self.s.world;
        let list = place.map_or_else(|| w.surgeries(), |n| alloc::vec![n]);
        list.into_iter().map(|n| { let (used, kept) = w.beds_taken(n); [used, kept, if w.building(n).is_some_and(|b| b.on) { w.beds_of(n).saturating_sub(used + kept) } else { 0 }] }).fold([0; 3], |a, b| [0, 1, 2].map(|i| a[i] + b[i]))
    }
    /// What is done for the sick of a house, and its colour.
    pub(super) fn case_text(&self, house: u16) -> Option<(String, Color)> {
        let w = &self.s.world;
        let case = w.health.cases.get(&house)?;
        Some(match case.care {
            Care::Waits => (say!("Wartet seit {}", clock(w.now - case.since)), WAITS),
            Care::Comes { until, .. } => (say!("Hilfe kommt zu Fuß, noch {}", clock(until.saturating_sub(w.now))), GOLD),
            Care::Rides { .. } => (String::from("Der Krankenwagen fährt"), GOLD),
            Care::Treated { until, .. } => (say!("In Behandlung, noch {}", clock(until.saturating_sub(w.now))), GREEN),
        })
    }

    pub(super) fn health(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(694.0, 340.0, "Gesundheit", "");
        let chart = self.isle_map(Area::new(a.x, a.y, 340.0 * k, 340.0 * k), |n, b| {
            if let Some(c) = w.health.cases.get(&n) { return Some(if c.care == Care::Waits { WAITS } else { SICK }); }
            (w.beds_of(n) > 0 || b.kind == Kind::Ambulance).then_some(PLACE)
        });
        // Beds that are kept for somebody on the way are rings, used ones are full.
        for p in w.surgeries() {
            let Some(b) = w.building(p) else { continue };
            let lot = chart.lot(b);
            let (used, kept) = w.beds_taken(p);
            for i in 0..w.beds_of(p) {
                let at = [lot.x + (i % 3) as f32 * 7.0 * k + 4.0 * k, lot.y - 5.0 * k - (i / 3) as f32 * 7.0 * k];
                self.p.dot(at, 3.2 * k, if i < used { SICK } else if i < used + kept { GOLD } else { PLACE });
                if i >= used { self.p.dot(at, 1.7 * k, [0.03, 0.07, 0.10, 1.0]); }
            }
        }
        for c in w.health.cars.values() {
            let at = chart.field(c.ride.field_at(w.now));
            self.p.dot(at, 5.0 * k, [0.05, 0.10, 0.12, 1.0]);
            self.p.dot(at, 3.6 * k, CARS);
        }
        let (x, wide) = (a.x + 358.0 * k, 318.0 * k);
        let line = self.high(Font::Text) + 6.0 * k;
        let mut y = a.y + 2.0 * k;
        let waits = w.health.cases.values().filter(|c| c.care == Care::Waits).count();
        let [used, kept, free] = self.beds(None);
        let rows = [
            (Some(SICK), say!("Erkrankte Häuser: {}", w.health.cases.len())),
            (Some(WAITS), match w.longest_wait() { Some(ms) => say!("Warten auf Hilfe: {}, längstens seit {}", waits, clock(ms)), None => say!("Warten auf Hilfe: {}", 0) }),
            (Some(PLACE), say!("Plätze: {} frei, {} belegt, {} reserviert", free, used, kept)),
            (Some(CARS), say!("Krankenwagen unterwegs: {} von {}", w.health.cars.len(), w.count(Kind::Ambulance))),
        ];
        for (c, text) in rows {
            if let Some(c) = c { self.p.dot([x + 6.0 * k, y + 8.0 * k], 4.0 * k, c); }
            self.text(Font::Text, x + 18.0 * k, y, INK, &text);
            y += line;
        }
        // Who is sick, the longest first. Otherwise what to look out for.
        y += 4.0 * k;
        let mut list: Vec<(u64, u16)> = w.health.cases.iter().map(|(n, c)| (c.since, *n)).collect();
        list.sort_unstable();
        if list.is_empty() {
            let weak = w.health.strain.iter().max_by_key(|s| s.1).map(|s| *s.0);
            let text = if !w.delicate() { "Ab dem ersten Mechanikerhaus können Menschen krank werden." } else if weak.is_some() { "In manchen Häusern sind die Menschen geschwächt." } else { "Alle sind gesund." };
            y += self.p.block(self.l, Font::Text, [x, y], wide, if weak.is_some() { GOLD } else { GREEN }, text) + 6.0 * k;
            self.p.block(self.l, Font::Small, [x, y], wide, PALE, "Wasser, Nahrung und im Winter Briketts halten gesund, ein Badehaus in der Nähe halbiert die Belastung. Nach sechs Minuten wird jeder von selbst gesund.");
            if let Some(n) = weak { self.button(Area::new(x, a.y + 200.0 * k, 150.0 * k, 26.0 * k), Act::GoTo(n), false, "Haus zeigen"); }
        }
        for (_, n) in list.iter().take(LIST) {
            let Some((text, c)) = self.case_text(*n) else { continue };
            self.text(Font::Text, x, y + 3.0 * k, INK, &say!("Haus {}", n + 1));
            self.text(Font::Small, x + 74.0 * k, y + 5.0 * k, c, &text);
            self.button(Area::new(a.x + a.w - 66.0 * k, y, 66.0 * k, 24.0 * k), Act::GoTo(*n), false, "Zeigen");
            y += 29.0 * k;
        }
        if list.len() > LIST { self.text(Font::Small, x, y + 2.0 * k, PALE, &say!("und {} weitere", list.len() - LIST)); }
        // How much medicine hospitals leave alone.
        let y = a.y + 258.0 * k;
        self.text(Font::Text, x, y, GOLD, "Medizin für Haushalte zurückhalten");
        let n = w.health.reserve;
        let set = |n: u16| Act::Do(Command::KeepMedicine(n));
        self.stepper(Area::new(x, y + 24.0 * k, 190.0 * k, 26.0 * k), set(n.saturating_sub(5)), set((n + 5).min(RESERVES)), &format!("{}", n));
        self.text(Font::Text, x + 204.0 * k, y + 28.0 * k, INK, &say!("Im Lager: {}", w.stock[Good::Medicine as usize]));
        let text = if w.count(Kind::Hospital) == 0 { "Ein Inselspital heilt mit Medizin doppelt so schnell." } else if w.stock[Good::Medicine as usize] > i32::from(n) { "Das Spital nimmt, was darüber liegt." } else { "Das Spital behandelt ohne Medizin in normaler Zeit." };
        self.text(Font::Small, x, y + 58.0 * k, PALE, text);
    }

    /// Notes of the plate of a building: beds, the ambulance, and why people fell sick.
    pub(super) fn health_notes(&self, n: u16, notes: &mut Vec<String>) {
        let w = &self.s.world;
        let Some(b) = w.building(n) else { return };
        if w.beds_of(n) > 0 {
            let [used, kept, free] = self.beds(Some(n));
            notes.push(say!("Plätze: {} frei, {} belegt, {} reserviert", free, used, kept));
        }
        if b.kind == Kind::Hospital {
            notes.push(String::from(if w.quickly(n) { "Mit Medizin: eine Minute" } else { "Ohne Medizin: zwei Minuten" }));
        }
        if b.kind == Kind::Ambulance {
            match w.health.cars.get(&n) {
                Some(_) => { let (goal, task) = Car::Ambulance(n).task(w); notes.push(format!("{}: {}", words::t(task), words::t(&goal))); }
                None => notes.push(String::from("Der Wagen steht bereit")),
            }
        }
        if b.kind != Kind::House { return; }
        if let Some((text, _)) = self.case_text(n) {
            notes.push(say!("Krank: -{} Zufriedenheit", crate::rules::health::GLOOM));
            notes.push(text);
        } else if let Some(s) = w.health.strain.get(&n) {
            notes.push(say!("Belastung: {} von 3", half(*s)));
        }
        if let Some(good) = w.ails(n).filter(|_| w.delicate()) {
            notes.push(say!("Macht krank: {} fehlt", good.name()));
        }
    }

    /// A small plate about the car that was clicked at, and a ring around it.
    pub(super) fn car(&mut self) {
        let Some(car) = self.s.car.filter(|_| self.s.chosen.is_none() && self.s.window.is_none()) else { return };
        let k = self.k;
        let w = &self.s.world;
        let Some(until) = car.arrives(w) else { return };
        if let Some([x, y]) = car.at(w).and_then(|at| self.s.cam.screen([at[0], at[1] + 0.9, at[2]])) {
            let y = y + 2.0 * sin(self.s.clock * 4.0) * k;
            for (r, c) in [(7.0, [0.07, 0.06, 0.05, 1.0]), (5.0, GOLD)] { self.p.dot([x, y], r * k, c); }
        }
        let line = self.high(Font::Text) + 5.0 * k;
        let wide = 280.0 * k;
        let a = Area::new(self.width() - wide - 8.0 * k, self.head() + 64.0 * k, wide, self.high(Font::Title) + 3.0 * line + 64.0 * k);
        self.plate(a);
        let (x, mut y) = (a.x + 20.0 * k, a.y + 14.0 * k);
        self.text(Font::Title, x, y, GOLD, car.name());
        y += self.high(Font::Title) + 4.0 * k;
        let (goal, task) = car.task(w);
        for (c, text) in [(INK, String::from(words::t(task))), (INK, say!("Ziel: {}", words::t(&goal))), (PALE, say!("Ankunft in {}", clock(until.saturating_sub(w.now))))] {
            self.text(Font::Text, x, y, c, &text);
            y += line;
        }
        self.button(Area::new(x, a.y + a.h - 40.0 * k, wide - 40.0 * k, 26.0 * k), Act::GoTo(car.home()), false, "Zum Gebäude");
    }
}

/// Half points as people read them.
fn half(n: u8) -> String {
    if n % 2 == 0 { format!("{}", n / 2) } else { format!("{}{}5", n / 2, words::comma()) }
}
