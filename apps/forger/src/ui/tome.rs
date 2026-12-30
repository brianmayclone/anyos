//! An open book on the picture: two pages of old parchment, or one where there
//! is no room.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client::measure_text;

use crate::math::sqrt;
use crate::paint::Painter;
use crate::state::GameState;
use crate::tome;

const INK: u32 = 0xFF2E2116;
const FAINT: u32 = 0xFF7A6242;
/// The font for books.
const SERIF: u32 = 7;
/// Room below the writing for the number of the page.
const FOOT: i32 = 46;
/// Lines beside the first letter.
const BESIDE: usize = 3;

struct Layout {
    /// Place and size of the open book.
    book: [i32; 4],
    /// Pages beside each other, and the width of one.
    pages: usize,
    page: i32,
    size: u16,
    /// Edge of a page around its writing.
    rim: i32,
    step: i32,
}

fn layout(w: i32, h: i32) -> Layout {
    let pages = if w >= 760 { 2 } else { 1 };
    let page = ((w - 56) / pages as i32).min(620);
    let high = (h - 72).min(820);
    let wide = page * pages as i32;
    let size = (page / 25).min(high / 31).clamp(15, 24) as u16;
    Layout { book: [(w - wide) / 2, (h - high) / 2, wide, high], pages, page, size, rim: page / 9, step: size as i32 * 27 / 20 }
}

fn width(text: &str, size: u16) -> i32 {
    measure_text(text, SERIF as u16, size).0 as i32
}

enum What {
    Words,
    Title,
    /// The large first letter, as wide as this.
    First(i32),
}

/// One piece of a page, and where it stands from the upper left corner.
struct Line {
    text: String,
    x: i32,
    y: i32,
    what: What,
    /// The part of the book, 0 is its title, and how many bytes of it are
    /// before this line.
    from: (usize, usize),
}

/// Words in lines. `room` says how wide each of them may be.
fn wrap(text: &str, size: u16, room: impl Fn(usize) -> i32) -> Vec<String> {
    let mut lines = alloc::vec![String::new()];
    for word in text.split(' ') {
        let n = lines.len() - 1;
        let longer = if lines[n].is_empty() { String::from(word) } else { alloc::format!("{} {}", lines[n], word) };
        if lines[n].is_empty() || width(&longer, size) <= room(n) {
            lines[n] = longer;
        } else {
            lines.push(String::from(word));
        }
    }
    lines
}

/// The ends of the sentences in a text.
fn sentences(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.char_indices().filter(|&(i, c)| c == ' ' && text[..i].ends_with(['.', '!', '?', '”', '“', '»', '’'])).map(|(i, _)| i).chain([text.len()])
}

/// The writing on every page.
fn set(l: &Layout) -> Vec<Vec<Line>> {
    let (room, end) = (l.page - l.rim * 2, l.book[3] - FOOT - l.rim / 2);
    let top = l.rim;
    let mut pages: Vec<Vec<Line>> = alloc::vec![Vec::new()];
    let mut y = top;
    let title = l.size + l.size / 2;
    for text in wrap(t(tome::TITLE), title, |_| room) {
        let x = (l.page - width(&text, title)) / 2;
        pages[0].push(Line { text, x, y, what: What::Title, from: (0, 0) });
        y += title as i32 * 6 / 5;
    }
    // Room for the ornament.
    y += l.step + l.step / 3;
    for (n, part) in tome::words().enumerate() {
        let mut rest = part;
        let mut indent = 0;
        if let Some(c) = rest.chars().next().filter(|_| n == 0) {
            indent = l.step * BESIDE as i32 + l.size as i32 / 6;
            pages[0].push(Line { text: String::from(c), x: l.rim, y, what: What::First(l.step * BESIDE as i32 - l.step / 5), from: (n + 1, 0) });
            rest = &rest[c.len_utf8()..];
        }
        while !rest.is_empty() {
            let own = indent;
            let lines = |text: &str| wrap(text, l.size, |i| if i < BESIDE { room - own } else { room });
            let tall = |text: &str| lines(text).len().max(if own > 0 { BESIDE } else { 0 }) as i32 * l.step;
            // Whole if there is room for it, or else as many sentences as fit.
            // On a very small page it breaks anywhere.
            let fits = |cut: &usize| y + tall(&rest[..*cut]) <= end;
            let whole = tall(rest) <= end - top;
            let mut cut = if fits(&rest.len()) { rest.len() } else if whole { 0 } else { sentences(rest).take_while(fits).last().unwrap_or(0) };
            if cut == 0 && y == top {
                cut = rest.char_indices().filter(|c| c.1 == ' ').map(|c| c.0).take_while(fits).last().unwrap_or(rest.len());
            }
            if cut > 0 {
                let mut at = y;
                let mut from = part.len() - rest.len();
                for (i, text) in lines(&rest[..cut]).into_iter().enumerate() {
                    let x = l.rim + if i < BESIDE { own } else { 0 };
                    let long = text.len() + 1;
                    if let Some(page) = pages.last_mut() {
                        page.push(Line { text, x, y: at, what: What::Words, from: (n + 1, from) });
                    }
                    from += long;
                    at += l.step;
                }
                y += tall(&rest[..cut]);
                rest = rest[cut..].trim_start();
                indent = 0;
            }
            if !rest.is_empty() {
                pages.push(Vec::new());
                y = top;
            }
        }
        y += l.step * 3 / 5;
    }
    pages
}

