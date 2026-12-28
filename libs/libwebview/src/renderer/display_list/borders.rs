//! Borders with depth and double borders, taken apart into plain sides.

use alloc::boxed::Box;

use crate::renderer::types::{BorderSides, DrawKind};
use crate::style::BorderStyleVal as Side;

/// The four sides of a border in the order top, right, bottom, left.
#[derive(Clone, Copy)]
pub(super) struct Border {
    pub widths: [i32; 4],
    pub colors: [u32; 4],
    pub styles: [Side; 4],
    pub radii: [i32; 4],
}

/// Used for borders with depth that have the colour of the text, because
/// black would leave nothing to see of the depth.
const DEPTH: u32 = 0xFFEEEEEE;

impl Border {
    /// Borders that look like a plain one become a plain one: `inset` and
    /// `outset` differ from it in their colours alone, and narrow lines have
    /// no room for more than one stroke.
    pub fn flattened(mut self, text: u32) -> Self {
        for i in 0..4 {
            let (style, width) = (self.styles[i], self.widths[i]);
            if matches!(style, Side::Groove | Side::Ridge | Side::Inset | Side::Outset) && self.colors[i] == text {
                self.colors[i] = DEPTH;
            }
            let sunken = match style {
                Side::Inset => true,
                Side::Outset => false,
                Side::Groove if width < 2 => true,
                Side::Ridge if width < 2 => false,
                Side::Double if width < 3 => {
                    self.styles[i] = Side::Solid;
                    continue;
                }
                _ => continue,
            };
            self.styles[i] = Side::Solid;
            self.colors[i] = shade(self.colors[i], is_dark(i, sunken));
        }
        self
    }

    /// The two strokes of `double`, `groove` and `ridge`, with the distance
    /// of each from the outer edge. `None` when no side has two.
    pub fn strokes(&self) -> Option<[([i32; 4], DrawKind); 2]> {
        let two = |i: usize| self.widths[i] > 0 && matches!(self.styles[i], Side::Double | Side::Groove | Side::Ridge);
        if !(0..4).any(two) {
            return None;
        }
        let mut outer = Self { styles: [Side::Solid; 4], ..*self };
        let mut inner = Self { widths: [0; 4], ..outer };
        let mut inset = self.widths;
        for i in 0..4 {
            let width = self.widths[i];
            if !two(i) {
                outer.styles[i] = self.styles[i];
                continue;
            }
            if self.styles[i] == Side::Double {
                (outer.widths[i], inner.widths[i]) = ((width + 1) / 3, (width + 1) / 3);
            } else {
                (outer.widths[i], inner.widths[i]) = ((width + 1) / 2, width / 2);
                let dark = is_dark(i, self.styles[i] == Side::Groove);
                outer.colors[i] = shade(self.colors[i], dark);
                inner.colors[i] = shade(self.colors[i], !dark);
            }
            inset[i] = width - inner.widths[i];
        }
        let [top, right, bottom, left] = inset;
        let [tl, tr, br, bl] = self.radii;
        inner.radii = [tl - left.max(top), tr - right.max(top), br - right.max(bottom), bl - left.max(bottom)].map(|r| r.max(0));
        Some([([0; 4], outer.sides()), (inset, inner.sides())])
    }

    /// Lengths of a dash and the gap after it for each side.
    pub fn dashes(&self) -> [(i32, i32); 4] {
        core::array::from_fn(|i| match (self.styles[i], self.widths[i]) {
            (_, 0) => (0, 0),
            (Side::Dashed, width @ 3..) => (width * 2, width),
            (Side::Dashed, width) => (width * 3, width * 2),
            (Side::Dotted, width) => (width, width),
            _ => (0, 0),
        })
    }

    /// Everything in one command, with slanted corners between the sides.
    pub fn sides(&self) -> DrawKind {
        DrawKind::BorderSides(Box::new(BorderSides {
            colors: core::array::from_fn(|i| if matches!(self.styles[i], Side::None | Side::Hidden) { 0 } else { self.colors[i] }),
            widths: self.widths,
            radii: self.radii,
            dashes: self.dashes(),
        }))
    }
}

/// The light falls from the top left.
fn is_dark(side: usize, sunken: bool) -> bool {
    matches!(side, 0 | 3) == sunken
}

/// One of the two shades of a colour. Nearly black colours have no darker
/// one, so both of theirs are lighter.
fn shade(color: u32, dark: bool) -> u32 {
    let near_black = distance(color, 0) <= distance(0x202020, 0);
    match (near_black, dark) {
        (true, true) => step(color, true),
        (true, false) => step(step(color, true), true),
        (false, true) => step(color, false),
        (false, false) if distance(color, 0xFFFFFF) <= distance(0xEBEBEB, 0xFFFFFF) => color,
        (false, false) => step(color, true),
    }
}

fn channels(color: u32) -> [i32; 3] {
    [16, 8, 0].map(|shift| (color >> shift & 0xFF) as i32)
}

fn distance(a: u32, b: u32) -> i32 {
    let (a, b) = (channels(a), channels(b));
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}

/// A third of the whole range lighter or darker, with the same hue.
fn step(color: u32, lighter: bool) -> u32 {
    let parts = channels(color);
    let brightest = parts[0].max(parts[1]).max(parts[2]);
    let target = if lighter { (brightest + 84).min(255) } else { (brightest - 84).max(0) };
    let [r, g, b] = if brightest == 0 { [target; 3] } else { parts.map(|part| part * target / brightest) };
    color & 0xFF000000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shades_keep_the_hue_and_differ_for_every_colour() {
        for (color, dark, light) in [
            (0xFF000000, 0xFF545454, 0xFFA8A8A8),
            (0xFF222222, 0xFF000000, 0xFF767676),
            (0xFF808080, 0xFF2C2C2C, 0xFFD4D4D4),
            (0xFFEEEEEE, 0xFF9A9A9A, 0xFFEEEEEE),
            (0xFF3366CC, 0xFF1E3C78, 0xFF3F7FFF),
            (0x80FF0000, 0x80AB0000, 0x80FF0000),
        ] {
            assert_eq!((shade(color, true), shade(color, false)), (dark, light), "{color:08x}");
        }
    }
}
