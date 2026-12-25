//! Weights and widths of variable fonts: `fvar`, `avar` and `gvar`,
//! https://learn.microsoft.com/typography/opentype/spec/otvaroverview
use alloc::{vec, vec::Vec};
use core::cell::Cell;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    u16_at(data, at).map(|value| value as i16)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// A position on an axis, from -1 to 1.
fn normal_at(data: &[u8], at: usize) -> Option<f32> {
    i16_at(data, at).map(|value| value as f32 / 16384.0)
}

/// Offset and length of a table.
pub(crate) fn table(data: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    (0..u16_at(data, 4)? as usize).map(|i| 12 + i * 16).find(|&at| data.get(at..at + 4) == Some(tag))
        .and_then(|at| Some((u32_at(data, at + 8)? as usize, u32_at(data, at + 12)? as usize)))
}

/// One cut of a variable font.
pub(crate) struct Variation {
    /// Where this cut is on each axis.
    place: Vec<f32>,
    gvar: usize,
    /// Widths of the glyphs, `UNKNOWN` until somebody asks.
    advances: Vec<Cell<u16>>,
}

const UNKNOWN: u16 = u16::MAX;

/// Changes of the points of a glyph, and of its two ends on the line.
pub(crate) struct Moves {
    pub points: Vec<(f32, f32)>,
}

impl Variation {
    /// The cut with this weight and width (in percent), as near as the font
    /// has it. None if it has neither of these axes.
    pub(crate) fn cut(data: &[u8], glyphs: u16, weight: u16, width: u16) -> Option<Self> {
        let fvar = table(data, b"fvar")?.0;
        let gvar = table(data, b"gvar")?.0;
        let axes = fvar + u16_at(data, fvar + 4)? as usize;
        let (count, size) = (u16_at(data, fvar + 8)? as usize, u16_at(data, fvar + 10)? as usize);
        if u16_at(data, gvar + 4)? as usize != count {
            return None;
        }
        let mut place = vec![0.0; count];
        let mut found = false;
        for (axis, place) in place.iter_mut().enumerate() {
            let at = axes + axis * size;
            let value = match data.get(at..at + 4)? {
                b"wght" => weight,
                b"wdth" => width,
                _ => continue,
            };
            let bound = |at| u32_at(data, at).map(|value| value as i32 as f32 / 65536.0);
            let (low, usual, high) = (bound(at + 4)?, bound(at + 8)?, bound(at + 12)?);
            if !(low <= usual && usual <= high) {
                return None;
            }
            let value = (value as f32).clamp(low, high);
            *place = if value < usual {
                (value - usual) / (usual - low)
            } else if value > usual {
                (value - usual) / (high - usual)
            } else {
                0.0
            };
            found = true;
        }
        if !found {
            return None;
        }
        bend(data, &mut place);
        Some(Self { place, gvar, advances: vec![Cell::new(UNKNOWN); glyphs as usize] })
    }

    /// The width of a glyph, `usual` in the default cut.
    pub(crate) fn advance(&self, data: &[u8], glyph: u16, usual: u16, points: impl FnOnce() -> usize) -> u16 {
        let Some(known) = self.advances.get(glyph as usize) else { return usual };
        if known.get() == UNKNOWN {
            let count = points();
            let change = self.moves(data, glyph, count, None)
                .map_or(0.0, |moves| moves.points[count + 1].0 - moves.points[count].0);
            known.set(rounded(usual as f32 + change).clamp(0, UNKNOWN as i32 - 1) as u16);
        }
        known.get()
    }

