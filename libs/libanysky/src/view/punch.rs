//! Pictures of punched cards. The holes are the real code: large cards have
//! twelve rows for each of 80 letters, small ones three tiers of 32 letters
//! with six round holes each. Whoever knows the code can read the rule.

use alloc::string::String;

use super::letters::{Font, Letters, WHITE};
use super::plates::{Area, Color, Plates};
use crate::math::*;
use crate::words::t;

const PAPER: [Color; 2] = [[0.90, 0.82, 0.62, 1.0], [0.80, 0.70, 0.49, 1.0]];
const OLD_PAPER: [Color; 2] = [[0.74, 0.63, 0.44, 1.0], [0.62, 0.50, 0.33, 1.0]];
const PRINT: Color = [0.24, 0.16, 0.10, 1.0];
const FAINT: Color = [0.55, 0.40, 0.24, 0.30];
const HOLE: Color = [0.035, 0.045, 0.050, 1.0];
const LIT: Color = [1.0, 0.93, 0.74, 0.55];
const PENCIL: Color = [0.16, 0.24, 0.42, 0.95];

/// The rows of a letter from the upper edge: 12, 11, 0, 1 to 9.
pub fn rows(c: char) -> u16 {
    let digit = |n: u32| 1u16 << (2 + n);
    let (zone, n) = match c {
        '0'..='9' => return digit(c as u32 - 48),
        'A'..='I' => (1, c as u32 - 64),
        'J'..='R' => (2, c as u32 - 73),
        'S'..='Z' => (4, c as u32 - 81),
        '-' => return 2,
        '/' => (4, 1),
        '.' => return 1 | digit(3) | digit(8),
        ',' => return 4 | digit(3) | digit(8),
        ':' => return digit(2) | digit(8),
        _ => return 0,
    };
    zone | digit(n)
}
/// The same letter on a small card, rows B, A, 8, 4, 2, 1 from bit 5 down.
pub fn six(c: char) -> u8 {
    let rows = rows(c);
    let zone = match rows & 7 { 1 => 0x30, 2 => 0x20, 4 => 0x10, _ => 0 };
    zone | (1..10u32).filter(|n| rows & 1 << (2 + n) != 0).sum::<u32>() as u8
}

/// As the machine writes it: capitals, and no letters it does not have.
pub fn spell(text: &str) -> String {
    let mut out = String::new();
    for c in t(text).chars() {
        match c {
            'ä' | 'Ä' => out.push_str("AE"),
            'ö' | 'Ö' => out.push_str("OE"),
            'ü' | 'Ü' => out.push_str("UE"),
            'ß' => out.push_str("SS"),
            c => out.push(c.to_ascii_uppercase()),
        }
    }
    out
}

impl Plates {
    /// Paper with a corner cut off and a shadow below it.
    fn paper(&mut self, a: Area, cut: f32, [top, low]: [Color; 2]) {
        let k = self.scale;
        self.fill(Area::new(a.x + 4.0 * k, a.y + 5.0 * k, a.w, a.h), [0.0, 0.0, 0.0, 0.40]);
        let edge = mix(0.0, 1.0, cut / a.h);
        let mid: Color = core::array::from_fn(|i| mix(top[i], low[i], edge));
        self.fade(Area::new(a.x + cut, a.y, a.w - cut, cut), top, mid);
        self.fade(Area::new(a.x, a.y + cut, a.w, a.h - cut), mid, low);
        let uv = [WHITE[0], WHITE[1]];
        let p = [([a.x + cut, a.y], uv, top), ([a.x, a.y + cut], uv, mid), ([a.x + cut, a.y + cut], uv, mid)];
        self.corners(0, [p[0], p[1], p[2], p[0], p[1], p[2]]);
        self.fill(Area::new(a.x + cut, a.y, a.w - cut, k.max(1.0)), LIT);
        // Fibres in the cardboard.
        for i in 0..(a.w / (26.0 * k)) as i32 {
            let h = hash(i as u32 * 31 + a.h as u32);
            let (x, y) = (a.x + cut + unit(h) * (a.w - cut - 12.0 * k), a.y + unit(hash(h)) * (a.h - 2.0 * k));
            self.fill(Area::new(x, y, (4.0 + 8.0 * unit(hash(h ^ 9))) * k, k.max(1.0)), [0.45, 0.32, 0.18, 0.13]);
        }
    }
    /// One line of print, drawn narrower where it would not fit.
    fn stamp(&mut self, l: &Letters, font: Font, [x, y]: [f32; 2], wide: f32, text: &str) {
        let k = (wide / l.wide(font, text).max(1.0)).min(1.0);
        let mut at = x;
        for c in text.chars() {
            let g = l.glyph(font, c);
            if c != ' ' {
                self.sheet(0, Area::new(at, floor(y), g.size[0] * k, g.size[1]), g.uv, PRINT, PRINT);
            }
            at += g.step * k;
        }
    }
    fn slot_hole(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let k = self.scale.max(1.0);
        self.fill(Area::new(x, y, w, h), HOLE);
        // The lower edge of the paper catches the light.
        self.fill(Area::new(x, y + h, w, k * 0.7), LIT);
    }

