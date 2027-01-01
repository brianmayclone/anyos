//! The small programs that draw the letters of Type 1 and CFF fonts.
use crate::{Path, Segment};
use alloc::vec::Vec;

/// Commands of one letter.
const STEPS: usize = 200_000;

pub struct Letter {
    pub path: Path,
    /// Width from the program itself; for CFF the difference to the usual one.
    pub width: Option<f64>,
    /// Base and accent by their standard codes, and the place of the accent.
    pub accent: Option<(usize, usize, f64, f64)>,
}

struct Pen {
    at: [f64; 2],
    path: Path,
    open: bool,
}
impl Pen {
    fn close(&mut self) {
        if core::mem::take(&mut self.open) {
            self.path.push(Segment::Close);
        }
    }
    fn go(&mut self, dx: f64, dy: f64) {
        self.close();
        self.at = [self.at[0] + dx, self.at[1] + dy];
        self.path.push(Segment::Move(self.at));
        self.open = true;
    }
    fn line(&mut self, dx: f64, dy: f64) {
        self.begin();
        self.at = [self.at[0] + dx, self.at[1] + dy];
        self.path.push(Segment::Line(self.at));
    }
    fn begin(&mut self) {
        if !self.open {
            self.path.push(Segment::Move(self.at));
            self.open = true;
        }
    }
    fn curve(&mut self, d: [f64; 6]) {
        self.begin();
        let a = [self.at[0] + d[0], self.at[1] + d[1]];
        let b = [a[0] + d[2], a[1] + d[3]];
        self.at = [b[0] + d[4], b[1] + d[5]];
        self.path.push(Segment::Curve([a, b, self.at]));
    }
}

/// Type 2, as in CFF. `own` and `shared` give the parts that letters have in common.
pub fn type2<'a>(code: &'a [u8], own: &dyn Fn(i32) -> Option<&'a [u8]>, shared: &dyn Fn(i32) -> Option<&'a [u8]>) -> Letter {
    let mut pen = Pen { at: [0.; 2], path: Vec::new(), open: false };
    let mut letter = Letter { path: Vec::new(), width: None, accent: None };
    let mut s: Vec<f64> = Vec::with_capacity(48);
    let mut store = [0f64; 32];
    let (mut hints, mut first) = (0usize, true);
    let mut calls: Vec<(&[u8], usize)> = Vec::new();
    let (mut code, mut at) = (code, 0usize);
    for _ in 0..STEPS {
        let Some(&op) = code.get(at) else {
            let Some(back) = calls.pop() else { break };
            (code, at) = back;
            continue;
        };
        at += 1;
        if op >= 32 || op == 28 {
            let next = |n: usize| code.get(at + n).copied().unwrap_or(0) as i32;
            let (value, used) = match op {
                28 => (((next(0) << 8 | next(1)) as i16) as f64, 2),
                32..=246 => (op as f64 - 139., 0),
                247..=250 => (((op as i32 - 247) * 256 + next(0) + 108) as f64, 1),
                251..=254 => ((-(op as i32 - 251) * 256 - next(0) - 108) as f64, 1),
                _ => ((next(0) << 24 | next(1) << 16 | next(2) << 8 | next(3)) as f64 / 65536., 4),
            };
            at += used;
            if s.len() < 513 {
                s.push(value);
            }
            continue;
        }
        // The first command that clears the stack may have the width before its numbers.
        let mut take_width = |s: &mut Vec<f64>, extra: fn(usize) -> bool| {
            if core::mem::take(&mut first) && extra(s.len()) && !s.is_empty() {
                letter.width = Some(s.remove(0));
            }
        };
        match op {
            1 | 3 | 18 | 23 => {
                take_width(&mut s, |n| n % 2 == 1);
                hints += s.len() / 2;
                s.clear();
            }
            19 | 20 => {
                take_width(&mut s, |n| n % 2 == 1);
                hints += s.len() / 2;
                s.clear();
                at += hints.div_ceil(8);
            }
            21 => {
                take_width(&mut s, |n| n > 2);
                if let [x, y, ..] = s[..] {
                    pen.go(x, y);
                }
                s.clear();
            }
            22 | 4 => {
                take_width(&mut s, |n| n > 1);
                let v = s.first().copied().unwrap_or(0.);
                if op == 22 { pen.go(v, 0.) } else { pen.go(0., v) }
                s.clear();
            }
            5 => {
                s.chunks_exact(2).for_each(|p| pen.line(p[0], p[1]));
                s.clear();
            }
            6 | 7 => {
                for (i, v) in s.iter().enumerate() {
                    if (i % 2 == 0) == (op == 6) { pen.line(*v, 0.) } else { pen.line(0., *v) }
                }
                s.clear();
            }
            8 => {
                s.chunks_exact(6).for_each(|p| pen.curve([p[0], p[1], p[2], p[3], p[4], p[5]]));
                s.clear();
            }
            24 => {
                let curves = s.len().saturating_sub(2) / 6 * 6;
                s[..curves].chunks_exact(6).for_each(|p| pen.curve([p[0], p[1], p[2], p[3], p[4], p[5]]));
                if let [x, y, ..] = s[curves..] {
                    pen.line(x, y);
                }
                s.clear();
            }
            25 => {
                let lines = s.len().saturating_sub(6) / 2 * 2;
                s[..lines].chunks_exact(2).for_each(|p| pen.line(p[0], p[1]));
                if let [a, b, c, d, e, f, ..] = s[lines..] {
                    pen.curve([a, b, c, d, e, f]);
                }
                s.clear();
            }
            26 | 27 => {
                let odd = s.len() % 4;
                let mut side = if odd != 0 { s[0] } else { 0. };
                for p in s[(odd != 0) as usize..].chunks_exact(4) {
                    let side = core::mem::take(&mut side);
                    pen.curve(if op == 26 { [side, p[0], p[1], p[2], 0., p[3]] } else { [p[0], side, p[1], p[2], p[3], 0.] });
                }
                s.clear();
            }
            30 | 31 => {
                let mut flat = op == 31;
                let curves = s.len() / 4;
                for (i, p) in s.chunks_exact(4).enumerate() {
                    let last = if i + 1 == curves && s.len() % 4 == 1 { s[s.len() - 1] } else { 0. };
                    pen.curve(if flat { [p[0], 0., p[1], p[2], last, p[3]] } else { [0., p[0], p[1], p[2], p[3], last] });
                    flat = !flat;
                }
                s.clear();
            }
            10 | 29 => {
                let part = s.pop().and_then(|n| if op == 10 { own(n as i32) } else { shared(n as i32) });
                if let (Some(part), true) = (part, calls.len() < 12) {
                    calls.push((code, at));
                    (code, at) = (part, 0);
                }
            }
            11 => {
                if let Some(back) = calls.pop() {
                    (code, at) = back;
                }
            }
            14 => {
                take_width(&mut s, |n| matches!(n, 1 | 5));
                if let [x, y, base, accent, ..] = s[..] {
                    letter.accent = Some((base as usize, accent as usize, x, y));
                }
                break;
            }
            12 => {
                let op = code.get(at).copied().unwrap_or(0);
                at += 1;
                if (34..=37).contains(&op) {
                    flex(op, &s, &mut pen);
                    s.clear();
                } else {
                    calculate(op, &mut s, &mut store);
                }
            }
            _ => s.clear(),
        }
    }
    pen.close();
    letter.path = pen.path;
    letter
}

