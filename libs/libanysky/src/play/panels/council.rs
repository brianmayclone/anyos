//! The town office and its streets: what lies in the streets, who sweeps where, and the
//! quarter that goes first.

use super::*;
use crate::rules::council::{sweepers, HALL, HEAPS, QUARTER};
use crate::rules::island::{place, Ground, SIDE};
use crate::rules::waste::TOWN;
use crate::rules::world::Building;

const SWEEPER: Color = [0.55, 0.95, 1.0, 1.0];
const FULL: Color = [1.0, 0.70, 0.22, 1.0];
/// So many fields answer a click together.
const STEP: i32 = 4;

/// Where the fields of an isle are on a map.
#[derive(Clone, Copy)]
pub(super) struct Chart {
    pub area: Area,
    pub cell: f32,
    from: [f32; 2],
    xs: (i32, i32),
    ys: (i32, i32),
}

impl Chart {
    pub fn at(&self, x: f32, y: f32) -> [f32; 2] {
        [self.area.x + (x - self.from[0]) * self.cell, self.area.y + (y - self.from[1]) * self.cell]
    }
    /// The middle of a field.
    pub fn field(&self, i: u16) -> [f32; 2] {
        let [x, y] = place(usize::from(i));
        self.at(x as f32 + 0.5, y as f32 + 0.5)
    }
    pub fn lot(&self, b: &Building) -> Area {
        let ([x, y], [w, h]) = (self.at(b.x as f32, b.y as f32), b.size());
        Area::new(x, y, w as f32 * self.cell, h as f32 * self.cell)
    }
}