/// How often one can turn over.
pub fn spreads(w: i32, h: i32) -> usize {
    let l = layout(w, h);
    set(&l).len().div_ceil(l.pages).max(1)
}

/// The part of the book that begins on these pages, or goes on there.
pub fn begins(w: i32, h: i32, spread: usize) -> Option<usize> {
    let l = layout(w, h);
    let all = set(&l);
    let here = || all.iter().skip(spread * l.pages).take(l.pages).flatten();
    here().find(|line| line.from.1 == 0).or(here().next()).map(|line| line.from.0)
}

/// The pages with the words of a part after this share of it.
pub fn holds(w: i32, h: i32, part: usize, share: f32) -> Option<usize> {
    let l = layout(w, h);
    let long = part.checked_sub(1).and_then(|n| tome::words().nth(n)).map_or(0, str::len);
    let at = (part, (long as f32 * share) as usize);
    set(&l).iter().rposition(|page| page.first().is_some_and(|line| line.from <= at)).map(|page| page / l.pages)
}

/// The right half goes on, the left one back, beside the book it is put away.
pub fn click(s: &mut GameState, x: i32, y: i32) {
    let l = layout(s.canvas_w as i32, s.canvas_h as i32);
    let [bx, by, bw, bh] = l.book;
    if !(bx - 8..bx + bw + 8).contains(&x) || !(by - 8..by + bh + 8).contains(&y) {
        return tome::close(s);
    }
    tome::turn(s, x >= bx + bw / 2);
}

fn chance(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    (h >> 16) as f32 / 65535.0
}

/// Soft noise from 0 to 1, one wave as large as 1. Nothing is below zero here.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (i, j) = (x as i32, y as i32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - i as f32), ease(y - j as f32));
    let row = |j| chance(i, j, seed) + (chance(i + 1, j, seed) - chance(i, j, seed)) * u;
    row(j) + (row(j + 1) - row(j)) * v
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The empty book in one size, and which spread it is for.
#[derive(Default)]
pub struct Paper {
    size: [i32; 2],
    at: usize,
    pixels: Vec<u32>,
}

