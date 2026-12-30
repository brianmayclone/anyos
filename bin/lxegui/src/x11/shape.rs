//! SHAPE 1.1: windows that are not rectangular, and windows that let the
//! pointer through. Qt asks for both while something is dragged.
use super::super::protocol::{coord, error, id, put16, put32, reply, word};
use super::{Drawables, Rect, Surface};
use alloc::{collections::{BTreeMap, BTreeSet}, vec, vec::Vec};

pub(crate) const NAME: &[u8] = b"SHAPE";
pub(crate) const OPCODE: u8 = 164;
pub(crate) const EVENT: u8 = 97;
/// A shape made of more rectangles is refused with BadAlloc.
const LIMIT: usize = 4096;
const TOO_MANY: (u8, u32) = (11, 0);
const ROOT: u32 = 1;
const BOUNDING: u8 = 0;
const INPUT: u8 = 2;

type Region = Vec<Rect>;
/// What is cut out of a window: bounding, clip and input. None is unlimited.
type Kinds = [Option<Region>; 3];

#[derive(Default)]
pub(crate) struct Shapes {
    windows: BTreeMap<u32, Kinds>,
    selected: BTreeSet<u32>,
    /// Top-level windows without a frame of the desktop. The desktop shows
    /// through where such a window is cut out.
    pub frameless: BTreeSet<u32>,
}

/// The common part. Like every operation here None if it needs too many
/// rectangles, so that nobody goes on with half a region.
fn intersect(a: &[Rect], b: &[Rect]) -> Option<Region> {
    let mut all = Region::new();
    for &r in a {
        all.extend(b.iter().filter_map(|&s| r.intersect(s)).take(LIMIT + 1 - all.len()));
        if all.len() > LIMIT {
            return None;
        }
    }
    Some(all)
}

/// `a` without `b`. The result has no overlaps if `a` has none.
fn subtract(a: &[Rect], b: &[Rect]) -> Option<Region> {
    let mut rest = a.to_vec();
    for &cut in b {
        let mut next = Vec::with_capacity(rest.len());
        for r in rest {
            let Some(hole) = r.intersect(cut) else {
                next.push(r);
                continue;
            };
            let parts = [
                Rect { bottom: hole.y, ..r },
                Rect { y: hole.y, bottom: hole.bottom, right: hole.x, ..r },
                Rect { y: hole.y, bottom: hole.bottom, x: hole.right, ..r },
                Rect { y: hole.bottom, ..r },
            ];
            next.extend(parts.into_iter().filter(|p| p.x < p.right && p.y < p.bottom));
        }
        rest = next;
        if rest.len() > LIMIT {
            return None;
        }
    }
    Some(rest)
}

fn union(a: &[Rect], b: &[Rect]) -> Option<Region> {
    let mut all = a.to_vec();
    all.extend(subtract(b, a)?);
    (all.len() <= LIMIT).then_some(all)
}

/// Rectangles of a request, which may overlap.
fn rectangles(bytes: &[u8]) -> Option<Region> {
    let mut all = Region::new();
    for b in bytes.chunks_exact(8) {
        let r = Rect::new(coord(b, 0), coord(b, 2), word(b, 4), word(b, 6));
        if r.x < r.right && r.y < r.bottom {
            all = union(&all, &[r])?;
        }
    }
    Some(all)
}

/// The set pixels of a bitmap. Equal neighbouring rows become one rectangle.
fn bitmap(s: &Surface) -> Option<Region> {
    let mut all = Region::new();
    let mut above = 0..0;
    for (y, row) in s.pixels.chunks_exact((s.w as usize).max(1)).enumerate() {
        let (y, start) = (y as i32, all.len());
        let mut x = 0;
        while x < row.len() {
            let len = row[x..].iter().take_while(|&&p| p & 1 != 0).count();
            if len != 0 {
                all.push(Rect { x: x as i32, y, right: (x + len) as i32, bottom: y + 1 });
            }
            x += len.max(1);
        }
        let same = above.len() == all.len() - start && !above.is_empty()
            && all[above.clone()].iter().zip(&all[start..]).all(|(a, b)| (a.x, a.right) == (b.x, b.right));
        if same {
            all.truncate(start);
            all[above.clone()].iter_mut().for_each(|r| r.bottom = y + 1);
        } else {
            above = start..all.len();
        }
        if all.len() > LIMIT {
            return None;
        }
    }
    Some(all)
}

