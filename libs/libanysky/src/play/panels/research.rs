//! The plan of all research: one card a topic, and brass pipes from each to
//! those that build on it. Where it does not fit, it is pulled with the mouse.

use super::*;
use crate::math::{fract, sqrt};
use crate::rules::kinds::Kind::*;
use crate::rules::research::{Topic, COUNT};

/// Size of a card, and from one to the next, for letters of size 1.
const CARD: [f32; 2] = [150.0, 56.0];
const STEP: [f32; 2] = [174.0, 64.0];
/// The line below the plan that tells about the card under the mouse.
const FOOT: f32 = 58.0;
const MARGIN: f32 = 4.0;

const fn of(kind: Kind) -> usize {
    goods::COUNT + kind as usize
}
/// Column, row and picture of every topic, in their order. Each one stands one
/// column behind what it needs, and pipes of different topics never cross.
pub const PLACES: [([u8; 2], usize); COUNT] = [
    ([0, 1], TOOL_ICONS + 1), ([0, 9], of(Weaver)), ([1, 9], Good::Tool as usize), ([0, 11], of(Lifter)), ([1, 0], of(Depot)), ([2, 0], of(Dock)),
    ([2, 5], of(Turbine)), ([2, 6], of(Wind)), ([2, 9], of(TubeShop)), ([3, 10], of(Solar)), ([3, 5], of(Battery)), ([2, 11], of(GearShop)), ([3, 8], Good::Core as usize),
    ([1, 1], TOOL_ICONS + 7), ([2, 1], of(Station)), ([3, 6], of(SteamTank)), ([2, 7], of(WaterWheel)), ([2, 8], of(TractorYard)), ([1, 3], of(Paver)),
    ([2, 10], of(Yard)), ([3, 9], of(RadioShop)), ([4, 10], of(Drones)), ([4, 8], of(Computer)), ([4, 11], Good::Medicine as usize), ([4, 9], of(Pad)),
    ([5, 9], Good::Suit as usize), ([5, 8], of(SynthHall)), ([6, 9], of(Fusion)), ([2, 12], of(Reader)), ([4, 12], of(SmallReader)),
    ([2, 13], TOOL_ICONS + 10), ([3, 13], TOOL_ICONS + 11), ([4, 13], TOOL_ICONS + 9),
    ([5, 10], of(Drones)), ([6, 10], of(Drones)), ([7, 10], of(Drones)),
    ([2, 3], of(Digger)), ([3, 3], of(Miller)), ([3, 7], of(Dredger)), ([3, 2], TOOL_ICONS + 19), ([2, 2], TOOL_ICONS + 20), ([3, 1], Good::Gear as usize),
    ([2, 4], TOOL_ICONS + 8), ([3, 4], TOOL_ICONS + 22),
    ([4, 4], of(Digger)), ([5, 4], of(Digger)), ([6, 4], of(Digger)),
    ([4, 7], TOOL_ICONS + 24), ([5, 7], of(BeamPump)),
    ([2, 14], of(WasteYard)), ([3, 14], of(WastePlant)),
];

/// How large the whole plan is.
fn whole() -> [f32; 2] {
    let most = |i: usize| PLACES.iter().map(|p| p.0[i]).max().unwrap_or(0) as f32;
    [0, 1].map(|i| most(i) * STEP[i] + CARD[i] + 2.0 * MARGIN)
}
/// How high the window is inside, and what of the plan is seen at once.
fn view(size: [f32; 2], k: f32) -> (f32, [f32; 2]) {
    let [w, h] = [size[0] / k, size[1] / k];
    let high = (h - 50.0 - 116.0).clamp(200.0, whole()[1] + FOOT);
    (high, [(w - 76.0).min(whole()[0]), high - FOOT])
}
/// The same place, but never beyond the border of the plan.
pub fn held(at: [f32; 2], size: [f32; 2], k: f32) -> [f32; 2] {
    let (_, seen) = view(size, k);
    [0, 1].map(|i| at[i].min(whole()[i] - seen[i]).max(0.0))
}
/// Where the plan has to be for this topic to lie in the middle.
pub fn around(topic: Topic, size: [f32; 2], k: f32) -> [f32; 2] {
    let (_, seen) = view(size, k);
    let p = PLACES[topic as usize].0;
    held([0, 1].map(|i| f32::from(p[i]) * STEP[i] + CARD[i] / 2.0 - seen[i] / 2.0), size, k)
}
/// Whether the wheel moves the plan sideways, because it is not too high.
pub fn lies(size: [f32; 2], k: f32) -> bool {
    whole()[1] <= view(size, k).1[1]
}