/// Old parchment: fibres, stains, brown and ragged edges, a fold.
fn parchment(l: &Layout, at: usize) -> Paper {
    let [_, _, wide, high] = l.book;
    let mut pixels = Vec::with_capacity((wide * high) as usize);
    // Something wet once stood here, on some pages only.
    let rings: Vec<[f32; 3]> = (0..3).map(|i| {
        let own = |k: u32| chance(i, at as i32, 700 + k);
        [own(0) * wide as f32, own(1) * high as f32, 26.0 + 44.0 * own(2)]
    }).collect();
    for y in 0..high {
        for x in 0..wide {
            let n = x / l.page;
            let seed = (at as u32 * 2 + n as u32) * 16 + 11;
            let (fx, fy) = (x as f32, y as f32);
            let broad = noise(fx / 170.0, fy / 150.0, seed) * 0.6 + noise(fx / 52.0, fy / 60.0, seed + 1) * 0.4;
            // Fibres lie across and along, some of them dark.
            let fibre = noise(fx / 46.0 + fy / 90.0, fy / 2.3, seed + 2) * 0.55 + noise(fx / 2.1, fy / 38.0 + fx / 120.0, seed + 3) * 0.45;
            let hair = smooth(0.93, 0.99, noise(fx / 24.0 + fy / 17.0, fy / 1.6 + fx / 9.0, seed + 4));
            let grain = chance(x, y, seed + 5);
            let speck = smooth(0.86, 0.97, noise(fx / 6.0, fy / 6.0, seed + 6)) * smooth(0.55, 0.8, noise(fx / 80.0, fy / 80.0, seed + 7));
            // Way to the nearest outer edge, which is not straight.
            let own = (x % l.page) as f32;
            let outer = if l.pages == 1 { own.min(l.page as f32 - 1.0 - own) } else if n == 0 { own } else { l.page as f32 - 1.0 - own };
            let ragged = noise(fx / 19.0, fy / 19.0, 40) * 4.5 + noise(fx / 6.0, fy / 6.0, 41) * 2.0;
            let edge = outer.min(fy).min(high as f32 - 1.0 - fy) - ragged;
            if edge < 0.0 {
                pixels.push(0);
                continue;
            }
            let burnt = 1.0 - smooth(0.0, 9.0 + 13.0 * broad, edge);
            let aged = 1.0 - smooth(0.0, 60.0 + 130.0 * broad, edge);
            let mut wet = 0.0f32;
            for r in &rings {
                let (dx, dy) = (fx - r[0], fy - r[1]);
                let far = sqrt(dx * dx + dy * dy) + (noise(fx / 22.0, fy / 22.0, 50) - 0.5) * 9.0 - r[2];
                wet += (1.0 - smooth(0.0, 3.5, if far < 0.0 { -far * 0.45 } else { far })) * 0.55 + if far < 0.0 { 0.1 } else { 0.0 };
            }
            // The paper bends down into the fold and has a soft light before it.
            let inner = if l.pages == 1 { 1e3 } else if n == 0 { l.page as f32 - own } else { own };
            let fold = 1.0 - smooth(0.0, 58.0, inner);
            let bulge = smooth(20.0, 95.0, inner) * (1.0 - smooth(95.0, 230.0, inner));
            let mut light = 1.0 + (broad - 0.5) * 0.13 + (fibre - 0.5) * 0.045 + (grain - 0.5) * 0.028 - hair * 0.13 + bulge * 0.035;
            light *= 1.0 - fold * fold * 0.44;
            let brown = (aged * 0.38 + burnt * 0.5 + speck * 0.4 + wet * 0.26 + (0.5 - broad).max(0.0) * 0.35).min(1.0);
            let part = |pale: f32, dark: f32, shift: u32| (((pale + (dark - pale) * brown) * light).clamp(0.0, 255.0) as u32) << shift;
            let cover = (edge.min(1.0) * 255.0) as u32;
            pixels.push(cover << 24 | part(233.0, 146.0, 16) | part(214.0, 104.0, 8) | part(174.0, 56.0, 0));
        }
    }
    Paper { size: [wide, high], at, pixels }
}

pub fn draw(s: &GameState, at: usize) {
    let p = Painter::new(&s.canvas);
    let (w, h) = (s.canvas_w as i32, s.canvas_h as i32);
    let l = layout(w, h);
    let [x, y, wide, high] = l.book;
    p.fill(0, 0, w, h, 0, 0x9A0A0806);
    cover(&p, &l);
    let mut paper = s.paper.borrow_mut();
    if paper.size != [wide, high] || paper.at != at || paper.pixels.is_empty() {
        *paper = parchment(&l, at);
    }
    p.image(x, y, wide as usize, &paper.pixels, false);
    let all = set(&l);
    let ink = |x: i32, y: i32, color: u32, size: u16, text: &str| s.canvas.draw_text(x, y, color, SERIF, size, text);
    for n in 0..l.pages {
        let left = x + n as i32 * l.page;
        let number = at * l.pages + n;
        let Some(page) = all.get(number) else { continue };
        for line in page {
            match line.what {
                What::Words => ink(left + line.x, y + line.y, INK, l.size, &line.text),
                What::Title => ink(left + line.x, y + line.y, 0xFF6E2018, l.size + l.size / 2, &line.text),
                What::First(room) => first(&p, s, [left + line.x, y + line.y + l.step / 10], room, &line.text),
            }
        }
        if number == 0 {
            if let Some(line) = page.iter().filter(|l| matches!(l.what, What::Title)).last() {
                ornament(&p, left + l.page / 2, y + line.y + (l.size + l.size / 2) as i32 * 6 / 5 + l.step / 2, l.page / 6);
            }
        }
        // The story ends with the same line it begins with.
        if let Some(line) = page.last().filter(|line| number + 1 == all.len() && line.y + l.step * 3 < high - FOOT) {
            ornament(&p, left + l.page / 2, y + line.y + l.step * 9 / 4, l.page / 10);
        }
        let own = alloc::format!("{}", number + 1);
        ink(left + (l.page - width(&own, l.size - 2)) / 2, y + high - FOOT, FAINT, l.size - 2, &own);
        if n + 1 == l.pages && number + 1 < all.len() {
            ink(left + l.page - l.rim, y + high - FOOT - 6, FAINT, l.size + 6, "›");
        }
        if n == 0 && at > 0 {
            ink(left + l.rim - 8, y + high - FOOT - 6, FAINT, l.size + 6, "‹");
        }
    }
    p.key(x + wide - p.key_width("Esc"), y - 14 - 22, "Esc");
}

