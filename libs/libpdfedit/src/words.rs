//! Selecting, copying and finding the text of a page.
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use libpdf::{root, Letter};

/// Bottom left, bottom right, top right and top left of a piece of a line.
pub type Quad = [[f64; 2]; 4];

fn plus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
pub(crate) fn minus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn length(a: [f64; 2]) -> f64 {
    root(dot(a, a))
}

/// What lies between two letters that follow each other.
#[derive(PartialEq)]
pub(crate) enum Gap {
    None,
    Space,
    Line,
}
pub(crate) fn gap(a: &Letter, b: &Letter) -> Gap {
    let height = length(minus(a.up, a.down)).max(1e-6);
    let along = if length(a.along) > 1e-6 { a.along } else { b.along };
    let unit = length(along).max(1e-6);
    let along = [along[0] / unit, along[1] / unit];
    let way = minus(b.at, plus(a.at, a.along));
    let (ahead, aside) = (dot(way, along), dot(way, [-along[1], along[0]]));
    if aside.abs() > height * 0.5 || ahead < -height * 1.5 {
        Gap::Line
    } else if ahead > height * 0.15 && !a.text.ends_with(' ') && !b.text.starts_with(' ') {
        Gap::Space
    } else {
        Gap::None
    }
}

/// The place between letters that is closest to a point, from 0 to their count.
pub fn nearest(letters: &[Letter], point: [f64; 2]) -> usize {
    let mut best = (f64::MAX, 0);
    for (i, l) in letters.iter().enumerate() {
        let wide = dot(l.along, l.along).max(1e-9);
        let from = minus(point, l.at);
        let part = dot(from, l.along) / wide;
        let up = minus(l.up, l.down);
        let high = dot(minus(from, l.down), up) / dot(up, up).max(1e-9);
        // Lines count more than columns, so that the end of a line is easy to reach.
        let aside = (part - part.clamp(0., 1.)).abs() * root(wide);
        let above = (high - high.clamp(0., 1.)).abs() * length(up);
        let far = aside + above * 4.;
        if far < best.0 {
            best = (far, i + (part > 0.5) as usize);
        }
    }
    best.1
}
/// Whether a point lies on a letter.
pub fn on_text(letters: &[Letter], point: [f64; 2]) -> bool {
    letters.iter().any(|l| {
        let (from, up) = (minus(point, l.at), minus(l.up, l.down));
        let part = dot(from, l.along) / dot(l.along, l.along).max(1e-9);
        let high = dot(minus(from, l.down), up) / dot(up, up).max(1e-9);
        (-0.2..=1.2).contains(&part) && (-0.1..=1.1).contains(&high)
    })
}

/// One area for each line of the range.
pub fn quads(letters: &[Letter], range: Range<usize>) -> Vec<Quad> {
    let mut out = Vec::new();
    let Some(all) = letters.get(range) else { return out };
    let mut start = 0;
    for i in 1..=all.len() {
        if i < all.len() && gap(&all[i - 1], &all[i]) != Gap::Line {
            continue;
        }
        let line = &all[start..i];
        start = i;
        let (a, b) = (&line[0], &line[line.len() - 1]);
        let high = |v: [f64; 2]| dot(v, v);
        let up = line.iter().map(|l| l.up).fold([0.; 2], |m, v| if high(v) > high(m) { v } else { m });
        let down = line.iter().map(|l| l.down).fold([0.; 2], |m, v| if high(v) > high(m) { v } else { m });
        let end = plus(b.at, b.along);
        out.push([plus(a.at, down), plus(end, down), plus(end, up), plus(a.at, up)]);
    }
    out
}

/// The characters with spaces and line ends that the file only draws.
pub fn text(letters: &[Letter], range: Range<usize>) -> String {
    let mut out = String::new();
    let Some(all) = letters.get(range) else { return out };
    for (i, l) in all.iter().enumerate() {
        if i > 0 {
            match gap(&all[i - 1], l) {
                Gap::Line => {
                    out.truncate(out.trim_end_matches(' ').len());
                    out.push('\n');
                }
                Gap::Space => out.push(' '),
                Gap::None => {}
            }
        }
        out.push_str(&l.text);
    }
    out
}

/// The word around a letter.
pub fn word(letters: &[Letter], at: usize) -> Range<usize> {
    let part = |i: usize| letters[i].text.chars().any(|c| c.is_alphanumeric());
    let at = at.min(letters.len().saturating_sub(1));
    if letters.is_empty() || !part(at) {
        return at..(at + 1).min(letters.len());
    }
    let (mut a, mut b) = (at, at + 1);
    while a > 0 && part(a - 1) && gap(&letters[a - 1], &letters[a]) == Gap::None {
        a -= 1;
    }
    while b < letters.len() && part(b) && gap(&letters[b - 1], &letters[b]) == Gap::None {
        b += 1;
    }
    a..b
}

/// Places of a text, regardless of large and small letters, spaces and line ends.
pub fn find(letters: &[Letter], what: &str) -> Vec<Range<usize>> {
    let small = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<Vec<char>>();
    let mut wanted = small(what.trim());
    wanted.dedup_by(|a, b| a.is_whitespace() && b.is_whitespace());
    let mut out = Vec::new();
    if wanted.is_empty() {
        return out;
    }
    // Every character with its letter.
    let mut all: Vec<(char, usize)> = Vec::new();
    for (i, l) in letters.iter().enumerate() {
        let space = i > 0 && gap(&letters[i - 1], l) != Gap::None || l.text.trim().is_empty();
        if space && all.last().is_some_and(|l| l.0 != ' ') {
            all.push((' ', i));
        }
        all.extend(small(l.text.trim()).into_iter().map(|c| (c, i)));
    }
    let mut i = 0;
    while i + wanted.len() <= all.len() {
        if wanted.iter().zip(&all[i..]).all(|(a, b)| *a == b.0 || a.is_whitespace() && b.0 == ' ') {
            out.push(all[i].1..all[i + wanted.len() - 1].1 + 1);
            i += wanted.len();
        } else {
            i += 1;
        }
    }
    out
}