fn moved(mut region: Region, (x, y): (i32, i32)) -> Region {
    for r in &mut region {
        *r = Rect { x: r.x + x, y: r.y + y, right: r.right + x, bottom: r.bottom + y };
    }
    region
}

fn extents(region: &[Rect]) -> Rect {
    region.iter().copied().reduce(|a, b| Rect {
        x: a.x.min(b.x), y: a.y.min(b.y), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom),
    }).unwrap_or(Rect { x: 0, y: 0, right: 0, bottom: 0 })
}

fn put(out: &mut [u8], at: usize, r: Rect) {
    for (n, v) in [r.x, r.y, r.right - r.x, r.bottom - r.y].into_iter().enumerate() {
        put16(out, at + 2 * n, v as u16);
    }
}

impl Shapes {
    pub fn is_cut(&self, window: u32) -> bool {
        self.windows.get(&window).is_some_and(|k| k[0].is_some() || k[1].is_some())
    }

    pub fn forget(&mut self, window: u32) {
        self.windows.remove(&window);
        self.selected.remove(&window);
        self.frameless.remove(&window);
    }

    /// Whether the pointer meets the window at this place inside of it.
    pub fn hit(&self, window: u32, x: i32, y: i32) -> bool {
        let Some(kinds) = self.windows.get(&window) else { return true };
        [BOUNDING, INPUT].into_iter().filter_map(|k| kinds[k as usize].as_ref())
            .all(|region| region.iter().any(|r| x >= r.x && y >= r.y && x < r.right && y < r.bottom))
    }

    /// The part of `clip` that a window at `origin` covers. What would need too
    /// many rectangles stays uncut.
    fn visible(&self, window: u32, origin: (i32, i32), clip: Region) -> Region {
        let kinds = self.windows.get(&window).into_iter().flat_map(|kinds| kinds[..2].iter().flatten());
        kinds.fold(clip, |clip, region| intersect(&clip, &moved(region.clone(), origin)).unwrap_or(clip))
    }
}

impl Drawables {
    /// Whether a window below or at `top` is not a full rectangle.
    pub(super) fn has_cut(&self, top: u32) -> bool {
        self.shapes.windows.keys().any(|&w| {
            let inside = w == top || self.surfaces.get(&w).is_some_and(|s| s.parent != ROOT);
            inside && self.shapes.is_cut(w)
        })
    }

