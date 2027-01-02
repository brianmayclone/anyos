//! Pages for printing: plain text and single pictures.
use crate::{Command, Path, Picture, Rect, Segment, Writer};
use alloc::{collections::BTreeMap, format, vec::Vec};

/// Paper around the content, in points.
pub const MARGIN: f64 = 54.;
/// More pages than anyone prints at once; larger jobs are refused.
pub const MOST_PAGES: usize = 500;
const LINE: f64 = 1.3;
const SMALL: f64 = 8.;

/// A letter one unit high, on a base line at 0.
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    pub advance: f64,
    pub path: Path,
    /// Shown instead of the outline, in this area.
    pub picture: Option<(Picture, Rect)>,
}

pub struct Sheet {
    /// Width and height in points, as the page is turned.
    pub size: (f64, f64),
    /// First and last page, counted from 1. Nothing means all.
    pub range: Option<(u32, u32)>,
}
impl Sheet {
    fn shows(&self, page: usize) -> bool {
        self.range.map_or(true, |(first, last)| (first as usize..=last as usize).contains(&page))
    }
}

/// The letters of a text, and whether the selector behind one asks for its emoji.
fn letters(text: &str) -> impl Iterator<Item = (usize, char, bool)> + '_ {
    text.char_indices().map(|(at, c)| (at, c, c > '\u{a0}' && text[at + c.len_utf8()..].starts_with('\u{fe0f}')))
}

struct Letters<F> {
    find: F,
    /// Width and the kept outline, if there is something to see.
    known: BTreeMap<(char, bool), (f64, Option<usize>)>,
    writer: Writer,
}
impl<F: FnMut(char, bool) -> Glyph> Letters<F> {
    fn letter(&mut self, c: char, emoji: bool) -> (f64, Option<usize>) {
        if let Some(known) = self.known.get(&(c, emoji)) {
            return *known;
        }
        let glyph = (self.find)(c, emoji);
        let shape = match &glyph.picture {
            Some((picture, area)) => Some(self.writer.stamp(picture, *area)),
            None => (!glyph.path.is_empty()).then(|| self.writer.shape(&glyph.path, false)),
        };
        self.known.insert((c, emoji), (glyph.advance, shape));
        (glyph.advance, shape)
    }
    fn width(&mut self, text: &str, size: f64) -> f64 {
        letters(text).map(|(_, c, emoji)| self.letter(c, emoji).0 * size).sum()
    }
    /// One line. A tab leads to the next multiple of `tab` columns.
    fn show(&mut self, text: &str, size: f64, tab: usize, mut x: f64, y: f64) {
        let (mut column, mut words) = (0, Vec::new());
        for (_, c, emoji) in letters(text) {
            let (c, cells) = if c == '\t' { (' ', tab.max(1) - column % tab.max(1)) } else { (c, 1) };
            let (advance, shape) = self.letter(c, emoji);
            if let Some(shape) = shape {
                self.writer.place(shape, [size, 0., 0., size, x, y]);
            }
            words.push((c, x));
            x += advance * size * cells as f64;
            column += cells;
        }
        self.writer.words(0, &words, x, y, size);
    }
}

