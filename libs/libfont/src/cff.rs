//! Compact Font Format (CFF Type 2) outline extraction.
//!
//! Decodes the glyphs of OpenType/CFF fonts, name-keyed and CID-keyed, and
//! feeds flattened outlines into the existing font rasterizer. Hints are only
//! skipped: the rasterizer fits all fonts to the pixel grid in the same way.

use alloc::vec::Vec;

use crate::ttf::{GlyphOutline, GlyphPoint};

#[derive(Clone, Copy)]
struct Index<'a> {
    data: &'a [u8],
    count: usize,
    off_size: usize,
    offsets_base: usize,
    objects_base: usize,
}

#[derive(Default, Clone, Copy)]
struct TopDict {
    charstrings: usize,
    private_size: usize,
    private_offset: usize,
    /// Only in CID-keyed fonts: a private area for each group of glyphs.
    fd_array: usize,
    fd_select: usize,
}

#[derive(Default, Clone, Copy)]
struct PrivateDict {
    subrs_offset: usize,
}

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
}

struct Builder {
    contours: Vec<Vec<Point>>,
    current: Vec<Point>,
    x: f32,
    y: f32,
}

impl Builder {
    fn new() -> Self {
        Self { contours: Vec::new(), current: Vec::new(), x: 0.0, y: 0.0 }
    }

    fn move_to(&mut self, x: f32, y: f32) {
        self.close_contour();
        self.x = x;
        self.y = y;
        self.current.push(Point { x, y });
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if self.current.is_empty() {
            self.current.push(Point { x: self.x, y: self.y });
        }
        self.x = x;
        self.y = y;
        self.current.push(Point { x, y });
    }

    fn curve_to(&mut self, c1: Point, c2: Point, p: Point) {
        if self.current.is_empty() {
            self.current.push(Point { x: self.x, y: self.y });
        }
        let p0 = Point { x: self.x, y: self.y };
        flatten_cubic(p0, c1, c2, p, &mut self.current, 0);
        self.x = p.x;
        self.y = p.y;
    }

    fn close_contour(&mut self) {
        if self.current.len() >= 2 {
            self.contours.push(core::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }

    fn finish(mut self) -> Option<GlyphOutline> {
        self.close_contour();
        if self.contours.is_empty() {
            return None;
        }

        let mut points = Vec::new();
        let mut contour_ends = Vec::new();
        let mut x_min = i32::MAX;
        let mut y_min = i32::MAX;
        let mut x_max = i32::MIN;
        let mut y_max = i32::MIN;

        for contour in &self.contours {
            for p in contour {
                let p = (round(p.x), round(p.y));
                x_min = x_min.min(p.0);
                y_min = y_min.min(p.1);
                x_max = x_max.max(p.0);
                y_max = y_max.max(p.1);
                points.push(GlyphPoint {
                    x: clamp_i16(p.0),
                    y: clamp_i16(p.1),
                    on_curve: true,
                });
            }
            contour_ends.push(points.len().saturating_sub(1) as u16);
        }

        Some(GlyphOutline {
            num_contours: contour_ends.len() as i16,
            x_min: clamp_i16(x_min),
            y_min: clamp_i16(y_min),
            x_max: clamp_i16(x_max),
            y_max: clamp_i16(y_max),
            contour_ends,
            points,
        })
    }
}

pub fn glyph_outline(data: &[u8], glyph_id: u16) -> Option<GlyphOutline> {
    if data.len() < 4 {
        return None;
    }
    let hdr_size = data[2] as usize;
    if hdr_size >= data.len() {
        return None;
    }

    let name_index = parse_index(data, hdr_size)?;
    let top_index = parse_index(data, name_index.end())?;
    let string_index = parse_index(data, top_index.end())?;
    let global_subrs = parse_index(data, string_index.end())?;
    let top_obj = top_index.get(0)?;
    let top = parse_top_dict(top_obj);
    if top.charstrings == 0 {
        return None;
    }

    let charstrings = parse_index(data, top.charstrings)?;
    let charstring = charstrings.get(glyph_id as usize)?;
    let group = if top.fd_array > 0 {
        let index = fd_index(data, top.fd_select, glyph_id)?;
        parse_top_dict(parse_index(data, top.fd_array)?.get(index)?)
    } else {
        top
    };
    let mut interpreter = Interpreter {
        global: global_subrs,
        local: local_subrs(data, &group),
        builder: Builder::new(),
        stack: Vec::new(),
        transient: [0.0; 32],
        stems: 0,
        width_seen: false,
        steps: 0,
    };
    interpreter.run(charstring, 0)?;
    interpreter.builder.finish()
}

fn local_subrs<'a>(data: &'a [u8], group: &TopDict) -> Option<Index<'a>> {
    let end = group.private_offset.checked_add(group.private_size)?;
    let private = parse_private_dict(data.get(group.private_offset..end)?);
    if private.subrs_offset == 0 {
        return None;
    }
    parse_index(data, group.private_offset.checked_add(private.subrs_offset)?)
}