fn flex(op: u8, s: &[f64], pen: &mut Pen) {
    match (op, s) {
        (35, &[a, b, c, d, e, f, g, h, i, j, k, l, ..]) => {
            pen.curve([a, b, c, d, e, f]);
            pen.curve([g, h, i, j, k, l]);
        }
        (34, &[a, b, c, d, e, f, g, ..]) => {
            pen.curve([a, 0., b, c, d, 0.]);
            pen.curve([e, 0., f, -c, g, 0.]);
        }
        (36, &[a, b, c, d, e, f, g, h, i, ..]) => {
            pen.curve([a, b, c, d, e, 0.]);
            pen.curve([f, 0., g, h, i, -(b + d + h)]);
        }
        (37, &[a, b, c, d, e, f, g, h, i, j, last, ..]) => {
            let (x, y) = (a + c + e + g + i, b + d + f + h + j);
            pen.curve([a, b, c, d, e, f]);
            pen.curve(if x.abs() > y.abs() { [g, h, i, j, last, -y] } else { [g, h, i, j, -x, last] });
        }
        _ => {}
    }
}

fn calculate(op: u8, s: &mut Vec<f64>, store: &mut [f64; 32]) {
    let mut pop = || s.pop().unwrap_or(0.);
    let flag = |b: bool| b as u8 as f64;
    let result = match op {
        3 => { let b = pop(); flag(pop() != 0. && b != 0.) }
        4 => { let b = pop(); flag(pop() != 0. || b != 0.) }
        5 => flag(pop() == 0.),
        9 => pop().abs(),
        10 => pop() + pop(),
        11 => { let b = pop(); pop() - b }
        12 => { let b = pop(); if b != 0. { pop() / b } else { pop() } }
        14 => -pop(),
        15 => flag(pop() == pop()),
        18 => { pop(); return }
        20 => {
            let i = pop() as usize;
            let v = pop();
            if let Some(slot) = store.get_mut(i) {
                *slot = v;
            }
            return;
        }
        21 => store.get(pop() as usize).copied().unwrap_or(0.),
        22 => { let (d, c, b, a) = (pop(), pop(), pop(), pop()); if c <= d { a } else { b } }
        23 => 0.5,
        24 => pop() * pop(),
        26 => crate::maths::root(pop()),
        27 => { let v = pop(); s.push(v); v }
        28 => { let (b, a) = (pop(), pop()); s.push(b); a }
        29 => {
            let i = pop().max(0.) as usize;
            s.len().checked_sub(1 + i).map_or(0., |i| s[i])
        }
        30 => {
            let (turn, count) = (pop() as i64, pop().max(0.) as usize);
            let len = s.len();
            if count > 0 && count <= len {
                s[len - count..].rotate_right(turn.rem_euclid(count as i64) as usize);
            }
            return;
        }
        _ => return s.clear(),
    };
    s.push(result);
}