/// Text with a fixed or proportional font, wrapped at the edge of the paper.
/// Each page has its title above and its number below. Nothing if the range
/// has no page or there are more than [`MOST_PAGES`]. `find` also learns whether
/// the text asks for the emoji of a sign that is usually text.
pub fn text_pages(title: &str, text: &str, size: f64, tab: usize, sheet: &Sheet, find: impl FnMut(char, bool) -> Glyph) -> Option<Vec<u8>> {
    let mut l = Letters { find, known: BTreeMap::new(), writer: Writer::new() };
    let (width, height) = sheet.size;
    let room = width - 2. * MARGIN;
    let rows = (((height - 2. * MARGIN) / (size * LINE)) as usize).max(1);

    // Pages of lines; each line is a range of `text`.
    let mut pages: Vec<Vec<(usize, usize)>> = Vec::from([Vec::new()]);
    let mut add = |from: usize, to: usize, fresh: bool| {
        if fresh || pages.last().is_some_and(|p| p.len() == rows) {
            pages.push(Vec::new());
        }
        pages.last_mut().unwrap().push((from, to));
    };
    let mut fresh = false;
    let mut start = 0;
    for line in text.split_inclusive(['\n', '\u{c}']) {
        let end = start + line.len();
        let body = line.trim_end_matches(['\n', '\r', '\u{c}']);
        let (mut from, mut x, mut column) = (start, 0., 0);
        // Where the line may end, and the width and columns up to there.
        let mut gap = None;
        for (at, c, emoji) in letters(body).map(|(i, c, emoji)| (start + i, c, emoji)) {
            let (cells, advance) = if c == '\t' {
                let cells = tab.max(1) - column % tab.max(1);
                (cells, l.letter(' ', false).0 * cells as f64 * size)
            } else {
                (1, l.letter(c, emoji).0 * size)
            };
            // Blanks may stick out, nobody sees them.
            if x + advance > room && at > from && !c.is_whitespace() {
                let (cut, before, columns) = gap.take().unwrap_or((at, x, column));
                add(from, cut, core::mem::take(&mut fresh));
                (from, x, column) = (cut, x - before, column - columns);
            }
            x += advance;
            column += cells;
            if c.is_whitespace() {
                gap = Some((at + c.len_utf8(), x, column));
            }
        }
        add(from, start + body.len(), core::mem::take(&mut fresh));
        fresh = line.ends_with('\u{c}');
        start = end;
    }

    let count = pages.len();
    let shown = (1..=count).filter(|n| sheet.shows(*n)).count();
    if shown == 0 || shown > MOST_PAGES {
        return None;
    }
    for (n, lines) in pages.iter().enumerate().filter(|(n, _)| sheet.shows(n + 1)) {
        l.writer.begin_page([0., 0., width, height]);
        l.writer.draw(&Command::FillColour([0.4; 3]));
        let mut head: &str = title;
        while l.width(head, SMALL) > room {
            head = &head[..head.char_indices().last().map_or(0, |(i, _)| i)];
        }
        l.show(head, SMALL, 1, MARGIN, height - MARGIN / 2. - SMALL / 2.);
        let foot = format!("{} / {count}", n + 1);
        let wide = l.width(&foot, SMALL);
        l.show(&foot, SMALL, 1, width - MARGIN - wide, MARGIN / 2. - SMALL / 2.);
        l.writer.draw(&Command::FillColour([0.; 3]));
        for (row, (from, to)) in lines.iter().enumerate() {
            let y = height - MARGIN - size - row as f64 * size * LINE;
            l.show(&text[*from..*to], size, tab, MARGIN, y);
        }
    }
    Some(l.writer.finish(title))
}

/// One picture in the middle of one page, as large as it fits, but not
/// enlarged beyond 96 pixels to the inch.
pub fn picture_page(title: &str, picture: Picture, original: (usize, usize), sheet: &Sheet) -> Option<Vec<u8>> {
    if !sheet.shows(1) || picture.width == 0 || picture.height == 0 || original.0 == 0 || original.1 == 0 {
        return None;
    }
    let (width, height) = sheet.size;
    let (w, h) = (original.0 as f64 * 0.75, original.1 as f64 * 0.75);
    let scale = ((width - 2. * MARGIN) / w).min((height - 2. * MARGIN) / h).min(1.);
    let (w, h) = (w * scale, h * scale);
    let mut writer = Writer::new();
    writer.begin_page([0., 0., width, height]);
    writer.draw(&Command::Transform([w, 0., 0., h, (width - w) / 2., (height - h) / 2.]));
    writer.draw(&Command::Picture(picture));
    Some(writer.finish(title))
}

/// Points of a TrueType outline as `x, y, flags`: bit 0 is a point on the curve,
/// bit 1 the last one of its contour. `scale` is the size of one unit.
pub fn truetype(points: &[[i16; 3]], scale: f64) -> Path {
    let mut path = Path::new();
    for contour in points.split_inclusive(|p| p[2] & 2 != 0) {
        let at = |i: usize| {
            let p = contour[i % contour.len()];
            ([p[0] as f64 * scale, p[1] as f64 * scale], p[2] & 1 != 0)
        };
        let middle = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        if contour.len() < 2 {
            continue;
        }
        // Begin on the curve; between two control points lies one of its points.
        let first = (0..contour.len()).find(|i| at(*i).1);
        let (begin, skip) = first.map_or((middle(at(0).0, at(1).0), 1), |i| (at(i).0, i + 1));
        let mut now = begin;
        path.push(Segment::Move(begin));
        let mut control: Option<[f64; 2]> = None;
        let curve = |now: &mut [f64; 2], c: [f64; 2], to: [f64; 2], path: &mut Path| {
            let near = |p: [f64; 2]| [p[0] + (c[0] - p[0]) * 2. / 3., p[1] + (c[1] - p[1]) * 2. / 3.];
            path.push(Segment::Curve([near(*now), near(to), to]));
            *now = to;
        };
        for i in 0..contour.len() - first.is_some() as usize {
            let (p, on) = at(skip + i);
            match (control, on) {
                (None, true) => {
                    path.push(Segment::Line(p));
                    now = p;
                }
                (None, false) => control = Some(p),
                (Some(c), true) => {
                    curve(&mut now, c, p, &mut path);
                    control = None;
                }
                (Some(c), false) => {
                    curve(&mut now, c, middle(c, p), &mut path);
                    control = Some(p);
                }
            }
        }
        if let Some(c) = control {
            curve(&mut now, c, begin, &mut path);
        }
        path.push(Segment::Close);
    }
    path
}