/// The group of a glyph in a CID-keyed font.
fn fd_index(data: &[u8], select: usize, glyph: u16) -> Option<usize> {
    let table = data.get(select..)?;
    match *table.first()? {
        0 => table.get(1 + glyph as usize).map(|&group| group as usize),
        3 => {
            let ranges = table.get(3..)?.chunks_exact(3).take(read_u16(table.get(1..3)?, 0) as usize);
            ranges.take_while(|range| read_u16(range, 0) <= glyph).last().map(|range| range[2] as usize)
        }
        _ => None,
    }
}

fn round(value: f32) -> i32 {
    (value + if value < 0.0 { -0.5 } else { 0.5 }) as i32
}

fn parse_index<'a>(data: &'a [u8], off: usize) -> Option<Index<'a>> {
    if off + 2 > data.len() {
        return None;
    }
    let count = read_u16(data, off) as usize;
    if count == 0 {
        return Some(Index { data, count: 0, off_size: 0, offsets_base: off + 2, objects_base: off + 2 });
    }
    let off_size = *data.get(off + 2)? as usize;
    if !(1..=4).contains(&off_size) {
        return None;
    }
    let offsets_base = off + 3;
    let objects_base = offsets_base.checked_add((count + 1).checked_mul(off_size)?)?;
    if objects_base > data.len() {
        return None;
    }
    let last = read_offset(data, offsets_base + count * off_size, off_size)?;
    if last == 0 {
        return None;
    }
    let end = objects_base.checked_add(last as usize - 1)?;
    if end > data.len() {
        return None;
    }
    Some(Index { data, count, off_size, offsets_base, objects_base })
}

impl<'a> Index<'a> {
    fn end(&self) -> usize {
        if self.count == 0 {
            return self.objects_base;
        }
        let last = read_offset(self.data, self.offsets_base + self.count * self.off_size, self.off_size).unwrap_or(1);
        self.objects_base + last as usize - 1
    }

    fn get(&self, idx: usize) -> Option<&'a [u8]> {
        if idx >= self.count {
            return None;
        }
        let start = read_offset(self.data, self.offsets_base + idx * self.off_size, self.off_size)? as usize;
        let end = read_offset(self.data, self.offsets_base + (idx + 1) * self.off_size, self.off_size)? as usize;
        if start == 0 || end < start {
            return None;
        }
        let a = self.objects_base + start - 1;
        let b = self.objects_base + end - 1;
        self.data.get(a..b)
    }
}

fn parse_top_dict(data: &[u8]) -> TopDict {
    let mut out = TopDict::default();
    let mut stack = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        if let Some(v) = read_dict_number(data, &mut i) {
            stack.push(v);
            continue;
        }
        let op = data[i];
        i += 1;
        let op2 = if op == 12 && i < data.len() {
            let b = data[i];
            i += 1;
            1200 + b as u16
        } else {
            op as u16
        };
        match op2 {
            1236 => out.fd_array = stack.last().copied().unwrap_or(0).max(0) as usize,
            1237 => out.fd_select = stack.last().copied().unwrap_or(0).max(0) as usize,
            17 => out.charstrings = stack.last().copied().unwrap_or(0).max(0) as usize,
            18 => {
                if stack.len() >= 2 {
                    out.private_size = stack[stack.len() - 2].max(0) as usize;
                    out.private_offset = stack[stack.len() - 1].max(0) as usize;
                }
            }
            _ => {}
        }
        stack.clear();
    }
    out
}

fn parse_private_dict(data: &[u8]) -> PrivateDict {
    let mut out = PrivateDict::default();
    let mut stack = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        if let Some(v) = read_dict_number(data, &mut i) {
            stack.push(v);
            continue;
        }
        let op = data[i];
        i += 1;
        let op2 = if op == 12 && i < data.len() {
            let b = data[i];
            i += 1;
            1200 + b as u16
        } else {
            op as u16
        };
        if op2 == 19 {
            out.subrs_offset = stack.last().copied().unwrap_or(0).max(0) as usize;
        }
        stack.clear();
    }
    out
}