/// Type 1. The parts are without the encryption.
pub fn type1(code: &[u8], parts: &[Vec<u8>]) -> Letter {
    let mut pen = Pen { at: [0.; 2], path: Vec::new(), open: false };
    let mut letter = Letter { path: Vec::new(), width: None, accent: None };
    let mut s: Vec<f64> = Vec::new();
    let mut calls: Vec<(&[u8], usize)> = Vec::new();
    // What a call of the interpreter leaves for `pop`, and the points of a flat curve.
    let (mut left, mut bend): (Vec<f64>, Option<Vec<[f64; 2]>>) = (Vec::new(), None);
    let mut start = 0.;
    let (mut code, mut at) = (code, 0usize);
    for _ in 0..STEPS {
        let Some(&op) = code.get(at) else {
            let Some(back) = calls.pop() else { break };
            (code, at) = back;
            continue;
        };
        at += 1;
        if op >= 32 {
            let next = |n: usize| code.get(at + n).copied().unwrap_or(0) as i32;
            let (value, used) = match op {
                32..=246 => (op as i32 - 139, 0),
                247..=250 => ((op as i32 - 247) * 256 + next(0) + 108, 1),
                251..=254 => (-(op as i32 - 251) * 256 - next(0) - 108, 1),
                _ => (next(0) << 24 | next(1) << 16 | next(2) << 8 | next(3), 4),
            };
            at += used;
            if s.len() < 64 {
                s.push(value as f64);
            }
            continue;
        }
        let mut go = |pen: &mut Pen, dx: f64, dy: f64| match &mut bend {
            Some(points) => {
                pen.at = [pen.at[0] + dx, pen.at[1] + dy];
                points.push(pen.at);
            }
            None => pen.go(dx, dy),
        };
        match (op, &s[..]) {
            (13, &[side, width, ..]) => {
                (pen.at, start) = ([side, 0.], side);
                letter.width = Some(width);
            }
            (21, &[.., x, y]) => go(&mut pen, x, y),
            (22, &[.., x]) => go(&mut pen, x, 0.),
            (4, &[.., y]) => go(&mut pen, 0., y),
            (5, &[x, y, ..]) => pen.line(x, y),
            (6, &[x, ..]) => pen.line(x, 0.),
            (7, &[y, ..]) => pen.line(0., y),
            (8, &[a, b, c, d, e, f, ..]) => pen.curve([a, b, c, d, e, f]),
            (30, &[a, b, c, d, ..]) => pen.curve([0., a, b, c, d, 0.]),
            (31, &[a, b, c, d, ..]) => pen.curve([a, 0., b, c, 0., d]),
            (9, _) => pen.close(),
            (10, _) => {
                let part = s.pop().filter(|n| *n >= 0.).and_then(|n| parts.get(n as usize));
                if let (Some(part), true) = (part, calls.len() < 12) {
                    calls.push((code, at));
                    (code, at) = (part, 0);
                }
                continue;
            }
            (11, _) => {
                if let Some(back) = calls.pop() {
                    (code, at) = back;
                }
                continue;
            }
            (14, _) => break,
            (12, _) => {
                let op = code.get(at).copied().unwrap_or(0);
                at += 1;
                match (op, &s[..]) {
                    (6, &[side, x, y, base, accent, ..]) => {
                        letter.accent = Some((base as usize, accent as usize, x - side + start, y));
                        break;
                    }
                    (7, &[x, y, width, _, ..]) => {
                        (pen.at, start) = ([x, y], x);
                        letter.width = Some(width);
                    }
                    (12, &[.., a, b]) => {
                        s.truncate(s.len() - 2);
                        s.push(if b != 0. { a / b } else { 0. });
                        continue;
                    }
                    (16, _) => {
                        let (which, count) = (s.pop().unwrap_or(0.) as i32, s.pop().unwrap_or(0.).max(0.) as usize);
                        let given = s.split_off(s.len() - count.min(s.len()));
                        left = given.iter().rev().copied().collect();
                        match which {
                            1 => bend = Some(Vec::new()),
                            0 => {
                                if let Some(&[_, a, b, c, d, e, f]) = bend.take().as_deref() {
                                    pen.begin();
                                    pen.path.extend([Segment::Curve([a, b, c]), Segment::Curve([d, e, f])]);
                                    pen.at = f;
                                }
                                left = Vec::from([pen.at[1], pen.at[0]]);
                            }
                            3 => left = Vec::from([3.]),
                            _ => {}
                        }
                        // `pop` takes from the end.
                        if which > 3 || which == 2 {
                            left = given;
                        }
                        continue;
                    }
                    (17, _) => {
                        s.push(left.pop().unwrap_or(0.));
                        continue;
                    }
                    (33, &[.., x, y]) => pen.at = [x, y],
                    _ => {}
                }
            }
            _ => {}
        }
        s.clear();
    }
    pen.close();
    letter.path = pen.path;
    letter
}
