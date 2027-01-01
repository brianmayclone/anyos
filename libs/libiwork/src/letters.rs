// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of letters, colours and lines.

use crate::proto::Message;
use alloc::{rc::Rc, string::String};
use libdocument::length::{LARGEST, POINT};
use libdocument::{Border, Colour, Length, Letters, Shift, Underline};

/// Points as a length
pub fn points(number: f64) -> Length {
    // Casts of numbers with a fraction never overflow.
    ((number * POINT as f64) as Length).clamp(-LARGEST, LARGEST)
}

/// `TSP.Color`. What can be seen through is mixed with white.
pub fn colour(from: Message) -> Colour {
    let part = |id: u32| from.float(id).unwrap_or(0.0).clamp(0.0, 1.0);
    let (red, green, blue) = match from.number(1) {
        Some(2) => {
            let light = 1.0 - part(10);
            ((1.0 - part(7)) * light, (1.0 - part(8)) * light, (1.0 - part(9)) * light)
        }
        Some(3) => (part(11), part(11), part(11)),
        _ => (part(3), part(4), part(5)),
    };
    let alpha = from.float(6).unwrap_or(1.0).clamp(0.0, 1.0);
    if alpha == 0.0 {
        return Colour::Auto;
    }
    let byte = |part: f64| ((part * alpha + 1.0 - alpha) * 255.0 + 0.5) as u32;
    Colour::Rgb(byte(red) << 16 | byte(green) << 8 | byte(blue))
}

/// `TSD.FillArchive`: a colour, or the first one of a gradient. Pictures are left out.
pub fn fill(from: Message) -> Option<Colour> {
    let gradient = || from.message(2)?.messages(2).next()?.message(1);
    from.message(1).or_else(gradient).map(colour)
}

/// `TSD.StrokeArchive`
pub fn border(from: Message) -> Border {
    let is_empty = from.message(6).is_some_and(|pattern| pattern.number(1) == Some(2));
    let width = points(from.float(2).unwrap_or(0.0)).clamp(0, 20 * POINT);
    if is_empty || width == 0 {
        return Border::default();
    }
    Border { width, colour: from.message(1).map_or(Colour::Auto, colour), gap: 0 }
}

/// Splits a name such as "HelveticaNeue-BoldItalic" into family, bold and italic.
fn font(name: &str) -> (String, bool, bool) {
    let (family, cut) = name.split_once('-').unwrap_or((name, ""));
    let family = ["PSMT", "MT", "PS"].iter().find_map(|end| family.strip_suffix(end)).unwrap_or(family);
    let mut spaced = String::new();
    let mut before = ' ';
    for sign in family.chars() {
        if sign.is_ascii_uppercase() && before.is_ascii_lowercase() {
            spaced.push(' ');
        }
        spaced.push(sign);
        before = sign;
    }
    let has = |words: &[&str]| words.iter().any(|word| cut.contains(word));
    (spaced, has(&["Bold", "Heavy", "Black"]), has(&["Italic", "Oblique"]))
}

/// Letters of a style with those that it is based on
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyphs {
    pub own: Letters,
    /// Room after each letter as a share of the size
    tracking: Option<f64>,
    /// Outlines and shadows are not taken over.
    pub has_effects: bool,
}

impl Glyphs {
    /// Lays `TSWP.CharacterStylePropertiesArchive` over it.
    pub fn put(&mut self, from: Message) {
        let own = &mut self.own;
        if let Some(name) = from.text(5).filter(|name| !name.is_empty()) {
            let (family, bold, italic) = font(&name);
            own.font = Some(Rc::from(family));
            own.bold = Some(bold);
            own.italic = Some(italic);
        }
        // A bold font stays bold, whatever the field says.
        let is_set = |field: u32, font: Option<bool>| match from.flag(field) {
            Some(false) if from.bytes(5).is_some() => font,
            Some(yes) => Some(yes),
            None => font,
        };
        own.bold = is_set(1, own.bold);
        own.italic = is_set(2, own.italic);
        if let Some(size) = from.float(3).filter(|size| *size > 0.0) {
            own.size = Some((size * 2.0 + 0.5).clamp(2.0, 3276.0) as u16);
        }
        if let Some(found) = from.message(46).and_then(fill).or(from.message(7).map(colour)) {
            own.colour = Some(found);
        }
        if let Some(language) = from.text(9) {
            own.language = Some(Rc::from(language.replace('_', "-")));
        }
        if let Some(shift) = from.number(10) {
            own.shift = Some([Shift::None, Shift::Super, Shift::Sub][(shift as usize).min(2)]);
        }
        if let Some(line) = from.number(11) {
            let words = from.flag(32).unwrap_or(false);
            own.underline = Some(match line {
                0 => Underline::None,
                1 if words => Underline::Words,
                1 => Underline::Single,
                2 => Underline::Double,
                _ => Underline::Wave,
            });
        }
        own.strike = from.flag(12).or(own.strike);
        if let Some(kind) = from.number(13) {
            own.caps = Some(kind == 1);
            own.small_caps = Some(kind == 2);
        }
        if from.message(26).is_some() || from.flag(25) == Some(true) {
            own.ground = Some(from.message(26).map_or(Colour::Auto, colour));
        }
        self.tracking = from.float(27).or(self.tracking);
        self.has_effects |= from.float(19).is_some_and(|width| width > 0.0) || from.message(21).is_some();
    }

    /// The letters, if `size` is what they have without a size of their own.
    pub fn letters(&self, size: u16) -> Letters {
        let em = f64::from(self.own.size.unwrap_or(size)) / 2.0;
        Letters { spacing: self.tracking.map(|share| points(share * em)), ..self.own.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_fonts() {
        assert_eq!(font("HelveticaNeue-BoldItalic"), ("Helvetica Neue".into(), true, true));
        assert_eq!(font("TimesNewRomanPSMT"), ("Times New Roman".into(), false, false));
        assert_eq!(font("Arial-BoldMT"), ("Arial".into(), true, false));
        assert_eq!(font("PingFangSC-Regular"), ("Ping Fang SC".into(), false, false));
    }
}