/// Runs the Type 2 charstring of one glyph (Adobe Technical Note 5177).
/// Subroutines share the operands, the hints and the pen with their caller.
struct Interpreter<'a> {
    global: Index<'a>,
    local: Option<Index<'a>>,
    builder: Builder,
    stack: Vec<f32>,
    /// Scratch values of `put` and `get`.
    transient: [f32; 32],
    stems: usize,
    /// The first operator that clears the stack may carry the glyph width.
    width_seen: bool,
    steps: usize,
}

const MAX_OPERANDS: usize = 513;
const MAX_STEPS: usize = 200_000;

impl<'a> Interpreter<'a> {
    fn line(&mut self, dx: f32, dy: f32) {
        self.builder.line_to(self.builder.x + dx, self.builder.y + dy);
    }

    fn curve(&mut self, d: [f32; 6]) {
        let c1 = Point { x: self.builder.x + d[0], y: self.builder.y + d[1] };
        let c2 = Point { x: c1.x + d[2], y: c1.y + d[3] };
        self.builder.curve_to(c1, c2, Point { x: c2.x + d[4], y: c2.y + d[5] });
    }

    /// Drop the width if there is one more operand than the operator takes.
    fn take_width(&mut self, extra: bool) {
        if !self.width_seen && extra && !self.stack.is_empty() {
            self.stack.remove(0);
        }
        self.width_seen = true;
    }

    fn take_stems(&mut self) {
        self.take_width(self.stack.len() % 2 == 1);
        self.stems += self.stack.len() / 2;
        self.stack.clear();
    }

    fn move_by(&mut self, horizontal: bool, vertical: bool) -> Option<()> {
        let operands = usize::from(horizontal) + usize::from(vertical);
        self.take_width(self.stack.len() > operands);
        let dx = if horizontal { *self.stack.first()? } else { 0.0 };
        let dy = if vertical { *self.stack.get(operands - 1)? } else { 0.0 };
        self.builder.move_to(self.builder.x + dx, self.builder.y + dy);
        self.stack.clear();
        Some(())
    }