    /// How the `count` points of a glyph move. `outline` has the points and the
    /// ends of the contours, for points that the font leaves out.
    pub(crate) fn moves(&self, data: &[u8], glyph: u16, count: usize, outline: Option<(&[(i16, i16)], &[u16])>) -> Option<Moves> {
        let gvar = self.gvar;
        let axes = self.place.len();
        if glyph >= u16_at(data, gvar + 12)? {
            return None;
        }
        let (shared_count, shared) = (u16_at(data, gvar + 6)? as usize, gvar + u32_at(data, gvar + 8)? as usize);
        let long = u16_at(data, gvar + 14)? & 1 != 0;
        let offset = |index: usize| if long {
            u32_at(data, gvar + 20 + index * 4).map(|value| value as usize)
        } else {
            u16_at(data, gvar + 20 + index * 2).map(|value| value as usize * 2)
        };
        let start = gvar + u32_at(data, gvar + 16)? as usize;
        let (from, to) = (start + offset(glyph as usize)?, start + offset(glyph as usize + 1)?);
        let data_of_glyph = data.get(from..to)?;
        if data_of_glyph.is_empty() {
            return None;
        }
        let all = count + 4;
        let mut sum = vec![(0.0f32, 0.0f32); all];
        let tuples = u16_at(data_of_glyph, 0)?;
        let mut body = Packed { data: data_of_glyph, at: u16_at(data_of_glyph, 2)? as usize };
        let common = if tuples & 0x8000 != 0 { body.points()? } else { None };
        let mut header = 4;
        let mut next = body.at;
        for _ in 0..tuples & 0x0FFF {
            let size = u16_at(data_of_glyph, header)? as usize;
            let index = u16_at(data_of_glyph, header + 2)?;
            header += 4;
            let here = next;
            next += size;
            let peak = |axis: usize| if index & 0x8000 != 0 {
                normal_at(data_of_glyph, header + axis * 2)
            } else {
                normal_at(data, shared + ((index & 0x0FFF) as usize * axes + axis) * 2)
            };
            if index & 0x8000 == 0 && (index & 0x0FFF) as usize >= shared_count {
                return None;
            }
            let bounds = header + if index & 0x8000 != 0 { axes * 2 } else { 0 };
            let between = index & 0x4000 != 0;
            let mut share = 1.0;
            for (axis, &place) in self.place.iter().enumerate() {
                let peak = peak(axis)?;
                let (low, high) = if between {
                    (normal_at(data_of_glyph, bounds + axis * 2)?, normal_at(data_of_glyph, bounds + (axes + axis) * 2)?)
                } else {
                    (peak.min(0.0), peak.max(0.0))
                };
                share *= part(place, low, peak, high);
            }
            header = bounds + if between { axes * 4 } else { 0 };
            if share == 0.0 {
                continue;
            }
            let mut body = Packed { data: data_of_glyph, at: here };
            let own = if index & 0x2000 != 0 { Some(body.points()?) } else { None };
            let Some(points) = own.as_ref().unwrap_or(&common) else {
                let x = body.deltas(all)?;
                let y = body.deltas(all)?;
                for (sum, (x, y)) in sum.iter_mut().zip(x.iter().zip(&y)) {
                    *sum = (sum.0 + *x as f32 * share, sum.1 + *y as f32 * share);
                }
                continue;
            };
            let x = body.deltas(points.len())?;
            let y = body.deltas(points.len())?;
            let mut moved = vec![None; all];
            for (&point, (&x, &y)) in points.iter().zip(x.iter().zip(&y)) {
                if let Some(slot) = moved.get_mut(point as usize) {
                    *slot = Some((x as f32, y as f32));
                }
            }
            if let Some((places, ends)) = outline {
                fill_gaps(&mut moved, places, ends);
            }
            for (sum, moved) in sum.iter_mut().zip(moved) {
                let (x, y) = moved.unwrap_or_default();
                *sum = (sum.0 + x * share, sum.1 + y * share);
            }
        }
        Some(Moves { points: sum })
    }
}

/// `avar` moves places between the ends of an axis.
fn bend(data: &[u8], places: &mut [f32]) {
    let mut walk = || {
        let mut at = table(data, b"avar")?.0;
        if u16_at(data, at)? != 1 {
            return None;
        }
        at += 8;
        for place in places.iter_mut() {
            let count = u16_at(data, at)? as usize;
            at += 2;
            let mut last: Option<(f32, f32)> = None;
            let was = *place;
            for pair in 0..count {
                let (from, to) = (normal_at(data, at + pair * 4)?, normal_at(data, at + pair * 4 + 2)?);
                if from >= was {
                    *place = match last {
                        Some((low, low_to)) if from > low => low_to + (to - low_to) * (was - low) / (from - low),
                        _ => to,
                    };
                    break;
                }
                last = Some((from, to));
            }
            at += count * 4;
        }
        Some(())
    };
    walk();
}

/// How much a change counts at a place, by its region on one axis.
fn part(place: f32, low: f32, peak: f32, high: f32) -> f32 {
    if peak == 0.0 || place == peak || low > peak || peak > high || low < 0.0 && high > 0.0 {
        1.0
    } else if place <= low || place >= high {
        0.0
    } else if place < peak {
        (place - low) / (peak - low)
    } else {
        (high - place) / (high - peak)
    }
}