/// What a topic looks like.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State { Shut, Open, Busy, Known }

const LIQUID: Color = [0.34, 0.95, 0.48, 1.0];
const AMBER: Color = [1.0, 0.66, 0.24, 1.0];
/// Dark letters on brass.
const ENGRAVED: Color = [0.16, 0.10, 0.05, 1.0];

impl Draw<'_> {
    fn state(&self, t: Topic) -> State {
        let w = &self.s.world;
        if w.knows(t) {
            State::Known
        } else if w.studying.is_some_and(|s| s.0 == t) {
            State::Busy
        } else if TOPICS[t as usize].after.is_none_or(|t| w.knows(t)) {
            State::Open
        } else {
            State::Shut
        }
    }

    pub(super) fn research(&mut self) {
        let k = self.k;
        let labs = self.s.world.everyone().filter(|b| b.kind == Kind::Lab).count();
        let (high, seen) = view(self.p.size, k);
        let a = self.window(whole()[0], high, "Forschung", if labs == 0 { "Dafür brauchst du ein Labor." } else { "" });
        let plan = Area::new(a.x, a.y, a.w, seen[1] * k);
        let from = held(self.s.plan_at, self.p.size, k);
        let card = |t: Topic| {
            let p = PLACES[t as usize].0;
            let [x, y] = [0, 1].map(|i| floor((MARGIN + f32::from(p[i]) * STEP[i] - from[i]) * k));
            Area::new(plan.x + x, plan.y + y, CARD[0] * k, CARD[1] * k)
        };
        let all = || (0..COUNT as u8).filter_map(topic);
        let over = all().find(|t| self.hot(plan) && self.hot(card(*t)));
        // Everything the card under the mouse builds on, back to the beginning.
        let mut path = 0u64;
        let mut next = over;
        while let Some(t) = next {
            path |= 1u64 << t as u32;
            next = TOPICS[t as usize].after;
        }

        self.spots.push((plan, Act::Slide));
        let since = self.p.v.len();
        // The brighter pipe lies above where two share a way.
        let mut pipes: Vec<(bool, State, Topic, Topic)> = all().filter_map(|t| Some((path & 1u64 << t as u32 != 0, self.state(t), TOPICS[t as usize].after?, t))).collect();
        pipes.sort_by_key(|p| (p.0, p.1));
        for (lit, state, a, b) in pipes {
            self.pipe(card(a), card(b), state, lit);
        }
        for t in all() {
            self.topic(card(t), t, over == Some(t), path & 1u64 << t as u32 != 0);
        }
        self.p.clip(since, plan);
        for t in all() {
            if let Some(spot) = card(t).shared(plan).filter(|_| self.state(t) == State::Open) {
                self.spots.push((spot, Act::Do(Command::Study(t))));
            }
        }
        self.study_line(Area::new(a.x, a.y + a.h - (FOOT - 8.0) * k, a.w, (FOOT - 8.0) * k), over, seen);
    }

    /// From the right side of one card to the left side of another.
    fn pipe(&mut self, a: Area, b: Area, state: State, lit: bool) {
        let k = self.k;
        let (x0, y0, x1, y1) = (a.x + a.w, a.y + a.h / 2.0, b.x, b.y + b.h / 2.0);
        let mid = floor((x0 + x1) / 2.0);
        let inside = match (state, lit) {
            (State::Known, _) => LIQUID,
            (_, true) | (State::Open | State::Busy, _) => AMBER,
            _ => [0.05, 0.05, 0.05, 1.0],
        };
        let way: &[[f32; 2]] = if y0 == y1 { &[[x0, y0], [x1, y1]] } else { &[[x0, y0], [mid, y0], [mid, y1], [x1, y1]] };
        for p in way.windows(2) {
            self.tube(p[0], p[1], inside, lit);
        }
        if way.len() > 2 {
            for p in &way[1..3] {
                self.p.piece(Part::Screw, *p, if lit { 1.25 } else { 0.9 });
            }
        }
        for (x, y) in [(x0, y0), (x1, y1)] {
            self.p.fade(Area::new(floor(x - 2.5 * k), floor(y - 7.0 * k), 5.0 * k, 14.0 * k), [0.80, 0.60, 0.32, 1.0], [0.30, 0.21, 0.11, 1.0]);
        }
        if state == State::Shut && !lit {
            return;
        }
        // Drops on their way to the next card.
        let long: f32 = way.windows(2).map(|p| far(p[0], p[1])).sum();
        for n in 0..3 {
            let mut at = fract(self.s.clock * 0.35 + n as f32 / 3.0) * long;
            for p in way.windows(2) {
                let l = far(p[0], p[1]);
                if at <= l {
                    let m = at / l.max(0.01);
                    self.p.dot([mix(p[0][0], p[1][0], m), mix(p[0][1], p[1][1], m)], 1.9 * k, [1.0, 1.0, 0.86, 0.9]);
                    break;
                }
                at -= l;
            }
        }
    }

    /// A straight piece of brass pipe with a slit of glass along it.
    fn tube(&mut self, a: [f32; 2], b: [f32; 2], inside: Color, lit: bool) {
        let k = self.k;
        let flat = a[1] == b[1];
        let light = if lit { 1.3 } else { 0.85 };
        const RINGS: [(f32, f32, [f32; 3]); 5] = [(-4.5, 9.0, [0.05, 0.035, 0.02]), (-3.5, 2.0, [0.72, 0.53, 0.28]), (-1.5, 3.0, [0.0; 3]), (1.5, 2.0, [0.36, 0.25, 0.13]), (-3.0, 0.8, [0.95, 0.78, 0.48])];
        for (i, (from, wide, c)) in RINGS.into_iter().enumerate() {
            let c = if i == 2 { inside } else { [c[0] * light, c[1] * light, c[2] * light, 1.0] };
            let (lo, hi) = if flat { (a[0].min(b[0]), a[0].max(b[0])) } else { (a[1].min(b[1]), a[1].max(b[1])) };
            self.p.fill(if flat { Area::new(lo, a[1] + from * k, hi - lo, wide * k) } else { Area::new(a[0] + from * k, lo, wide * k, hi - lo) }, c);
        }
    }

    fn topic(&mut self, c: Area, t: Topic, hot: bool, path: bool) {
        let k = self.k;
        let w = &self.s.world;
        let (e, state) = (&TOPICS[t as usize], self.state(t));
        let border = |d: f32| Area::new(c.x - d, c.y - d, c.w + 2.0 * d, c.h + 2.0 * d);
        if path {
            self.p.fill(border(2.0 * k), [1.0, 0.74, 0.30, 0.9]);
        } else {
            self.p.fill(Area::new(c.x + 2.0 * k, c.y + 3.0 * k, c.w, c.h), [0.0, 0.0, 0.0, 0.5]);
        }
        // Brass for what is known, dark wood where one can go on, bare iron else.
        match state {
            State::Known => {
                self.p.iron(c);
                self.p.name(c);
            }
            State::Shut => {
                self.p.iron(c);
                self.p.frame(c, false);
                self.p.fill(c.inner(1.0), [0.03, 0.03, 0.035, 0.45]);
            }
            _ => {
                self.p.button(c, hot, false);
                self.p.frame(c, false);
            }
        }
        let slot = Area::new(c.x + 9.0 * k, c.y + 7.0 * k, 27.0 * k, 27.0 * k);
        // The screws of a name plate are where the picture would be.
        let slot = if state == State::Known { Area::new(slot.x + 7.0 * k, slot.y, slot.w, slot.h) } else { slot };
        self.p.slot(slot, hot, state == State::Busy);
        self.p.icon(PLACES[t as usize].1, slot.inner(2.0 * k), if state == State::Shut { 0.45 } else { 1.0 });
        let ink = match state {
            State::Known => ENGRAVED,
            State::Shut => [0.56, 0.52, 0.45, 1.0],
            _ => GOLD,
        };
        let x = slot.x + slot.w + 6.0 * k;
        let free = c.x + c.w - if state == State::Known { 17.0 } else { 6.0 } * k - x;
        let font = if self.l.width(Font::Text, e.name) > free { Font::Small } else { Font::Text };
        if self.l.width(font, e.name) > free && words::t(e.name).contains(' ') {
            self.p.block(self.l, font, [x, c.y + 5.0 * k], free, ink, e.name);
        } else {
            self.text(font, x, slot.y + (slot.h - self.high(font)) / 2.0, ink, e.name);
        }

        let y = c.y + 36.0 * k;
        let left = c.x + 10.0 * k;
        match (state, w.studying) {
            (State::Known, _) => {
                self.text(Font::Small, x, y - 2.0 * k, ENGRAVED, "Erforscht");
                self.p.piece(Part::Green, [c.x + c.w - 24.0 * k, c.y + 42.0 * k], 1.0);
            }
            (State::Busy, Some((_, since, until))) => {
                let left_over = clock(until.saturating_sub(w.now));
                let wide = self.l.width(Font::Small, &left_over);
                self.p.bar(Area::new(left, y + 3.0 * k, c.w - 28.0 * k - wide, 9.0 * k), w.now.saturating_sub(since) as f32 / (until - since).max(1) as f32, LIQUID);
                self.text(Font::Small, c.x + c.w - 10.0 * k - wide, y, INK, &left_over);
            }
            _ => self.price(left, y, e.crowns, e.goods, state == State::Shut),
        }
    }

    /// The price in one short line: crowns as a number, goods as pictures.
    fn price(&mut self, x: f32, y: f32, crowns: i64, list: &[(Good, u16)], shut: bool) {
        let k = self.k;
        let w = &self.s.world;
        let ink = |lacks: bool, c: Color| if shut { [0.50, 0.46, 0.40, 1.0] } else if lacks { RED } else { c };
        let mut at = x;
        self.p.dot([at + 4.0 * k, y + 7.0 * k], 4.5 * k, if shut { [0.38, 0.32, 0.22, 1.0] } else { [0.95, 0.70, 0.28, 1.0] });
        at += 12.0 * k;
        at += self.text(Font::Small, at, y, ink(w.crowns < crowns, GOLD), &number(crowns));
        for (good, n) in list {
            at += 7.0 * k;
            at += self.text(Font::Small, at, y, ink(w.stock[*good as usize] < i32::from(*n), INK), &format!("{n}")) + 2.0 * k;
            self.p.icon(good_icon(*good), Area::new(at, y - 1.0 * k, 16.0 * k, 16.0 * k), if shut { 0.5 } else { 1.0 });
            at += 16.0 * k;
        }
    }

    /// The line below the plan: the card under the mouse, or how things are.
    fn study_line(&mut self, a: Area, over: Option<Topic>, seen: [f32; 2]) {
        let k = self.k;
        let w = &self.s.world;
        self.p.iron(a);
        self.p.frame(a, false);
        let (x, y, low) = (a.x + 14.0 * k, a.y + 7.0 * k, a.y + 27.0 * k);
        let Some(t) = over else {
            let text = match w.studying {
                Some((t, _, until)) => say!("{}: noch {}", TOPICS[t as usize].name, clock(until.saturating_sub(w.now))),
                None => say!("{} von {} erforscht. Bis zu 4 Labore forschen gemeinsam.", w.known.count_ones(), COUNT),
            };
            self.text(Font::Text, x, y, INK, &text);
            let moves = whole()[0] > seen[0] + 1.0 || whole()[1] > seen[1] + 1.0;
            let hint = if moves { "Rohre führen zu dem, was darauf aufbaut. Ziehen oder Mausrad bewegt den Plan." } else { "Rohre führen zu dem, was darauf aufbaut." };
            self.text(Font::Small, x, low, PALE, hint);
            return;
        };
        let e = &TOPICS[t as usize];
        let wide = self.text(Font::Text, x, y, GOLD, e.name);
        self.text(Font::Text, x + wide + 14.0 * k, y, INK, e.text);
        match (self.state(t), w.studying) {
            (State::Known, _) => { self.text(Font::Text, x, low, GREEN, "Erforscht"); }
            (State::Busy, Some((_, _, until))) => { self.text(Font::Text, x, low, GREEN, &say!("{}: noch {}", e.name, clock(until.saturating_sub(w.now)))); }
            (state, _) => {
                let mut at = x;
                if let Some(after) = e.after.filter(|_| state == State::Shut) {
                    at += self.text(Font::Text, at, low, RED, &say!("Erst erforschen: {}", TOPICS[after as usize].name)) + 18.0 * k;
                }
                self.cost(at, low, e.crowns, e.goods, true);
            }
        }
    }
}

fn far(a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    sqrt(d[0] * d[0] + d[1] * d[1])
}