    /// A card with 80 columns. `a.h` may be less than a whole card: then the
    /// next one lies on its lower part.
    fn columns(&mut self, a: Area, text: &str, right: &str) {
        let inch = a.w / 7.375;
        let (step, x0) = (0.087 * inch, a.x + 0.25 * inch);
        let print = |c: usize| text.chars().nth(c).or_else(|| (c >= 80 - right.len()).then(|| right.chars().nth(c + right.len() - 80)).flatten()).unwrap_or(' ');
        for r in 0..12 {
            let y = a.y + (0.25 + 0.25 * r as f32) * inch;
            if y + 0.14 * inch > a.y + a.h {
                break;
            }
            for c in 0..80 {
                let x = x0 + c as f32 * step;
                if rows(print(c)) & 1 << r != 0 {
                    self.slot_hole(x, y, step * 0.66, 0.13 * inch);
                } else if r > 1 {
                    // Where a number is printed.
                    self.fill(Area::new(x + step * 0.18, y + 0.03 * inch, step * 0.30, 0.07 * inch), FAINT);
                }
            }
        }
    }
    pub fn large_card(&mut self, l: &Letters, a: Area, text: &str) {
        let text = spell(text);
        let inch = a.w / 7.375;
        self.paper(a, 0.22 * inch, PAPER);
        self.columns(Area { y: a.y + 0.10 * inch, ..a }, &text, "");
        self.stamp(l, Font::Small, [a.x + 0.30 * inch, a.y + 1.0], a.w - 0.6 * inch, &text);
    }
    /// Three tiers, one line for each.
    pub fn small_card(&mut self, l: &Letters, a: Area, lines: [&str; 3]) {
        self.paper(a, a.w * 0.06, PAPER);
        let (step, x0) = (a.w * 0.90 / 32.0, a.x + a.w * 0.05);
        let head = 3.0 * l.height[Font::Small as usize] + 8.0 * self.scale;
        let row = (a.h - head - 8.0 * self.scale) / 20.0;
        for (n, line) in lines.into_iter().enumerate() {
            let line = spell(line);
            self.stamp(l, Font::Small, [x0 + 8.0 * self.scale, a.y + 4.0 * self.scale + n as f32 * l.height[Font::Small as usize]], a.w * 0.86, &line);
            let y0 = a.y + head + n as f32 * 6.8 * row;
            self.fill(Area::new(x0, y0 - row * 0.45, a.w * 0.90, 1.0), FAINT);
            for c in 0..32 {
                let code = line.chars().nth(c).map_or(0, six);
                for r in 0..6 {
                    let at = [x0 + (c as f32 + 0.5) * step, y0 + (r as f32 + 0.5) * row];
                    if code & 1 << (5 - r) != 0 {
                        self.dot([at[0], at[1] + 0.7], step * 0.35, LIT);
                        self.dot(at, step * 0.33, HOLE);
                    } else {
                        self.fill(Area::new(at[0] - 0.5, at[1] - 0.5, 1.0, 1.0), FAINT);
                    }
                }
            }
        }
    }
    /// The upper edge of an old card. Its number stands in the last columns,
    /// `mark` is where the pencil line crosses it, 0 to 1.
    pub fn old_card(&mut self, l: &Letters, a: Area, text: &str, number: Option<u8>, mark: Option<f32>) {
        let text = spell(text);
        let k = self.scale;
        let inch = a.w / 7.375;
        self.paper(a, 0.16 * inch, OLD_PAPER);
        let mut last = String::new();
        if let Some(n) = number {
            last.push_str("000");
            last.push((b'1' + n) as char);
        }
        self.columns(Area { y: a.y + 0.04 * inch, ..a }, &text, &last);
        let wide = a.w - 0.9 * inch;
        self.stamp(l, Font::Small, [a.x + 0.25 * inch, a.y + 1.0], wide, &text);
        let x = a.x + a.w - 0.55 * inch;
        if number.is_some() {
            self.stamp(l, Font::Small, [x, a.y + 1.0], 0.5 * inch, &last);
        } else {
            // Water has washed the number away.
            for i in 0..5 {
                let h = hash(i * 7 + text.len() as u32);
                self.dot([x + (0.02 + 0.09 * i as f32) * inch, a.y + (7.0 + 4.0 * unit(h)) * k], (5.0 + 4.0 * unit(hash(h))) * k, [0.40, 0.28, 0.16, 0.35]);
            }
        }
        if let Some(m) = mark {
            let x = a.x + a.w * mix(0.16, 0.84, m);
            self.line([x - 0.076 * a.w, a.y], [x + 0.076 * a.w, a.y + a.h], 2.4 * k, PENCIL);
        }
    }
}