/// Points without a change of their own follow their neighbours in the contour.
fn fill_gaps(moved: &mut [Option<(f32, f32)>], places: &[(i16, i16)], ends: &[u16]) {
    let mut start = 0;
    for &end in ends {
        let end = (end as usize + 1).min(places.len());
        let known: Vec<usize> = (start..end).filter(|&at| moved[at].is_some()).collect();
        for (index, &left) in known.iter().enumerate() {
            let right = known[(index + 1) % known.len()];
            let (Some(a), Some(b)) = (moved[left], moved[right]) else { continue };
            let mut at = if left + 1 == end { start } else { left + 1 };
            while at != right && moved[at].is_none() {
                let (p, l, r) = (places[at], places[left], places[right]);
                moved[at] = Some((follow(p.0, l.0, r.0, a.0, b.0), follow(p.1, l.1, r.1, a.1, b.1)));
                at = if at + 1 == end { start } else { at + 1 };
            }
        }
        start = end;
    }
}

fn follow(place: i16, left: i16, right: i16, left_move: f32, right_move: f32) -> f32 {
    if left == right {
        return if left_move == right_move { left_move } else { 0.0 };
    }
    let (low, high) = if left < right { ((left, left_move), (right, right_move)) } else { ((right, right_move), (left, left_move)) };
    if place <= low.0 {
        low.1
    } else if place >= high.0 {
        high.1
    } else {
        low.1 + (high.1 - low.1) * (place as f32 - low.0 as f32) / (high.0 as f32 - low.0 as f32)
    }
}

/// Run-length coded numbers.
struct Packed<'a> {
    data: &'a [u8],
    at: usize,
}

impl Packed<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn word(&mut self) -> Option<i16> {
        let word = i16_at(self.data, self.at)?;
        self.at += 2;
        Some(word)
    }

    /// Numbers of points. `None` inside stands for all of them.
    fn points(&mut self) -> Option<Option<Vec<u16>>> {
        let mut count = self.byte()? as usize;
        if count == 0 {
            return Some(None);
        }
        if count & 0x80 != 0 {
            count = (count & 0x7F) << 8 | self.byte()? as usize;
        }
        let mut points = Vec::with_capacity(count);
        let mut last = 0u16;
        while points.len() < count {
            let control = self.byte()?;
            for _ in 0..(control & 0x7F) + 1 {
                let step = if control & 0x80 != 0 { self.word()? as u16 } else { self.byte()? as u16 };
                last = last.wrapping_add(step);
                if points.len() < count {
                    points.push(last);
                }
            }
        }
        Some(Some(points))
    }

    fn deltas(&mut self, count: usize) -> Option<Vec<i16>> {
        let mut deltas = Vec::with_capacity(count);
        while deltas.len() < count {
            let control = self.byte()?;
            for _ in 0..(control & 0x3F) + 1 {
                let delta = match control & 0xC0 {
                    0 => self.byte()? as i8 as i16,
                    0x40 => self.word()?,
                    _ => 0,
                };
                if deltas.len() < count {
                    deltas.push(delta);
                }
            }
        }
        Some(deltas)
    }
}

