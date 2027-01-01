//! What a tool that is drawn over the ground would do, before the button
//! comes up: bars of light in the picture and a few words.

use alloc::string::String;
use alloc::vec::Vec;

use super::act::Tool;
use super::session::Session;
use crate::math::V3;
use crate::rules::earth::{Shaping, JOBS, WIDE};
use crate::rules::goods::Good;
use crate::rules::island::{index, place, Ground};
use crate::rules::land::{corner, high, BASE, TOP};
use crate::rules::links::{between, Link, Span};
use crate::rules::reclaim::{SOIL, STONE};
use crate::rules::springs::{area_of, corner_of, Pull, AREA, FEE};
use crate::rules::{Command, Kind, Refused};
use crate::view::shape::Paint;

const DIG: Paint = [1.0, 0.62, 0.20, 1.9];
const FILL: Paint = [0.35, 1.0, 0.5, 1.9];
const HELD: Paint = [1.0, 0.22, 0.12, 1.9];
const FLOW: Paint = [0.35, 0.75, 1.0, 1.9];

pub struct Sketch {
    pub command: Command,
    /// The frame, nothing if there is none.
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub level: u8,
    pub marks: Vec<(V3, V3, Paint)>,
    pub words: Vec<String>,
    pub price: Option<(i64, Vec<(Good, u16)>)>,
    pub why: Option<Refused>,
}

impl Session {
    /// From where the button went down, or for the field below the mouse.
    pub fn sketch(&self) -> Option<Sketch> {
        let tool = self.tool.filter(|t| t.draws())?;
        let to = self.below()?;
        let from = self.pulled.unwrap_or(to);
        match tool {
            Tool::Shape(how) => Some(self.shaping(how, from, to)),
            Tool::Canal => Some(self.bed(from, to)),
            Tool::Dowse => Some(self.dowsing(to)),
            Tool::Build(Kind::BeamPump) => Some(self.boring(from, to)),
            Tool::Reclaim => Some(self.filling(from, to)),
            Tool::Strip => Some(self.peeling(from, to)),
            Tool::Span(span) => Some(self.spanning(span, from, to)),
            _ => None,
        }
    }
    /// The button came up again.
    pub(super) fn drawn(&mut self) {
        if let Some(s) = self.sketch() {
            self.run(s.command);
        }
    }

    /// New land higher or lower. At the limit the wheel stops at once.
    pub(super) fn lift(&mut self, by: i8) {
        let at = self.below().map(|to| (self.pulled.unwrap_or(to), to));
        // A different shore or a different island can put the old selection
        // beyond the limit. Start from the height actually shown in the preview.
        let actual = |rise: i8| at.and_then(|(from, to)| self.world.reclaiming(from, to, rise).ok())
            .map(|p| p.level as i8 - p.fill.shore as i8);
        let next = (actual(self.rise).unwrap_or(self.rise) + by).clamp(-(TOP as i8), TOP as i8);
        self.rise = actual(next).unwrap_or(next);
    }

