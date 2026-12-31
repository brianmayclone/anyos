//! What a tool that is drawn over the ground would do, before the button
//! comes up: bars of light in the picture and a few words.

use alloc::string::String;
use alloc::vec::Vec;

use super::act::Tool;
use super::session::Session;
use crate::math::V3;
use crate::rules::earth::{Shaping, WIDE};
use crate::rules::goods::Good;
use crate::rules::island::{index, place, Ground};
use crate::rules::land::{high, BASE};
use crate::rules::links::{between, Link, Span};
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

    fn bed(&self, from: [i32; 2], to: [i32; 2]) -> Sketch {
        let w = &self.world;
        let mut s = Sketch { command: Command::Canal { from, to }, at: to, size: [1, 1], level: BASE, marks: Vec::new(), words: Vec::new(), price: None, why: None };
        match w.bed(from, to) {
            Ok(bed) => {
                s.size = [0, 0];
                let point = |(i, level): &(u16, u8)| { let [x, y] = place(usize::from(*i)); [x as f32 + 0.5, high(*level) + 0.08, y as f32 + 0.5] };
                for (i, f) in bed.iter().enumerate() {
                    let p = point(f);
                    let ground = w.height_at(p[0], p[2]) + 0.08;
                    s.marks.push((p, [p[0], ground.max(p[1] + 0.02), p[2]], DIG));
                    if let Some(next) = bed.get(i + 1) {
                        s.marks.push((p, point(next), FLOW));
                    }
                }
                s.words.push(say!("{} Felder", bed.len()));
                s.words.push(self.duration(w.digging_time(Kind::Dredger, bed.len() as u32)));
                s.why = (w.count(Kind::Dredger) == 0).then_some(Refused::NoDredger);
            }
            Err(why) => s.why = Some(why),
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