impl Draw<'_> {
    pub(super) fn council(&mut self, n: u16) {
        let w = &self.s.world;
        let Some(b) = w.building(n).filter(|b| b.kind == Kind::Council) else { return };
        let k = self.k;
        let level = b.level;
        let Some(a) = self.office(n, 340.0) else { return };
        self.streets(Area::new(a.x, a.y, 340.0 * k, 340.0 * k));
        let (x, wide) = (a.x + 358.0 * k, 318.0 * k);
        let line = self.high(Font::Text) + 6.0 * k;
        let mut y = a.y + 2.0 * k;
        let busy = w.council.sweeps.iter().flatten().count();
        let full = w.waste.bins.keys().filter(|h| w.bin_fill(**h) >= 1000).count();
        let rows = [
            (Some(SWEEPER), say!("Kehrer unterwegs: {} von {}", busy, sweepers(level))),
            (Some(RED), say!("Müllhaufen: {} von {}", w.council.heaps.len(), HEAPS)),
            (Some(FULL), say!("Volle Tonnen: {}", full)),
            (None, say!("Haufen weggekehrt: {}", w.council.swept)),
        ];
        for (c, text) in rows {
            if let Some(c) = c { self.p.dot([x + 6.0 * k, y + 8.0 * k], 4.0 * k, c); }
            self.text(Font::Text, x + 18.0 * k, y, INK, &text);
            y += line;
        }
        let text = if w.living() < TOWN { "Müll gibt es ab 30 Einwohnern" } else if w.sweep_yard().is_some() { "Die Kehrer bringen alles zum Müllhof." } else { "Ohne Müllhof an ihrer Straße kippen die Kehrer alles über den Rand, und die Tonnen bleiben voll." };
        y += 2.0 * k + self.p.block(self.l, Font::Small, [x, y + 2.0 * k], wide, PALE, text) + 8.0 * k;
        self.text(Font::Text, x, y, GOLD, "Viertel vorziehen");
        y += line;
        match w.preferred() {
            Some((_, until)) => { self.text(Font::Text, x, y, GREEN, &say!("Dieses Viertel kommt zuerst, noch {}", clock(until - w.now))); }
            None => { self.p.block(self.l, Font::Small, [x, y], wide, PALE, "Ein Klick auf die Karte: Dort wird 5 Minuten lang zuerst gekehrt."); }
        }
        let y = a.y + 232.0 * k;
        if level > 1 {
            self.text(Font::Text, x, y, GREEN, "Voll ausgebaut");
            return;
        }
        self.text(Font::Text, x, y, GOLD, "Ausbau zum Rathaus");
        self.text(Font::Text, x, y + line, INK, "Drei Kehrer statt einem, zwei Vorhaben je Saison");
        self.cost(x, y + 2.0 * line, HALL.0, HALL.1, true);
        self.deed(Area::new(x, a.y + 308.0 * k, 222.0 * k, 28.0 * k), Act::Do(Command::UpgradeCouncil(n)), w.can_upgrade_council(n), "Rathaus bauen");
    }

    /// The isle from above, with these colours for its buildings. None: the usual one.
    pub(super) fn isle_map(&mut self, a: Area, paint: impl Fn(u16, &Building) -> Option<Color>) -> Chart {
        let w = &self.s.world;
        self.p.fill(a, [0.03, 0.07, 0.10, 0.9]);
        let land = || w.fields.iter().enumerate().filter(|(_, f)| f.ground != Ground::Sky).map(|(i, _)| place(i));
        let bound = |axis: usize| (land().map(|p| p[axis]).min().unwrap_or(0), land().map(|p| p[axis]).max().unwrap_or(SIDE - 1));
        let (xs, ys) = (bound(0), bound(1));
        let size = (xs.1 - xs.0).max(ys.1 - ys.0) + 3;
        let cell = a.w / size as f32;
        let from = [(xs.0 + xs.1 + 1 - size) as f32 / 2.0, (ys.0 + ys.1 + 1 - size) as f32 / 2.0];
        let chart = Chart { area: a, cell, from, xs, ys };
        let at = |x: f32, y: f32| chart.at(x, y);
        let color = |x: i32, y: i32| {
            let f = w.field(x, y);
            if let Some((n, b)) = f.building.checked_sub(1).and_then(|n| Some((n, w.building(n)?))) {
                return if let Some(c) = paint(n, b) { c } else if b.kind == Kind::House { [0.66, 0.52, 0.34, 1.0] } else if b.kind == Kind::Council { GOLD } else { [0.36, 0.33, 0.30, 1.0] };
            }
            if f.top.road() { return [0.60, 0.60, 0.57, 1.0]; }
            match f.ground {
                Ground::Sky => [0.0; 4],
                Ground::Water => [0.16, 0.38, 0.50, 1.0],
                Ground::Deck => [0.28, 0.22, 0.17, 1.0],
                Ground::Rock => [0.17, 0.27, 0.17, 1.0],
            }
        };
        for y in ys.0..=ys.1 {
            // Equal neighbours are one piece.
            let mut x = xs.0;
            while x <= xs.1 {
                let c = color(x, y);
                let begin = x;
                while x <= xs.1 && color(x, y) == c { x += 1; }
                if c[3] > 0.0 {
                    let [px, py] = at(begin as f32, y as f32);
                    self.p.fill(Area::new(px, py, (x - begin) as f32 * cell, cell), c);
                }
            }
        }
        chart
    }
    /// A click on this map calls the sweepers.
    fn streets(&mut self, a: Area) {
        let chart = self.isle_map(a, |_, _| None);
        let k = self.k;
        let w = &self.s.world;
        let Chart { cell, xs, ys, .. } = chart;
        let at = |x: f32, y: f32| chart.at(x, y);
        for (_, b) in w.waste.bins.keys().filter(|h| w.bin_fill(**h) >= 1000).filter_map(|h| Some((h, w.building(*h)?))) {
            let [bw, bh] = b.size();
            self.p.dot(at(b.x as f32 + bw as f32 / 2.0, b.y as f32 + bh as f32 / 2.0), (0.6 * cell).max(2.5 * k), FULL);
        }
        let middle = |i: u16| { let [x, y] = place(usize::from(i)); at(x as f32 + 0.5, y as f32 + 0.5) };
        for i in &w.council.heaps {
            self.p.dot(middle(*i), (0.55 * cell).max(2.5 * k), RED);
        }
        for s in w.council.sweeps.iter().flatten() {
            self.p.dot(middle(s.field), (0.9 * cell).max(3.5 * k), [0.05, 0.10, 0.12, 1.0]);
            self.p.dot(middle(s.field), (0.65 * cell).max(2.5 * k), SWEEPER);
        }
        // The quarter that goes first, and the one below the mouse.
        let ring = |p: &mut Plates, [x, y]: [i32; 2], c: Color| {
            let [l, t] = at((x - QUARTER) as f32, (y - QUARTER) as f32);
            let [r, b] = at((x + QUARTER + 1) as f32, (y + QUARTER + 1) as f32);
            let (l, t, r, b) = (l.max(a.x), t.max(a.y), r.min(a.x + a.w), b.min(a.y + a.h));
            for (p0, p1) in [([l, t], [r, t]), ([r, t], [r, b]), ([r, b], [l, b]), ([l, b], [l, t])] { p.line(p0, p1, 1.6 * k, c); }
        };
        if let Some((mid, _)) = w.preferred() { ring(self.p, mid, GREEN); }
        let mouse = self.s.mouse;
        for y in (ys.0..=ys.1).step_by(STEP as usize) {
            for x in (xs.0..=xs.1).step_by(STEP as usize) {
                if !(0..STEP * STEP).any(|i| w.field(x + i % STEP, y + i / STEP).ground != Ground::Sky) { continue; }
                let mid = [(x + STEP / 2).min(SIDE - 1), (y + STEP / 2).min(SIDE - 1)];
                let [px, py] = at(x as f32, y as f32);
                let spot = Area::new(px, py, STEP as f32 * cell, STEP as f32 * cell);
                if spot.has(mouse) { ring(self.p, mid, GOLD); }
                self.spots.push((spot, Act::Do(Command::Sweep { x: mid[0], y: mid[1] })));
            }
        }
        self.p.frame(a, false);
    }
}
