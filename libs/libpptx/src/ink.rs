// SPDX-License-Identifier: MIT
//! DrawingML fills. Keep theme slots so a change of master can recolour a slide.

use alloc::{format, string::ToString, vec::Vec};
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libslides::{Base, Fill, Gradient, Ink, Slot, TURN};

const NAMES: [&str; 12] =
    ["tx1", "bg1", "tx2", "bg2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

pub fn slot(name: &str) -> Option<Slot> {
    let index = NAMES
        .iter()
        .position(|&s| s == name)
        .or_else(|| ["dk1", "lt1", "dk2", "lt2"].iter().position(|&s| s == name))?;
    Some(Slot::ALL[index])
}

// DrawingML uses thousandths of a percent or a percentage with a suffix.
fn ratio(text: &str) -> Option<f64> {
    let n = match text.strip_suffix('%') {
        Some(value) => value.parse::<f64>().ok()? / 100.,
        None => text.parse::<i32>().ok()? as f64 / 100_000.,
    };
    n.is_finite().then_some(n.clamp(-1., 1.))
}

fn rgb(text: &str) -> Option<Ink> {
    if text.len() != 6 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(text, 16).ok().map(Ink::rgb)
}

pub fn colour(r: &mut Reader, t: &Tag) -> Result<Option<Ink>, Error> {
    let value = t.attr("", "val").unwrap_or("");
    let ink = match t.key() {
        ("a", "srgbClr") => rgb(value),
        ("a", "sysClr") => t.attr("", "lastClr").and_then(rgb),
        ("a", "schemeClr") => slot(value).map(Ink::theme),
        _ => None,
    };
    let Some(ink) = ink else { return Ok(None) };
    // Compose the transforms in document order, rounding only at the end.
    let (mut part, mut add, mut alpha) = (1_f64, 0_f64, 1_f64);
    r.children::<Error>(|_, op| {
        let Some(n) = op.attr("", "val").and_then(ratio) else {
            return Ok(());
        };
        match op.key() {
            ("a", "lumMod" | "shade" | "tint") => {
                let fraction = n.max(0.);
                part *= fraction;
                add *= fraction;
                if op.key().1 == "tint" {
                    add += 1. - fraction;
                }
            }
            ("a", "lumOff") => add = (add + n).clamp(0., 1.),
            ("a", "alpha") => alpha = n.max(0.),
            ("a", "alphaMod") => alpha *= n.max(0.),
            ("a", "alphaOff") => alpha = (alpha + n).clamp(0., 1.),
            _ => {}
        }
        Ok(())
    })?;
    let percent = |n: f64| (n * 100. + 0.5) as u8;
    Ok(Some(ink.lighter(percent(part), percent(add)).clear((alpha * 255. + 0.5) as u8)))
}

pub(crate) fn solid(r: &mut Reader) -> Result<Option<Ink>, Error> {
    let mut ink = None;
    r.children::<Error>(|r, t| {
        if ink.is_none() {
            ink = colour(r, &t)?;
        }
        Ok(())
    })?;
    Ok(ink)
}

pub fn read(r: &mut Reader, t: &Tag) -> Result<Option<Fill>, Error> {
    match t.key() {
        ("a", "noFill") => Ok(Some(Fill::None)),
        ("a", "solidFill") => Ok(solid(r)?.map(Fill::Even)),
        ("a", "gradFill") => {
            let mut stops = Vec::new();
            let mut turn = Some(0);
            r.children::<Error>(|r, tag| {
                match tag.key() {
                    ("a", "gsLst") => r.children::<Error>(|r, stop| {
                        if stop.key() != ("a", "gs") {
                            return Ok(());
                        }
                        if stops.len() >= 4096 {
                            return Err(Error::TooLarge);
                        }
                        let pos = stop.attr("", "pos").and_then(ratio);
                        if let (Some(p), Some(ink)) = (pos, solid(r)?) {
                            stops.push(((p.max(0.) * 1000. + 0.5) as u16, ink));
                        }
                        Ok(())
                    })?,
                    ("a", "lin") => {
                        let angle = tag.attr("", "ang").and_then(|n| n.parse::<i32>().ok()).unwrap_or(0);
                        turn = Some(angle.rem_euclid(TURN));
                    }
                    ("a", "path") => turn = None,
                    _ => {}
                }
                Ok(())
            })?;
            stops.sort_by_key(|s| s.0);
            Ok(match stops.len() {
                0 => None,
                1 => Some(Fill::Even(stops[0].1)),
                _ => Some(Fill::Gradient(Gradient { stops, turn })),
            })
        }
        _ => Ok(None),
    }
}

pub(crate) fn write_colour(w: &mut Writer, ink: Ink) {
    match ink.base {
        Base::Rgb(n) => {
            w.start("a:srgbClr");
            w.attr("val", &format!("{:06X}", n & 0xFFFFFF));
        }
        Base::Theme(theme) => {
            w.start("a:schemeClr");
            w.attr("val", NAMES[theme as usize]);
        }
    }
    let mut op = |name, n: u32| w.empty(name, &[("val", &n.to_string())]);
    if ink.part != 100 {
        op("a:lumMod", u32::from(ink.part.min(100)) * 1000);
    }
    if ink.add != 0 {
        op("a:lumOff", u32::from(ink.add.min(100)) * 1000);
    }
    if ink.alpha != 255 {
        op("a:alpha", (u32::from(ink.alpha) * 100_000 + 127) / 255);
    }
    w.end();
}

pub fn write(w: &mut Writer, fill: &Fill) {
    match fill {
        Fill::None => w.empty("a:noFill", &[]),
        Fill::Even(ink) => {
            w.start("a:solidFill");
            write_colour(w, *ink);
            w.end();
        }
        Fill::Gradient(g) if g.stops.len() < 2 => {
            if let Some((_, ink)) = g.stops.first() {
                write(w, &Fill::Even(*ink));
            } else {
                w.empty("a:noFill", &[]);
            }
        }
        Fill::Gradient(g) => {
            w.start("a:gradFill");
            w.start("a:gsLst");
            for &(pos, ink) in &g.stops {
                w.start("a:gs");
                w.attr("pos", &(u32::from(pos.min(1000)) * 100).to_string());
                write_colour(w, ink);
                w.end();
            }
            w.end();
            if let Some(turn) = g.turn {
                w.empty("a:lin", &[("ang", &turn.rem_euclid(TURN).to_string()), ("scaled", "0")]);
            } else {
                w.start("a:path");
                w.attr("path", "circle");
                w.empty("a:fillToRect", &[("l", "50000"), ("t", "50000"), ("r", "50000"), ("b", "50000")]);
                w.end();
            }
            w.end();
        }
        // The slide writer supplies picture relationships.
        Fill::Picture { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn parse(body: &str) -> Option<Fill> {
        let text = format!(r#"<root xmlns:a="urn:ink">{body}</root>"#);
        let mut r = Reader::new(&text, &[("a", "urn:ink")]);
        r.root().unwrap();
        let tag = r.root().unwrap();
        read(&mut r, &tag).unwrap()
    }

    fn roundtrip(fill: Fill) {
        let mut w = Writer::fragment();
        write(&mut w, &fill);
        assert_eq!(parse(core::str::from_utf8(&w.finish()).unwrap()), Some(fill));
    }

    #[test]
    fn theme_transforms_retain_the_slot() {
        let xml = r#"<a:solidFill><a:schemeClr val="dk1">
            <a:tint val="60%"/><a:shade val="50000"/><a:alpha val="40000"/>
            </a:schemeClr></a:solidFill>"#;
        assert_eq!(parse(xml), Some(Fill::Even(Ink::theme(Slot::Text).lighter(30, 20).clear(102))));
        for slot in Slot::ALL {
            roundtrip(Fill::Even(Ink::theme(slot).lighter(64, 36).clear(143)));
        }
        roundtrip(Fill::None);
    }

    #[test]
    fn sorted_stops_angles_and_radial_gradients() {
        let xml = r#"<a:gradFill><a:gsLst>
            <a:gs pos="100000"><a:srgbClr val="abcdef"/></a:gs>
            <a:gs pos="25.5%"><a:sysClr val="window" lastClr="000012"/></a:gs>
            </a:gsLst><a:lin ang="90000"/></a:gradFill>"#;
        let mut g = Gradient { stops: vec![(255, Ink::rgb(18)), (1000, Ink::rgb(0xabcdef))], turn: Some(90000) };
        assert_eq!(parse(xml), Some(Fill::Gradient(g.clone())));
        roundtrip(Fill::Gradient(g.clone()));
        g.turn = None;
        roundtrip(Fill::Gradient(g));
    }

    #[test]
    fn template_gradients_and_rules_survive_export() {
        use libslides::{templates, Deck, Line};

        fn paints(deck: &Deck) -> (Vec<Gradient>, Vec<Line>) {
            let mut gradients = Vec::new();
            let mut rules = Vec::new();
            let mut paint = |f: &Fill| {
                if let Fill::Gradient(g) = f {
                    gradients.push(g.clone());
                }
            };
            for master in &deck.masters {
                paint(&master.ground);
                for layout in &master.layouts {
                    if let Some(bg) = &layout.ground {
                        paint(bg);
                    }
                }
                for shape in master.shapes.iter().chain(master.layouts.iter().flat_map(|l| &l.shapes)) {
                    if let Some(fill) = &shape.fill {
                        paint(fill);
                    }
                    if let Some(line) = &shape.line {
                        rules.push(line.clone());
                    }
                }
            }
            (gradients, rules)
        }

        let (mut gradients, mut rules) = (0, 0);
        for n in 0..templates::NAMES.len() {
            let deck = templates::deck(n);
            let expected = paints(&deck);
            gradients += expected.0.len();
            rules += expected.1.len();
            let bytes = crate::write(&deck, None).unwrap();
            let reopened = crate::read(&bytes).unwrap().0;
            assert_eq!(paints(&reopened), expected, "{}", templates::NAMES[n]);
        }
        assert!(gradients > 0 && rules > 0);
    }
}