/// To the nearest whole number.
pub(crate) fn rounded(value: f32) -> i32 {
    if value < 0.0 { (value - 0.5) as i32 } else { (value + 0.5) as i32 }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::ttf::TtfFont;

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| (*value as i16).to_be_bytes()).collect()
    }

    /// Glyph 1 is a square from 0 to 100, 200 wide, and glyph 2 shows it at
    /// 10, 0. The bold end moves the right corners by 40 and the width by 60.
    fn font(avar: bool) -> Vec<u8> {
        let square = [words(&[1, 0, 0, 100, 100, 3, 0]), vec![1; 4], words(&[0, 100, 0, -100, 0, 0, 100, 0])].concat();
        let shifted = words(&[-1, 10, 0, 110, 100, 0x0003, 1, 10, 0]);
        let ends = [0, square.len(), square.len() + shifted.len()];
        // Points 0 and 2 have changes, 1 and 3 follow; then the end of the line.
        let body = |points: &[u8], x: &[u8], y: &[u8]| [points, x, y].concat();
        let square_moves = body(&[3, 2, 0, 2, 3], &[2, 0, 40, 60], &[0x82]);
        let shifted_moves = body(&[1, 0, 2], &[0, 60], &[0x80]);
        let glyph = |moves: Vec<u8>| {
            let mut all = [words(&[1, 8, moves.len() as i32, 0x2000]), moves].concat();
            all.resize(all.len().next_multiple_of(2), 0);
            all
        };
        let (a, b) = (glyph(square_moves), glyph(shifted_moves));
        let gvar = [
            words(&[1, 0, 1, 1, 0, 28, 3, 0, 0, 32]),
            words(&[0, 0, a.len() as i32 / 2, (a.len() + b.len()) as i32 / 2]),
            words(&[0x4000, 0]),
            a, b,
        ].concat();


        let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"head", {
                let mut head = vec![0; 54];
                head[12..16].copy_from_slice(&0x5F0F3CF5u32.to_be_bytes());
                head[18..20].copy_from_slice(&1000u16.to_be_bytes());
                head[51] = 0;
                head
            }),
            (b"maxp", words(&[1, 0, 3])),
            (b"cmap", [words(&[0, 1, 3, 1, 0, 12]), words(&[4, 32, 0, 4, 4, 1, 0, 66, -1, 0, 65, -1, -64, 1, 0, 0])].concat()),
            (b"hhea", { let mut hhea = vec![0; 36]; hhea[35] = 3; hhea }),
            (b"hmtx", words(&[500, 0, 200, 0, 220, 10])),
            (b"loca", words(&[0, 0, ends[1] as i32 / 2, ends[2] as i32 / 2])),
            (b"glyf", [square, shifted].concat()),
            (b"fvar", [words(&[1, 0, 16, 2, 1, 20, 0, 0]), b"wght".to_vec(), words(&[100, 0, 400, 0, 900, 0, 0, 0])].concat()),
            (b"gvar", gvar),
        ];
        if avar {
            tables.push((b"avar", words(&[1, 0, 0, 1, 4, -0x4000, -0x4000, 0, 0, 0x2000, 0x1000, 0x4000, 0x4000])));
        }
        let mut data = [vec![0, 1, 0, 0], words(&[tables.len() as i32, 0, 0, 0])].concat();
        let mut at = 12 + tables.len() * 16;
        for (tag, table) in &tables {
            data.extend_from_slice(*tag);
            data.extend([0; 4]);
            data.extend((at as u32).to_be_bytes());
            data.extend((table.len() as u32).to_be_bytes());
            at += table.len();
        }
        tables.into_iter().for_each(|(_, table)| data.extend(table));
        data
    }

    fn cut(font: &mut TtfFont, weight: u16, glyph: u16) -> (Vec<(i16, i16)>, u16, i16) {
        let cut = font.with_cut(weight, 100).expect("a cut");
        let outline = cut.glyph_outline(glyph).expect("an outline");
        (outline.points.iter().map(|p| (p.x, p.y)).collect(), cut.advance_width(glyph), outline.x_max)
    }

    #[test]
    fn a_weight_moves_points_and_width() {
        let mut face = TtfFont::parse(font(false)).expect("a font");
        assert_eq!(cut(&mut face, 400, 1), (vec![(0, 0), (100, 0), (100, 100), (0, 100)], 200, 100));
        assert_eq!(cut(&mut face, 900, 1).1, 260);
        assert_eq!(cut(&mut face, 900, 1).0, [(0, 0), (140, 0), (140, 100), (0, 100)]);
        assert_eq!(cut(&mut face, 650, 1), (vec![(0, 0), (120, 0), (120, 100), (0, 100)], 230, 120));
        // Heavier than the font has, and lighter where nothing changes.
        assert_eq!(cut(&mut face, 1000, 1).1, 260);
        assert_eq!(cut(&mut face, 100, 1).1, 200);
    }

    #[test]
    fn glyphs_made_of_others_move_too() {
        let mut face = TtfFont::parse(font(false)).expect("a font");
        assert_eq!(cut(&mut face, 900, 2), (vec![(10, 0), (150, 0), (150, 100), (10, 100)], 280, 150));
    }

    #[test]
    fn a_map_bends_the_axis() {
        let mut face = TtfFont::parse(font(true)).expect("a font");
        assert_eq!(cut(&mut face, 650, 1).1, 215);
    }

    #[test]
    fn broken_tables_are_harmless() {
        let whole = font(true);
        for at in 172..whole.len() {
            let mut data = whole.clone();
            data[at] ^= 0xFF;
            data.truncate(whole.len() - at % 7);
            let Some(mut face) = TtfFont::parse(data) else { continue };
            if let Some(cut) = face.with_cut(700, 100) {
                for glyph in 0..3 {
                    cut.advance_width(glyph);
                    cut.glyph_outline(glyph);
                }
            }
        }
    }
}