    /// Returns true once the glyph has ended.
    fn run(&mut self, code: &'a [u8], depth: u32) -> Option<bool> {
        // The specification allows ten levels.
        if depth > 16 {
            return None;
        }
        let mut i = 0usize;
        while i < code.len() {
            self.steps += 1;
            if self.steps > MAX_STEPS || self.stack.len() > MAX_OPERANDS {
                return None;
            }
            let operator = code[i];
            if let Some(value) = read_char_number(code, &mut i) {
                self.stack.push(value);
                continue;
            }
            i += 1;
            match operator {
                // hstem, vstem, hstemhm, vstemhm
                1 | 3 | 18 | 23 => self.take_stems(),
                // hintmask, cntrmask: the operands are a last vstemhm.
                19 | 20 => {
                    self.take_stems();
                    i = i.checked_add(self.stems.div_ceil(8))?;
                    if i > code.len() {
                        return None;
                    }
                }
                4 => self.move_by(false, true)?,
                21 => self.move_by(true, true)?,
                22 => self.move_by(true, false)?,
                // callsubr, callgsubr
                10 | 29 => {
                    let number = self.stack.pop()? as i32;
                    let subrs = if operator == 10 { self.local? } else { self.global };
                    let body = subrs.get(biased_subr_index(number, subrs.count)?)?;
                    if self.run(body, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                14 => {
                    self.take_width(matches!(self.stack.len(), 1 | 5));
                    return Some(true);
                }
                12 => {
                    let operator = *code.get(i)?;
                    i += 1;
                    self.escape(operator)?;
                }
                _ => {
                    let operands = core::mem::take(&mut self.stack);
                    self.draw(operator, &operands);
                    self.stack = operands;
                    self.stack.clear();
                }
            }
        }
        Some(false)
    }

    fn draw(&mut self, operator: u8, args: &[f32]) {
        match operator {
            // rlineto
            5 => args.chunks_exact(2).for_each(|d| self.line(d[0], d[1])),
            // hlineto, vlineto
            6 | 7 => for (index, &d) in args.iter().enumerate() {
                if (index % 2 == 0) == (operator == 6) { self.line(d, 0.0) } else { self.line(0.0, d) }
            },
            // rrcurveto
            8 => self.curves(args),
            // rcurveline
            24 if args.len() >= 2 => {
                let (curves, line) = args.split_at(args.len() - 2);
                self.curves(curves);
                self.line(line[0], line[1]);
            }
            // rlinecurve
            25 if args.len() >= 6 => {
                let (lines, curve) = args.split_at(args.len() - 6);
                lines.chunks_exact(2).for_each(|d| self.line(d[0], d[1]));
                self.curves(curve);
            }
            // vvcurveto, hhcurveto
            26 | 27 => {
                let (mut aside, rest) = if args.len() % 4 == 1 { (args[0], &args[1..]) } else { (0.0, args) };
                for d in rest.chunks_exact(4) {
                    self.curve(if operator == 26 {
                        [aside, d[0], d[1], d[2], 0.0, d[3]]
                    } else {
                        [d[0], aside, d[1], d[2], d[3], 0.0]
                    });
                    aside = 0.0;
                }
            }
            // vhcurveto, hvcurveto
            30 | 31 => {
                let count = args.len() / 4;
                let last = if args.len() % 4 == 1 { args[args.len() - 1] } else { 0.0 };
                for (index, d) in args.chunks_exact(4).enumerate() {
                    let last = if index + 1 == count { last } else { 0.0 };
                    self.curve(if (index % 2 == 0) == (operator == 31) {
                        [d[0], 0.0, d[1], d[2], last, d[3]]
                    } else {
                        [0.0, d[0], d[1], d[2], d[3], last]
                    });
                }
            }
            _ => {}
        }
    }

    fn curves(&mut self, args: &[f32]) {
        args.chunks_exact(6).for_each(|d| self.curve([d[0], d[1], d[2], d[3], d[4], d[5]]));
    }

    /// Two-byte operators: flex curves and arithmetic.
    fn escape(&mut self, operator: u8) -> Option<()> {
        if (34..=37).contains(&operator) {
            let d = core::mem::take(&mut self.stack);
            let start = (self.builder.x, self.builder.y);
            match operator {
                // hflex
                34 if d.len() >= 7 => {
                    self.curve([d[0], 0.0, d[1], d[2], d[3], 0.0]);
                    self.curve([d[4], 0.0, d[5], -d[2], d[6], 0.0]);
                }
                // flex
                35 if d.len() >= 12 => self.curves(&d[..12]),
                // hflex1
                36 if d.len() >= 9 => {
                    self.curve([d[0], d[1], d[2], d[3], d[4], 0.0]);
                    let back = start.1 - (self.builder.y + d[7]);
                    self.curve([d[5], 0.0, d[6], d[7], d[8], back]);
                }
                // flex1: the last operand continues the longer direction.
                37 if d.len() >= 11 => {
                    let dx: f32 = d[..10].iter().step_by(2).sum();
                    let dy: f32 = d[..10].iter().skip(1).step_by(2).sum();
                    self.curves(&d[..6]);
                    let end = if dx.abs() > dy.abs() { (d[10], -dy) } else { (-dx, d[10]) };
                    self.curve([d[6], d[7], d[8], d[9], end.0, end.1]);
                }
                _ => return None,
            }
            return Some(());
        }
        let stack = &mut self.stack;
        let truth = |value: bool| if value { 1.0 } else { 0.0 };
        match operator {
            3 | 4 | 10 | 11 | 12 | 15 | 24 => {
                let (b, a) = (stack.pop()?, stack.pop()?);
                stack.push(match operator {
                    3 => truth(a != 0.0 && b != 0.0),
                    4 => truth(a != 0.0 || b != 0.0),
                    10 => a + b,
                    11 => a - b,
                    12 if b != 0.0 => a / b,
                    12 => return None,
                    15 => truth(a == b),
                    _ => a * b,
                });
            }
            5 | 9 | 14 => {
                let a = stack.pop()?;
                stack.push(match operator { 5 => truth(a == 0.0), 9 => a.abs(), _ => -a });
            }
            18 => { stack.pop()?; }
            20 => {
                let (at, value) = (stack.pop()? as usize, stack.pop()?);
                *self.transient.get_mut(at)? = value;
            }
            21 => {
                let at = stack.pop()? as usize;
                stack.push(*self.transient.get(at)?);
            }
            22 => {
                let (v2, v1, s2, s1) = (stack.pop()?, stack.pop()?, stack.pop()?, stack.pop()?);
                stack.push(if v1 <= v2 { s1 } else { s2 });
            }
            27 => { let a = *stack.last()?; stack.push(a); }
            28 => { let len = stack.len(); if len < 2 { return None; } stack.swap(len - 1, len - 2); }
            29 => {
                let at = stack.pop()?.max(0.0) as usize;
                let value = *stack.get(stack.len().checked_sub(at + 1)?)?;
                stack.push(value);
            }
            30 => {
                let (shift, count) = (stack.pop()? as i32, stack.pop()? as usize);
                let from = stack.len().checked_sub(count)?;
                if count > 0 {
                    stack[from..].rotate_right(shift.rem_euclid(count as i32) as usize);
                }
            }
            // random, sqrt and the reserved codes do not occur in fonts.
            _ => stack.clear(),
        }
        Some(())
    }
}

/// Split until the control points lie within a quarter unit of the chord.
fn flatten_cubic(p0: Point, p1: Point, p2: Point, p3: Point, out: &mut Vec<Point>, depth: u32) {
    let ux = 3.0 * p1.x - 2.0 * p0.x - p3.x;
    let uy = 3.0 * p1.y - 2.0 * p0.y - p3.y;
    let vx = 3.0 * p2.x - 2.0 * p3.x - p0.x;
    let vy = 3.0 * p2.y - 2.0 * p3.y - p0.y;
    let flat = ux.abs().max(uy.abs()).max(vx.abs()).max(vy.abs());
    if flat <= 8.0 || depth >= 8 {
        out.push(p3);
        return;
    }
    let p01 = mid(p0, p1);
    let p12 = mid(p1, p2);
    let p23 = mid(p2, p3);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);
    flatten_cubic(p0, p01, p012, p0123, out, depth + 1);
    flatten_cubic(p0123, p123, p23, p3, out, depth + 1);
}

fn mid(a: Point, b: Point) -> Point {
    Point { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 }
}

fn biased_subr_index(v: i32, count: usize) -> Option<usize> {
    let bias = if count < 1240 { 107 } else if count < 33900 { 1131 } else { 32768 };
    usize::try_from(v.checked_add(bias)?).ok().filter(|&index| index < count)
}

fn read_dict_number(data: &[u8], i: &mut usize) -> Option<i32> {
    let b = *data.get(*i)?;
    match b {
        28 => {
            if *i + 2 >= data.len() {
                return None;
            }
            let v = i16::from_be_bytes([data[*i + 1], data[*i + 2]]) as i32;
            *i += 3;
            Some(v)
        }
        29 => {
            if *i + 4 >= data.len() {
                return None;
            }
            let v = i32::from_be_bytes([data[*i + 1], data[*i + 2], data[*i + 3], data[*i + 4]]);
            *i += 5;
            Some(v)
        }
        30 => {
            *i += 1;
            while *i < data.len() {
                let n = data[*i];
                *i += 1;
                if (n & 0x0F) == 0x0F || (n >> 4) == 0x0F {
                    break;
                }
            }
            Some(0)
        }
        32..=246 => {
            *i += 1;
            Some(b as i32 - 139)
        }
        247..=250 => {
            if *i + 1 >= data.len() {
                return None;
            }
            let v = ((b as i32 - 247) * 256) + data[*i + 1] as i32 + 108;
            *i += 2;
            Some(v)
        }
        251..=254 => {
            if *i + 1 >= data.len() {
                return None;
            }
            let v = -((b as i32 - 251) * 256) - data[*i + 1] as i32 - 108;
            *i += 2;
            Some(v)
        }
        _ => None,
    }
}

fn read_char_number(data: &[u8], i: &mut usize) -> Option<f32> {
    let b = *data.get(*i)?;
    match b {
        28 => {
            if *i + 2 >= data.len() {
                return None;
            }
            let v = i16::from_be_bytes([data[*i + 1], data[*i + 2]]) as i32;
            *i += 3;
            Some(v as f32)
        }
        32..=246 => {
            *i += 1;
            Some((b as i32 - 139) as f32)
        }
        247..=250 => {
            if *i + 1 >= data.len() {
                return None;
            }
            let v = ((b as i32 - 247) * 256) + data[*i + 1] as i32 + 108;
            *i += 2;
            Some(v as f32)
        }
        251..=254 => {
            if *i + 1 >= data.len() {
                return None;
            }
            let v = -((b as i32 - 251) * 256) - data[*i + 1] as i32 - 108;
            *i += 2;
            Some(v as f32)
        }
        255 => {
            if *i + 4 >= data.len() {
                return None;
            }
            let raw = i32::from_be_bytes([data[*i + 1], data[*i + 2], data[*i + 3], data[*i + 4]]);
            *i += 5;
            Some(raw as f32 / 65536.0)
        }
        _ => None,
    }
}

fn read_offset(data: &[u8], off: usize, size: usize) -> Option<u32> {
    if off + size > data.len() {
        return None;
    }
    let mut v = 0u32;
    for b in &data[off..off + size] {
        v = (v << 8) | *b as u32;
    }
    Some(v)
}

fn read_u16(data: &[u8], off: usize) -> u16 {
    ((data[off] as u16) << 8) | data[off + 1] as u16
}

fn clamp_i16(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    fn draw(code: &[u8], local: &[&[u8]]) -> Vec<(i32, i32)> {
        // An INDEX with one-byte offsets.
        let mut index = alloc::vec![0, local.len() as u8, 1, 1];
        let mut end = 1;
        for body in local {
            end += body.len() as u8;
            index.push(end);
        }
        local.iter().for_each(|body| index.extend_from_slice(body));
        let empty = [0u8, 0];
        let mut glyph = Interpreter {
            global: parse_index(&empty, 0).unwrap(),
            local: parse_index(&index, 0),
            builder: Builder::new(),
            stack: Vec::new(),
            transient: [0.0; 32],
            stems: 0,
            width_seen: false,
            steps: 0,
        };
        glyph.run(code, 0).unwrap();
        glyph.builder.finish().unwrap().points.iter().map(|p| (p.x as i32, p.y as i32)).collect()
    }

    /// Operands between -107 and 107.
    fn n(value: i32) -> u8 {
        (value + 139) as u8
    }

    #[test]
    fn subroutines_share_operands_hints_and_the_pen() {
        // Width, a stem pair inside the subroutine, then a mask of one byte.
        let subr: &[u8] = &[1, n(10), n(5), 19, 0xFF, n(20), n(30), 21, 11];
        let code = [n(50), n(1), n(2), n(-107), 10, n(7), 6, n(9), 7, 14];
        assert_eq!(draw(&code, &[subr]), [(20, 30), (27, 30), (27, 39)]);
    }

    #[test]
    fn curves_leave_along_the_axis_their_operator_names() {
        let ends = |code: &[u8]| {
            let points = draw(code, &[]);
            (*points.last().unwrap(), points[1])
        };
        // hvcurveto starts to the right and ends upwards.
        let (end, first) = ends(&[n(0), n(0), 21, n(60), n(20), n(20), n(50), 31, 14]);
        assert_eq!(end, (80, 70));
        assert!(first.0 > first.1 * 3);
        let (end, first) = ends(&[n(0), n(0), 21, n(60), n(20), n(20), n(50), n(3), 30, 14]);
        assert_eq!(end, (70, 83));
        assert!(first.1 > first.0 * 3);
        // hflex returns to the height where it began.
        assert_eq!(ends(&[n(0), n(5), 21, n(10), n(10), n(8), n(10), n(10), n(10), n(10), 12, 34, 14]).0, (60, 5));
    }

    /// CFF_FONT=file.otf CFF_OUT=list cargo test … -- --ignored
    #[test]
    #[ignore]
    fn list_the_bounds_of_all_glyphs() {
        let font = std::fs::read(std::env::var("CFF_FONT").unwrap()).unwrap();
        let font = crate::ttf::TtfFont::parse(font).unwrap();
        let mut out = std::string::String::new();
        for glyph in 0..font.num_glyphs {
            let Some(outline) = font.glyph_outline(glyph) else { out.push_str("-\n"); continue };
            let mut area = 0i64;
            let mut start = 0;
            for &end in &outline.contour_ends {
                let points = &outline.points[start..=end as usize];
                for (index, a) in points.iter().enumerate() {
                    let b = &points[(index + 1) % points.len()];
                    area += a.x as i64 * b.y as i64 - b.x as i64 * a.y as i64;
                }
                start = end as usize + 1;
            }
            out += &std::format!("{} {} {} {} {}\n", outline.x_min, outline.y_min, outline.x_max, outline.y_max, area / 2);
        }
        std::fs::write(std::env::var("CFF_OUT").unwrap(), out).unwrap();
    }
}
