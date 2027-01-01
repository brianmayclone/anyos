// SPDX-License-Identifier: MIT
//! DrawingML outlines and connector ends.
use crate::ink;
use alloc::string::ToString;
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libslides::{Dash, Fill, Line, Tip};

const TIPS: &[(Tip, &str)] = &[
    (Tip::Triangle, "triangle"),
    (Tip::Arrow, "arrow"),
    (Tip::Stealth, "stealth"),
    (Tip::Diamond, "diamond"),
    (Tip::Circle, "oval"),
];

fn tip(t: &Tag) -> Tip {
    TIPS.iter().find(|pair| Some(pair.1) == t.attr("", "type")).map_or(Tip::None, |pair| pair.0)
}

pub fn read(r: &mut Reader, t: &Tag) -> Result<Line, Error> {
    let mut line = Line { round: t.attr("", "cap") == Some("rnd"), ..Line::default() };
    if let Some(width) = t.attr("", "w").and_then(|n| n.parse::<u32>().ok()) {
        line.width = width.min(20_116_800).into();
    }
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "prstDash") => {
                line.dash = match t.attr("", "val") {
                    Some("dot" | "sysDot") => Dash::Dots,
                    Some("dash" | "sysDash") => Dash::Dashes,
                    Some("lgDash") => Dash::Long,
                    Some("dashDot" | "lgDashDot" | "lgDashDotDot" | "sysDashDot" | "sysDashDotDot") => Dash::DashDot,
                    _ => Dash::Solid,
                }
            }
            ("a", "round") => line.round = true,
            ("a", "headEnd") => line.start = tip(&t),
            ("a", "tailEnd") => line.end = tip(&t),
            _ => match ink::read(r, &t)? {
                Some(Fill::Even(c)) => line.ink = Some(c),
                // The editor has one colour per stroke.
                Some(Fill::Gradient(g)) => line.ink = g.stops.first().map(|p| p.1),
                Some(Fill::None) => line.ink = None,
                _ => {}
            },
        }
        Ok(())
    })?;
    Ok(line)
}

pub fn write(w: &mut Writer, line: &Line) {
    w.start("a:ln");
    w.attr("w", &line.width.clamp(0, 20_116_800).to_string());
    if line.round {
        w.attr("cap", "rnd");
    }
    ink::write(w, &line.ink.map_or(Fill::None, Fill::Even));
    let dash = match line.dash {
        Dash::Solid => "solid",
        Dash::Dots => "dot",
        Dash::Dashes => "dash",
        Dash::Long => "lgDash",
        Dash::DashDot => "dashDot",
    };
    w.empty("a:prstDash", &[("val", dash)]);
    if line.round {
        w.empty("a:round", &[]);
    }
    for (end, tip) in [("a:headEnd", line.start), ("a:tailEnd", line.end)] {
        if let Some((_, name)) = TIPS.iter().find(|pair| pair.0 == tip) {
            w.empty(end, &[("type", name)]);
        }
    }
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use libslides::{Ink, Slot};

    fn parse(xml: &str) -> Line {
        let xml = format!(r#"<root xmlns:a="urn:stroke">{xml}</root>"#);
        let mut r = Reader::new(&xml, &[("a", "urn:stroke")]);
        r.root().unwrap();
        let tag = r.root().unwrap();
        read(&mut r, &tag).unwrap()
    }

    #[test]
    fn outlines_keep_both_ends_and_dash() {
        let mut line = Line { ink: Some(Ink::theme(Slot::Accent1).clear(90)), width: 6350, ..Line::default() };
        for dash in [Dash::Solid, Dash::Dots, Dash::Dashes, Dash::Long, Dash::DashDot] {
            line.dash = dash;
            for &(tip, _) in TIPS {
                line.start = line.end;
                line.end = tip;
                line.round = !line.round;
                let mut w = Writer::fragment();
                write(&mut w, &line);
                assert_eq!(parse(core::str::from_utf8(&w.finish()).unwrap()), line);
            }
        }
    }

    #[test]
    fn external_stroke_names_and_gradient_fallback() {
        let line = parse(
            r#"<a:ln w="0"><a:gradFill><a:gsLst>
            <a:gs pos="100%"><a:srgbClr val="000000"/></a:gs>
            <a:gs pos="0"><a:srgbClr val="efefef"/></a:gs>
            </a:gsLst></a:gradFill><a:prstDash val="sysDashDotDot"/>
            <a:round/><a:headEnd type="oval"/><a:tailEnd type="arrow"/></a:ln>"#,
        );
        assert_eq!(
            line,
            Line {
                ink: Some(Ink::rgb(0xefefef)),
                width: 0,
                dash: Dash::DashDot,
                start: Tip::Circle,
                end: Tip::Arrow,
                round: true
            }
        );
        assert_eq!(parse("<a:ln><a:noFill/></a:ln>"), Line::default());
    }
}