    fn filling(&self, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        let mut s = Sketch { command: Command::Reclaim { from, to, rise: self.rise }, at: to, size: [1, 1], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        let plan = match w.reclaiming(from, to, self.rise) {
            Ok(plan) => plan,
            Err(why) => {
                s.why = Some(why);
                return s;
            }
        };
        s.size = [0, 0];
        let fill = &plan.fill;
        let goal = |x: i32, y: i32| fill.corners.iter().find(|c| usize::from(c.0) == corner(x, y)).map_or(plan.level, |c| c.1);
        let point = |x: i32, y: i32| [x as f32, high(goal(x, y)) + 0.05, y as f32];
        let has = |x: i32, y: i32| fill.plots.iter().any(|p| place(usize::from(p.0)) == [x, y]);
        for (i, bed) in &fill.plots {
            let [x, y] = place(usize::from(*i));
            s.marks.push((point(x, y), point(x + 1, y), FILL));
            s.marks.push((point(x, y), point(x, y + 1), FILL));
            if !has(x + 1, y) {
                s.marks.push((point(x + 1, y), point(x + 1, y + 1), FILL));
            }
            if !has(x, y + 1) {
                s.marks.push((point(x, y + 1), point(x + 1, y + 1), FILL));
            }
            if let Some(level) = bed {
                let h = high(*level) + 0.08;
                s.marks.push(([x as f32 + 0.15, h, y as f32 + 0.5], [x as f32 + 0.85, h, y as f32 + 0.5], FLOW));
                s.marks.push(([x as f32 + 0.5, h, y as f32 + 0.15], [x as f32 + 0.5, h, y as f32 + 0.85], FLOW));
            }
        }
        let steps = i32::from(plan.level) - i32::from(fill.shore);
        s.words.push(match steps {
            0 => say!("{} Felder, so hoch wie das Ufer", fill.plots.len()),
            1.. => say!("{} Felder, {} Stufen über dem Ufer", fill.plots.len(), steps),
            _ => say!("{} Felder, {} Stufen unter dem Ufer", fill.plots.len(), -steps),
        });
        let [stone, spoil, soil] = fill.needs().map(|n| n.1);
        s.words.push(say!("Braucht {} Stein, {} Erde und {} Abraum", stone, soil, spoil));
        let there = |good: Good| w.stock[good as usize];
        s.words.push(say!("Im Lager: {} Stein, {} Erde und {} Abraum", there(Good::Stone), there(Good::Soil), there(Good::Spoil)));
        s.words.push(say!("Die Insel wiegt dann {} von {} t", plan.tons[0], plan.tons[1]));
        let level = w.digger_level();
        let model = crate::rules::haul::spec(level);
        s.words.push(say!("Ab Tal: -{} bis +{} Stufen · Baggerhof {}", model.depth, model.rise, level));
        s.words.push(say!("Baggerzeit ohne Lieferwege: {}", super::panels::clock(u64::from(w.digging_time_at(Kind::Digger, fill.steps(), fill.required)) * 1000)));
        s.why = if plan.tons[0] > plan.tons[1] { Some(Refused::Weight) } else if w.count(Kind::Digger) == 0 { Some(Refused::NoDigger) } else if w.digs.len() >= JOBS { Some(Refused::Swamped) } else { None };
        if s.why.is_some() {
            s.marks.iter_mut().for_each(|m| m.2 = HELD);
        }
        s
    }

    fn peeling(&self, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        let mut s = Sketch { command: Command::Strip { from, to }, at: to, size: [1, 1], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        let list = w.stripping(from, to);
        if list.is_empty() {
            s.why = Some(Refused::Native);
            return s;
        }
        s.size = [0, 0];
        for [x, y] in &list {
            let [a, b, c, d] = w.corners(*x, *y).map(|l| high(l) + 0.05);
            let p = [[*x as f32, a, *y as f32], [*x as f32 + 1.0, b, *y as f32], [*x as f32 + 1.0, c, *y as f32 + 1.0], [*x as f32, d, *y as f32 + 1.0]];
            (0..4).for_each(|i| s.marks.push((p[i], p[(i + 1) % 4], DIG)));
        }
        let n = list.len();
        s.words.push(say!("{} Felder geben {} Stein und {} Erde zurück", n, n * usize::from(STONE), n * usize::from(SOIL)));
        s
    }

    fn shaping(&self, how: Shaping, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        let to = [0, 1].map(|k| to[k].clamp(from[k] - WIDE + 1, from[k] + WIDE - 1));
        let mut s = Sketch { command: Command::Shape { how, from, to }, at: from, size: [0, 0], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        let survey = match w.survey(how, from, to) {
            Ok(survey) => survey,
            Err(why) => {
                (s.size, s.why) = ([1, 1], Some(why));
                return s;
            }
        };
        let goal = |x: i32, y: i32| survey.corners.iter().find(|c| c.0 == [x, y]).map_or(w.level(x, y), |c| c.1);
        let point = |x: i32, y: i32, level: u8| [x as f32, high(level) + 0.05, y as f32];
        for ([x, y], level, _) in &survey.corners {
            let (now, paint) = (w.level(*x, *y), if *level > w.level(*x, *y) { FILL } else { DIG });
            s.marks.push((point(*x, *y, now), point(*x, *y, *level), paint));
            for [a, b] in [[x + 1, *y], [*x, y + 1]] {
                if survey.corners.iter().any(|c| c.0 == [a, b]) {
                    // What will be dug away would hide its own floor: there the lines lie on top.
                    s.marks.push((point(*x, *y, now.max(*level)), point(a, b, w.level(a, b).max(goal(a, b))), paint));
                }
            }
        }
        for [x, y] in &survey.blocked {
            let p = point(*x, *y, w.level(*x, *y));
            s.marks.push((p, [p[0], p[1] + 0.35, p[2]], HELD));
        }
        if survey.corners.is_empty() {
            // At least the field one points at.
            (s.at, s.size) = (to, [1, 1]);
            s.why = Some(if survey.rock { Refused::NoMiller } else if survey.blocked.is_empty() { Refused::Even } else { Refused::Held });
            return s;
        }
        let rock = survey.corners.iter().any(|c| c.2);
        let kind = if rock { Kind::Miller } else { Kind::Digger };
        if how == Shaping::Ramp && !survey.blocked.is_empty() {
            s.why = Some(if survey.rock { Refused::NoMiller } else { Refused::Held });
            return s;
        }
        s.why = (w.count(kind) == 0).then_some(if rock { Refused::NoMiller } else { Refused::NoDigger });
        s.words.push(say!("Abtragen: {} · Aufschütten: {} · Abraum im Lager: {}", survey.dug, survey.filled, w.stock[Good::Spoil as usize]));
        s.words.push(self.duration(w.digging_time(kind, survey.dug + survey.filled)));
        if !survey.blocked.is_empty() {
            s.words.push(say!("{} Ecken bleiben, wie sie sind", survey.blocked.len()));
            if survey.rock && !rock {
                s.words.push(String::from("Für den steilen Fels fehlt ein Fräsenschuppen"));
            }
        }
        s
    }

    fn duration(&self, seconds: u32) -> String {
        if seconds < 90 { say!("Dauert etwa {} Sekunden", seconds) } else { say!("Dauert etwa {} Minuten", (seconds + 30) / 60) }
    }

    fn bed_marks(&self, marks: &mut Vec<(V3, V3, Paint)>, bed: &[(u16, u8)]) {
        let w = &self.world;
        let point = |(i, level): &(u16, u8)| { let [x, y] = place(usize::from(*i)); [x as f32 + 0.5, high(*level) + 0.08, y as f32 + 0.5] };
        for (i, f) in bed.iter().enumerate() {
            let p = point(f);
            let ground = w.height_at(p[0], p[2]) + 0.08;
            marks.push((p, [p[0], ground.max(p[1] + 0.02), p[2]], DIG));
            if let Some(next) = bed.get(i + 1) {
                marks.push((p, point(next), FLOW));
            }
        }
    }
    fn bed(&self, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        let mut s = Sketch { command: Command::Canal { from, to }, at: to, size: [1, 1], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        match w.bed(from, to) {
            Ok(bed) => {
                s.size = [0, 0];
                self.bed_marks(&mut s.marks, &bed);
                s.words.push(say!("{} Felder", bed.len()));
                s.words.push(self.duration(w.digging_time(Kind::Dredger, bed.len() as u32)));
                s.why = (w.count(Kind::Dredger) == 0).then_some(Refused::NoDredger);
            }
            Err(why) => s.why = Some(why),
        }
        s
    }

    /// What is known about the water below: veins, and where the rod was.
    fn water_marks(&self, marks: &mut Vec<(V3, V3, Paint)>) {
        let w = &self.world;
        let top = |x: f32, y: f32| [x, w.height_at(x, y) + 0.10, y];
        for v in w.springs.veins.iter().filter(|v| v.found) {
            let [x, y] = place(usize::from(v.at)).map(|v| v as f32 + 0.5);
            for (a, b) in [([-0.45, 0.0], [0.45, 0.0]), ([0.0, -0.45], [0.0, 0.45])] {
                marks.push((top(x + a[0], y + a[1]), top(x + b[0], y + b[1]), FLOW));
            }
            let p = top(x, y);
            marks.push((p, [p[0], p[1] + 1.2, p[2]], FLOW));
        }
        for (area, pull) in &w.springs.searched {
            let [x, y] = corner_of(*area).map(|v| (v + AREA / 2) as f32);
            // The direction a weak pull had, or a cross for nothing.
            match pull {
                Pull::Weak(d) => {
                    let [a, b] = d.map(f32::from);
                    let (tail, head) = ([x - a, y - b], [x + a * 2.0, y + b * 2.0]);
                    marks.push((top(tail[0], tail[1]), top(head[0], head[1]), FLOW));
                    for side in [-0.6, 0.6] {
                        marks.push((top(head[0], head[1]), top(head[0] - a * 0.7 - b * side, head[1] - b * 0.7 + a * side), FLOW));
                    }
                }
                Pull::Still => for side in [-0.5, 0.5] {
                    marks.push((top(x - 0.5, y - side), top(x + 0.5, y + side), HELD));
                },
                Pull::Strong => {}
            }
        }
    }

    fn dowsing(&self, [x, y]: [i32; 2]) -> Sketch {
        let w = &self.world;
        let at = area_of(x, y).map_or([x, y], corner_of);
        let mut s = Sketch { command: Command::Dowse { x, y }, at, size: [AREA; 2], level: w.corners(x, y).into_iter().max().unwrap_or(BASE), marks: Vec::new(), words: Vec::new(), price: Some((FEE, Vec::new())), why: w.can_dowse(x, y).err() };
        self.water_marks(&mut s.marks);
        if let Some(walk) = w.springs.walk {
            s.words.push(say!("Der Rutengänger braucht noch {}", super::panels::clock(walk.until.saturating_sub(w.now))));
        }
        let found = w.springs.veins.iter().filter(|v| v.found).count();
        s.words.push(say!("Gefundene Wasseradern: {}", found));
        s
    }

    fn boring(&self, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        // Close to a vein is close enough.
        let near = w.springs.veins.iter().filter(|v| v.found).map(|v| (v, place(usize::from(v.at)))).find(|(_, p)| (p[0] - from[0]).abs().max((p[1] - from[1]).abs()) <= 2);
        let [x, y] = near.map_or(from, |n| n.1).map(|v| v - 1);
        let own = |p: [i32; 2]| (0..2).all(|k| (0..3).contains(&(p[k] - [x, y][k])));
        let build = Command::Build { kind: Kind::BeamPump, x, y, turn: 0 };
        let drag = self.pulled.is_some() && !own(to) && to != from;
        let mut s = Sketch { command: if drag { Command::Bore { x, y, to } } else { build }, at: [x, y], size: [3, 3], level: w.corners(x + 1, y + 1).into_iter().max().unwrap_or(BASE), marks: Vec::new(), words: Vec::new(), price: None, why: w.can_build(Kind::BeamPump, x, y, 0).err() };
        self.water_marks(&mut s.marks);
        if let Some((v, _)) = near {
            s.words.push(say!("Diese Ader gibt {} Wasser pro Minute", v.gives));
        }
        s.why = s.why.or(if w.count(Kind::Digger) == 0 { Some(Refused::NoDigger) } else if w.digs.len() >= JOBS { Some(Refused::Swamped) } else { None });
        if !drag {
            return s;
        }
        match w.bed_from_pump(x, y, to) {
            Ok(bed) => {
                self.bed_marks(&mut s.marks, &bed);
                s.words.push(say!("{} Felder", bed.len()));
                s.words.push(self.duration(w.digging_time(Kind::Dredger, bed.len() as u32)));
                s.why = s.why.or((w.count(Kind::Dredger) == 0).then_some(Refused::NoDredger));
            }
            Err(why) => s.why = s.why.or(Some(why)),
        }
        s
    }

    fn spanning(&self, span: Span, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        // The mouse need not follow the line exactly.
        let d = [to[0] - from[0], to[1] - from[1]];
        let to = if d[0].abs() >= d[1].abs() { [to[0], from[1]] } else { [from[0], to[1]] };
        let mut s = Sketch { command: Command::Span { span, from, to }, at: to, size: [1, 1], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        s.why = w.can_span(span, from, to).err();
        if span == Span::Tunnel && s.why.is_none() && w.count(Kind::Miller) == 0 {
            s.why = Some(Refused::NoMiller);
        }
        let Some((inner, _)) = between(from, to).filter(|b| !b.0.is_empty()) else { return s };
        let paint = if s.why.is_none() { FILL } else { HELD };
        if [from, to].iter().all(|[x, y]| w.field(*x, *y).ground != Ground::Sky) {
            s.size = [0, 0];
            let link = Link { span, from: index(from[0], from[1]) as u16, to: index(to[0], to[1]) as u16 };
            let middle = |[x, y]: [i32; 2]| [x as f32 + 0.5, w.height_at(x as f32 + 0.5, y as f32 + 0.5) + 0.10, y as f32 + 0.5];
            let mut last = middle(from);
            for [x, y] in inner.iter().copied() {
                let p = [x as f32 + 0.5, w.link_height(&link, x as f32 + 0.5, y as f32 + 0.5) + 0.10, y as f32 + 0.5];
                s.marks.push((last, p, paint));
                let ground = w.height_at(p[0], p[2]);
                if span != Span::Lift && w.field(x, y).ground != Ground::Sky {
                    s.marks.push((p, [p[0], ground + 0.02, p[2]], paint));
                }
                last = p;
            }
            s.marks.push((last, middle(to), paint));
        }
        let n = inner.len() as i32;
        s.words.push(say!("{} von {} Feldern", n, span.long()));
        if span == Span::Tunnel {
            s.words.push(self.duration(w.digging_time(Kind::Miller, 2 * n as u32)));
        }
        s.price = Some(span.price(n));
        s
    }
}