/// Leather with a worn rim and corners of brass, and the edges of many pages.
fn cover(p: &Painter, l: &Layout) {
    let [x, y, wide, high] = l.book;
    for i in 0..10 {
        p.fill(x - 26 + i, y - 20 + i + 6, wide + 52 - i * 2, high + 40 - i * 2, 14, 0x10000000);
    }
    p.panel(x - 18, y - 14, wide + 36, high + 28, 10, 0xFF6B3A22, 0xFF472313);
    for i in 0..(wide + 36) * (high + 28) / 260 {
        // Grain of the leather along the rim.
        let (a, b) = (chance(i, 1, 90), chance(i, 2, 90));
        let (px, py) = if i % 2 == 0 { ((a * (wide + 30) as f32) as i32, if b < 0.5 { (b * 24.0) as i32 + 2 } else { high + 26 - ((b - 0.5) * 24.0) as i32 }) } else { (if b < 0.5 { (b * 32.0) as i32 + 2 } else { wide + 33 - ((b - 0.5) * 32.0) as i32 }, (a * (high + 22) as f32) as i32 + 3) };
        p.fill(x - 18 + px, y - 14 + py, 2, 1, 0, if i % 3 == 0 { 0x30E0A070 } else { 0x38180800 });
    }
    p.frame(x - 14, y - 10, wide + 28, high + 20, 7, 1.0, 0x70C89A50);
    for i in (1..7).rev() {
        p.fill(x - i, y + 3, wide + i * 2, high - 4 + i / 2, 3, if i % 2 == 0 { 0xFFD3BC8A } else { 0xFFA98C5C });
    }
}

/// A line that swells to the middle, with a small sunflower on it.
fn ornament(p: &Painter, x: i32, y: i32, half: i32) {
    for i in 12..half {
        let thick = 1 + (half - i) / (half / 2).max(1);
        for side in [-1, 1] {
            p.fill(x + side * i, y - thick / 2, 1, thick, 0, 0xC06E2018);
        }
    }
    flower(p, x, y, 9);
}

fn flower(p: &Painter, x: i32, y: i32, r: i32) {
    let petal = (r / 3).max(2);
    for i in 0..12 {
        let (s, c) = crate::math::sin_cos(i as f32 * core::f32::consts::TAU / 12.0);
        for (k, color) in [(0.98f32, 0xFFB07C1C), (0.72, 0xFFCF9A2A)] {
            let (px, py) = (x + (c * r as f32 * k + 0.5) as i32, y + (s * r as f32 * k + 0.5) as i32);
            p.fill(px - petal / 2, py - petal / 2, petal, petal, petal / 2, color);
        }
    }
    let core = r * 9 / 10;
    p.fill(x - core / 2, y - core / 2, core, core, core / 2, 0xFF4A2A14);
}

/// The first letter on a painted field, with a vine around it.
fn first(p: &Painter, s: &GameState, [x, y]: [i32; 2], room: i32, letter: &str) {
    p.fill(x, y, room, room, 2, 0xFF8E6A22);
    p.fill(x + 2, y + 2, room - 4, room - 4, 1, 0xFF6E2018);
    p.frame(x + 5, y + 5, room - 10, room - 10, 1, 1.0, 0xC0D8B050);
    // The vine winds through the corners.
    let field = room as f32;
    for i in 0..room * 5 {
        let k = i as f32 / (room * 5) as f32 * core::f32::consts::TAU;
        let (s1, c1) = crate::math::sin_cos(k);
        let (wave, _) = crate::math::sin_cos(k * 7.0);
        let r = field * (0.35 + 0.045 * wave);
        // Rounder than a square, wider than a circle.
        let far = 1.0 / sqrt(sqrt(c1 * c1 * c1 * c1 + s1 * s1 * s1 * s1)).max(0.5);
        let at = |r: f32| (x + (field * 0.5 + c1 * r * far) as i32, y + (field * 0.5 + s1 * r * far) as i32);
        let (px, py) = at(r);
        p.fill(px, py, 2, 2, 0, 0xC0C49A3E);
        if i % (room * 5 / 14).max(1) == 0 {
            let (px, py) = at(r + field * 0.05);
            p.fill(px - 2, py - 2, 5, 5, 2, 0xE07E9A4A);
        }
    }
    for (a, b) in [(1, 1), (room - 1, 1), (1, room - 1), (room - 1, room - 1)] {
        let inside = |v: i32| if v == 1 { room / 8 } else { room - room / 8 };
        flower(p, x + inside(a), y + inside(b), (room / 14).max(4));
    }
    let size = (room * 9 / 10) as u16;
    let (wide, high) = measure_text(letter, SERIF as u16, size);
    let (lx, ly) = (x + (room - wide as i32) / 2, y + (room - high as i32) / 2 - room / 40);
    s.canvas.draw_text(lx + 2, ly + 2, 0xA0200804, SERIF, size, letter);
    s.canvas.draw_text(lx, ly, 0xFFF0DDAA, SERIF, size, letter);
}