    /// The same picture as `compose`, with everything cut out of it.
    pub(super) fn compose_cut<'a>(&self, top: u32, buffer: &'a mut Vec<u32>) -> Option<&'a [u32]> {
        let s = self.surfaces.get(&top)?;
        let all = vec![Rect::new(0, 0, s.w, s.h)];
        // A window with a frame of the desktop always fills it.
        let clip = if self.shapes.frameless.contains(&top) { self.shapes.visible(top, (0, 0), all) } else { all };
        buffer.clear();
        buffer.resize(s.pixels.len(), 0);
        let mut stack = vec![(top, 0, 0, clip)];
        while let Some((id, x, y, clip)) = stack.pop() {
            let w = self.surfaces.get(&id)?;
            for r in &clip {
                let count = (r.right - r.x) as usize;
                for row in r.y..r.bottom {
                    let to = row as usize * s.w as usize + r.x as usize;
                    let from = (row - y) as usize * w.w as usize + (r.x - x) as usize;
                    buffer[to..to + count].copy_from_slice(&w.pixels[from..from + count]);
                }
            }
            for &child in w.children.iter().rev() {
                let Some(c) = self.surfaces.get(&child).filter(|c| c.mapped) else { continue };
                let at = (x + c.x, y + c.y);
                let Some(clip) = intersect(&clip, &[Rect::new(at.0, at.1, c.w, c.h)]) else { continue };
                let clip = self.shapes.visible(child, at, clip);
                if !clip.is_empty() {
                    stack.push((child, at.0, at.1, clip));
                }
            }
        }
        Some(buffer)
    }

    fn is_window(&self, xid: u32) -> bool {
        xid == ROOT || self.surfaces.get(&xid).is_some_and(|s| s.parent != 0)
    }

    fn whole(&self, window: u32) -> Rect {
        self.surfaces.get(&window).map_or(Rect::new(0, 0, 0, 0), |s| Rect::new(0, 0, s.w, s.h))
    }

    /// The region of a window. Without one it is the whole window.
    fn region(&self, window: u32, kind: u8) -> Region {
        let own = self.shapes.windows.get(&window).and_then(|k| k[kind as usize].clone());
        own.unwrap_or_else(|| vec![self.whole(window)])
    }

    /// Changes a region and returns the event about it, if one is wanted.
    fn combine(&mut self, seq: u16, time: u32, window: u32, kind: u8, op: u8, source: Option<Region>)
        -> core::result::Result<Vec<u8>, (u8, u32)>
    {
        let old = self.shapes.windows.get(&window).and_then(|k| k[kind as usize].clone());
        if op > 4 {
            return Err((2, op.into()));
        }
        let new = match (op, source, old) {
            (0, source, _) => source,
            // Nothing can be added to a window without a limit.
            (_, None, old) | (1, _, old @ None) => old,
            (1, Some(s), Some(d)) => Some(union(&d, &s).ok_or(TOO_MANY)?),
            (2, Some(s), None) => Some(s),
            (2, Some(s), Some(d)) => Some(intersect(&d, &s).ok_or(TOO_MANY)?),
            (3, Some(s), None) => Some(subtract(&[self.whole(window)], &s).ok_or(TOO_MANY)?),
            (3, Some(s), Some(d)) => Some(subtract(&d, &s).ok_or(TOO_MANY)?),
            (_, Some(_), None) => Some(Region::new()),
            (_, Some(s), Some(d)) => Some(subtract(&s, &d).ok_or(TOO_MANY)?),
        };
        let shaped = new.is_some();
        if window != ROOT {
            self.shapes.windows.entry(window).or_default()[kind as usize] = new;
        }
        if !self.shapes.selected.contains(&window) {
            return Ok(Vec::new());
        }
        let mut event = vec![0; 32];
        event[..2].copy_from_slice(&[EVENT, kind]);
        put16(&mut event, 2, seq);
        put32(&mut event, 4, window);
        put(&mut event, 8, extents(&self.region(window, kind)));
        put32(&mut event, 16, time);
        event[20] = shaped as u8;
        Ok(event)
    }

    /// XFixesSetWindowShapeRegion. `region` is None for the whole window.
    pub fn shape_from_region(&mut self, seq: u16, time: u32, b: &[u8], region: Option<&[u8]>) -> Vec<u8> {
        let result = match (id(b, 4), b[8]) {
            (window, _) if !self.is_window(window) => Err((3, window)),
            (_, kind) if kind > INPUT => Err((2, kind.into())),
            (window, kind) => {
                let source = region.map(|r| rectangles(r).ok_or(TOO_MANY)).transpose();
                source.and_then(|source| {
                    let source = source.map(|r| moved(r, (coord(b, 12), coord(b, 14))));
                    self.combine(seq, time, window, kind, 0, source)
                })
            }
        };
        result.unwrap_or_else(|(code, value)| refusal(seq, code, b, value))
    }

    pub fn shape_request(&mut self, seq: u16, time: u32, b: &[u8]) -> Vec<u8> {
        self.shape_answer(seq, time, b).unwrap_or_else(|(code, value)| refusal(seq, code, b, value))
    }

    fn shape_answer(&mut self, seq: u16, time: u32, b: &[u8]) -> core::result::Result<Vec<u8>, (u8, u32)> {
        let fits = match b[1] {
            0 => b.len() == 4,
            1 => b.len() >= 16 && b.len() % 8 == 0,
            2 | 3 => b.len() == 20,
            4 => b.len() == 16,
            5 | 7 => b.len() == 8,
            6 | 8 => b.len() == 12,
            _ => return Err((1, 0)),
        };
        if !fits {
            return Err((16, 0));
        }
        if b[1] == 0 {
            let mut out = reply(seq, 0);
            put16(&mut out, 8, 1);
            put16(&mut out, 10, 1);
            return Ok(out);
        }
        let window = id(b, if b[1] <= 4 { 8 } else { 4 });
        if !self.is_window(window) {
            return Err((3, window));
        }
        let kind = |n: u8| if n <= INPUT { Ok(n) } else { Err((2, n.into())) };
        let by = |at: usize| (coord(b, at), coord(b, at + 2));
        match b[1] {
            1 => {
                let source = moved(rectangles(&b[16..]).ok_or(TOO_MANY)?, by(12));
                self.combine(seq, time, window, kind(b[5])?, b[4], Some(source))
            }
            2 => {
                let source = match id(b, 16) {
                    0 => None,
                    xid => {
                        let s = self.surfaces.get(&xid).filter(|s| s.parent == 0).ok_or((4, xid))?;
                        if s.depth != 1 {
                            return Err((8, xid));
                        }
                        Some(moved(bitmap(s).ok_or(TOO_MANY)?, by(12)))
                    }
                };
                self.combine(seq, time, window, kind(b[5])?, b[4], source)
            }
            3 => {
                let from = id(b, 16);
                if !self.is_window(from) {
                    return Err((3, from));
                }
                let source = moved(self.region(from, kind(b[6])?), by(12));
                self.combine(seq, time, window, kind(b[5])?, b[4], Some(source))
            }
            4 => {
                let kind = kind(b[4])?;
                match self.shapes.windows.get(&window).and_then(|k| k[kind as usize].clone()) {
                    Some(old) => self.combine(seq, time, window, kind, 0, Some(moved(old, by(12)))),
                    None => Ok(Vec::new()),
                }
            }
            5 => {
                let mut out = reply(seq, 0);
                for n in 0..2 {
                    let own = self.shapes.windows.get(&window).is_some_and(|k| k[n].is_some());
                    out[8 + n] = own as u8;
                    put(&mut out, 12 + 8 * n, extents(&self.region(window, n as u8)));
                }
                Ok(out)
            }
            6 => {
                match b[8] {
                    0 => { self.shapes.selected.remove(&window); }
                    1 => { self.shapes.selected.insert(window); }
                    n => return Err((2, n.into())),
                }
                Ok(Vec::new())
            }
            7 => {
                let mut out = reply(seq, 0);
                out[1] = self.shapes.selected.contains(&window) as u8;
                Ok(out)
            }
            _ => {
                let region = self.region(window, kind(b[8])?);
                let mut out = reply(seq, 8 * region.len());
                put32(&mut out, 8, region.len() as u32);
                for (n, &r) in region.iter().enumerate() {
                    put(&mut out, 32 + 8 * n, r);
                }
                Ok(out)
            }
        }
    }
}

fn refusal(seq: u16, code: u8, b: &[u8], value: u32) -> Vec<u8> {
    let mut out = error(seq, code, b[0], value);
    put16(&mut out, 8, b[1].into());
    out.to_vec()
}
