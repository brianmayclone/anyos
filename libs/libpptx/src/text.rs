// SPDX-License-Identifier: MIT
//! DrawingML shape text. Runs inherit their paragraph defaults, then the
//! placeholder level. Soft line breaks stay inside their paragraph.
use alloc::{format, rc::Rc, string::ToString};
use libdocument::list::Lists;
use libdocument::{
    length, Align, Block, Field, FieldKind, Letters, LineHeight, Object, Para, Paragraph, Shift, Span, StyleId,
    Underline, LINE_BREAK, OBJECT,
};
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libslides::{Anchor, Fit, Ink, Level, Levels, Text, LEVELS};

const HUNDREDTH: i64 = length::POINT / 100;
const INSETS: [&str; 4] = ["lIns", "tIns", "rIns", "bIns"];
fn number(t: &Tag, name: &str) -> Option<i64> {
    t.attr("", name)?.parse().ok()
}

fn flag(t: &Tag, name: &str) -> Option<bool> {
    match t.attr("", name)? {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

fn letters(r: &mut Reader, t: &Tag) -> Result<Letters, Error> {
    // Defaults may be repeated in every run when the shape is saved.
    if t.attr("", "lang").is_some_and(|s| s.len() > 128) {
        return Err(Error::TooLarge);
    }
    let mut l = Letters {
        size: number(t, "sz").map(|n| ((n.clamp(100, 400000) + 25) / 50) as u16),
        bold: flag(t, "b"),
        italic: flag(t, "i"),
        language: t.attr("", "lang").map(Rc::from),
        spacing: number(t, "spc").map(|n| length::bounded(n, HUNDREDTH)),
        strike: t.attr("", "strike").map(|v| v != "noStrike"),
        underline: t.attr("", "u").map(|v| match v {
            "none" => Underline::None,
            "dbl" => Underline::Double,
            "heavy" => Underline::Thick,
            "dotted" => Underline::Dotted,
            "dash" => Underline::Dashed,
            "wavy" => Underline::Wave,
            "words" => Underline::Words,
            _ => Underline::Single,
        }),
        shift: number(t, "baseline").map(|n| {
            if n < 0 {
                Shift::Sub
            } else if n > 0 {
                Shift::Super
            } else {
                Shift::None
            }
        }),
        ..Default::default()
    };
    if let Some(cap) = t.attr("", "cap") {
        l.caps = Some(cap == "all");
        l.small_caps = Some(cap == "small");
    }
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "latin") => {
                let font = t.attr("", "typeface");
                if font.is_some_and(|s| s.len() > 256) {
                    return Err(Error::TooLarge);
                }
                l.font = font.map(Rc::from);
            }
            ("a", "solidFill") => l.colour = crate::ink::solid(r)?.map(Ink::to_text),
            ("a", "highlight") => l.ground = crate::ink::solid(r)?.map(Ink::to_text),
            _ => {}
        }
        Ok(())
    })?;
    Ok(l)
}

fn props(
    r: &mut Reader,
    t: &Tag,
    p: &mut Para,
    defaults: &mut Letters,
    depth: usize,
    lists: &mut Lists,
) -> Result<(), Error> {
    let emu = |key| number(t, key).map(|n| length::bounded(n, 1));
    let mut bullet = crate::bullet::Bullet::default();
    let mut local = Para {
        align: t.attr("", "algn").map(|v| match v {
            "ctr" => Align::Centre,
            "r" => Align::Right,
            "l" => Align::Left,
            _ => Align::Justify,
        }),
        left: emu("marL"),
        right: emu("marR"),
        first: emu("indent"),
        ..Default::default()
    };
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "defRPr") => defaults.put(&letters(r, &t)?),
            ("a", name) if name.starts_with("bu") => bullet.read(r, &t)?,
            ("a", name @ ("lnSpc" | "spcBef" | "spcAft")) => r.children::<Error>(|_, v| {
                if let Some(n) = number(&v, "val") {
                    let pts = length::bounded(n, HUNDREDTH);
                    match (name, v.key()) {
                        ("lnSpc", ("a", "spcPct")) => {
                            local.line =
                                Some(LineHeight::Factor(length::part(n.clamp(0, 13200000), 240, 100000) as i32))
                        }
                        ("lnSpc", ("a", "spcPts")) => local.line = Some(LineHeight::Exactly(pts)),
                        ("spcBef", ("a", "spcPts")) => local.before = Some(pts),
                        ("spcAft", ("a", "spcPts")) => local.after = Some(pts),
                        _ => {}
                    }
                }
                Ok(())
            })?,
            _ => {}
        }
        Ok(())
    })?;
    bullet.apply(&mut local, depth, lists)?;
    p.put(&local);
    Ok(())
}

// Keep the DrawingML date variant as the pattern. A cached label alone
// cannot tell which of the locale-specific formats the author chose.
fn date_type(name: &str) -> bool {
    matches!(
        name.strip_prefix("datetime"),
        Some("" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "10" | "11" | "12" | "13")
    )
}

fn field_type(kind: &FieldKind) -> Option<&str> {
    match kind {
        FieldKind::PageNumber => Some("slidenum"),
        FieldKind::Date(name) if date_type(name) => Some(name),
        _ => None,
    }
}

pub(crate) fn supported(object: &Object) -> bool {
    matches!(object, Object::Field(field) if field_type(&field.kind).is_some())
}

fn paragraph(r: &mut Reader, remaining: &mut usize, lists: &mut Lists) -> Result<Paragraph, Error> {
    let mut p = Paragraph::default();
    let mut defaults = Letters::default();
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "pPr") => {
                p.style = number(&t, "lvl").map(|n| StyleId(n.clamp(0, 8) as u32));
                props(r, &t, &mut p.own, &mut defaults, p.style.map_or(0, |v| v.0 as usize), lists)?;
                p.mark = defaults.clone();
            }
            ("a", "endParaRPr") => p.mark.put(&letters(r, &t)?),
            ("a", kind @ ("r" | "fld" | "br")) => {
                *remaining = remaining.checked_sub(1).ok_or(Error::TooLarge)?;
                let mut span = Span { own: Rc::new(defaults.clone()), ..Default::default() };
                let mut field = match (kind, t.attr("", "type")) {
                    ("fld", Some("slidenum")) => Some(FieldKind::PageNumber),
                    ("fld", Some(name)) if date_type(name) => Some(FieldKind::Date(name.into())),
                    _ => None,
                }
                .map(|kind| Field { kind, shown: Default::default() });
                r.children::<Error>(|r, t| {
                    match t.key() {
                        ("a", "rPr") => Rc::make_mut(&mut span.own).put(&letters(r, &t)?),
                        ("a", "t") => {
                            let s = r.text()?;
                            if let Some(f) = &mut field {
                                f.shown.push_str(&s);
                            } else if s.contains(['\n', '\r']) {
                                p.push(&s.replace("\r\n", "\n").replace(['\n', '\r'], "\u{2028}"), span.clone());
                            } else {
                                p.push(&s, span.clone());
                            }
                        }
                        _ => {}
                    }
                    Ok(())
                })?;
                if let Some(f) = field {
                    p.push_object(Object::Field(f), span);
                } else if kind == "br" {
                    p.push("\u{2028}", span);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(p)
}

fn body(r: &mut Reader, t: &Tag, text: &mut Text) -> Result<(), Error> {
    text.anchor = match t.attr("", "anchor") {
        Some("t") => Some(Anchor::Top),
        Some("ctr") => Some(Anchor::Middle),
        Some("b") => Some(Anchor::Bottom),
        _ => None,
    };
    text.wrap = t.attr("", "wrap").map(|v| v != "none");
    if INSETS.iter().any(|key| t.attr("", key).is_some()) {
        text.inset = Some(core::array::from_fn(|i| {
            length::bounded(number(t, INSETS[i]).unwrap_or(if i % 2 == 0 { 91440 } else { 45720 }), 1)
        }));
    }
    r.children::<Error>(|_, t| {
        match t.key() {
            ("a", "spAutoFit") => text.fit = Some(Fit::Grow),
            ("a", "normAutofit") => text.fit = Some(Fit::Shrink),
            ("a", "noAutofit") => text.fit = Some(Fit::None),
            _ => {}
        }
        Ok(())
    })
}

pub fn read_levels(r: &mut Reader, lists: &mut Lists) -> Result<Option<Rc<Levels>>, Error> {
    let mut levels: Option<Rc<Levels>> = None;
    r.children::<Error>(|r, t| {
        let ("a", name) = t.key() else { return Ok(()) };
        if name == "defPPr" {
            let mut level = Level::default();
            props(r, &t, &mut level.para, &mut level.letters, 0, lists)?;
            levels = Some(Rc::new(core::array::from_fn(|_| level.clone())));
        } else if let Some(index) = name
            .strip_prefix("lvl")
            .and_then(|s| s.strip_suffix("pPr"))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| (1..=LEVELS).contains(n))
        {
            let all = levels.get_or_insert_with(Default::default);
            let level = &mut Rc::make_mut(all)[index - 1];
            props(r, &t, &mut level.para, &mut level.letters, index - 1, lists)?;
        }
        Ok(())
    })?;
    Ok(levels)
}

pub fn read(r: &mut Reader, lists: &mut Lists) -> Result<Text, Error> {
    let mut text = Text::default();
    let mut remaining = 65536usize;
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "bodyPr") => body(r, &t, &mut text)?,
            ("a", "lstStyle") => text.levels = read_levels(r, lists)?,
            ("a", "p") => {
                if text.blocks.len() >= 16384 {
                    return Err(Error::TooLarge);
                }
                text.blocks.push(Block::Paragraph(Rc::new(paragraph(r, &mut remaining, lists)?)));
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(text)
}

fn numeric(w: &mut Writer, key: &str, value: i64) {
    w.attr(key, &value.to_string());
}

fn write_letters(w: &mut Writer, key: &str, l: &Letters) {
    if l.is_empty() {
        return;
    }
    w.start(key);
    if let Some(v) = &l.language {
        w.attr("lang", v);
    }
    if let Some(v) = l.size {
        numeric(w, "sz", i64::from(v.clamp(2, 8000)) * 50);
    }
    for (attr, flag) in [("b", l.bold), ("i", l.italic)] {
        if let Some(v) = flag {
            w.attr(attr, if v { "1" } else { "0" });
        }
    }
    if let Some(v) = l.underline {
        w.attr(
            "u",
            match v {
                Underline::None => "none",
                Underline::Single => "sng",
                Underline::Double => "dbl",
                Underline::Thick => "heavy",
                Underline::Dotted => "dotted",
                Underline::Dashed => "dash",
                Underline::Wave => "wavy",
                Underline::Words => "words",
            },
        );
    }
    if let Some(v) = l.strike {
        w.attr("strike", if v { "sngStrike" } else { "noStrike" });
    }
    if l.caps.is_some() || l.small_caps.is_some() {
        w.attr(
            "cap",
            if l.caps == Some(true) {
                "all"
            } else if l.small_caps == Some(true) {
                "small"
            } else {
                "none"
            },
        );
    }
    if let Some(v) = l.spacing {
        numeric(w, "spc", length::part(v, 1, HUNDREDTH).clamp(-400000, 400000));
    }
    if let Some(v) = l.shift {
        w.attr(
            "baseline",
            match v {
                Shift::Sub => "-25000",
                Shift::Super => "30000",
                Shift::None => "0",
            },
        );
    }
    for (tag, c) in [("a:solidFill", l.colour), ("a:highlight", l.ground)] {
        if let Some(ink) = c.and_then(Ink::of_text) {
            w.start(tag);
            crate::ink::write_colour(w, ink);
            w.end();
        }
    }
    if let Some(font) = &l.font {
        w.empty("a:latin", &[("typeface", font)]);
    }
    w.end();
}

fn write_props(w: &mut Writer, p: &Para, lists: &Lists) {
    if let Some(a) = p.align {
        w.attr(
            "algn",
            match a {
                Align::Left => "l",
                Align::Right => "r",
                Align::Centre => "ctr",
                Align::Justify => "just",
            },
        );
    }
    // A marker can override just the character and inherit both indents.
    // Only materialise non-default list metrics (e.g. template bullets).
    // An explicit marL or indent on the paragraph always wins.
    let mut left = p.left;
    let mut first = p.first;
    if let Some(item) = p.item.flatten() {
        if let Some(l) = lists.level(item) {
            let base = libdocument::Level::new(l.kind, "", item.level as usize);
            left = left.or((l.left != base.left).then_some(l.left));
            first = first.or((l.first != base.first).then_some(l.first));
        }
    }
    // DrawingML stores list indents on the paragraph. Cancelling an
    // inherited marker also cancels its hanging indent unless overridden.
    if p.item == Some(None) {
        left = left.or(Some(0));
        first = first.or(Some(0));
    }
    for (key, n, min) in [("marL", left, 0), ("marR", p.right, 0), ("indent", first, -51206400)] {
        if let Some(v) = n {
            numeric(w, key, v.clamp(min, 51206400));
        }
    }
    let spacing = |w: &mut Writer, name: &str, line: LineHeight| {
        w.start(name);
        let (tag, n) = match line {
            LineHeight::Factor(f) => ("a:spcPct", length::part(f.into(), 100000, 240).clamp(0, 13200000)),
            LineHeight::Exactly(v) | LineHeight::AtLeast(v) => {
                ("a:spcPts", length::part(v, 1, HUNDREDTH).clamp(0, 158400))
            }
        };
        w.empty(tag, &[("val", &n.to_string())]);
        w.end();
    };
    if let Some(line) = p.line {
        spacing(w, "a:lnSpc", line);
    }
    if let Some(v) = p.before {
        spacing(w, "a:spcBef", LineHeight::Exactly(v));
    }
    if let Some(v) = p.after {
        spacing(w, "a:spcAft", LineHeight::Exactly(v));
    }
    crate::bullet::write(w, p, lists);
}

fn write_run(w: &mut Writer, letters: &Letters, text: &str) {
    for (i, s) in text.split(LINE_BREAK).enumerate() {
        if i > 0 {
            w.start("a:br");
            write_letters(w, "a:rPr", letters);
            w.end();
        }
        if !s.is_empty() {
            w.start("a:r");
            write_letters(w, "a:rPr", letters);
            w.start("a:t");
            w.text(s);
            w.end();
            w.end();
        }
    }
}

fn write_paragraph(w: &mut Writer, p: &Paragraph, lists: &Lists, shape: usize, sequence: &mut usize) {
    w.start("a:p");
    if p.style.is_some() || !p.own.is_empty() {
        w.start("a:pPr");
        if let Some(style) = p.style.or_else(|| p.own.item.flatten().map(|i| StyleId(i.level.into()))) {
            numeric(w, "lvl", style.0.min(8).into());
        }
        write_props(w, &p.own, lists);
        w.end();
    }
    let mut objects = p.objects().iter();
    for (range, span) in p.runs() {
        let mut pieces = p.text()[range].split(OBJECT);
        write_run(w, &span.own, pieces.next().unwrap_or_default());
        for after in pieces {
            if let Some(Object::Field(field)) = objects.next() {
                if let Some(name) = field_type(&field.kind) {
                    // Stable ids for fields in different shapes and paragraphs of this part.
                    *sequence += 1;
                    w.start("a:fld");
                    w.attr("id", &format!("{{{shape:08X}-F1E1-4000-8000-{:012X}}}", *sequence));
                    w.attr("type", name);
                    write_letters(w, "a:rPr", &span.own);
                    w.start("a:t");
                    w.text(&field.shown);
                    w.end();
                    w.end();
                } else {
                    write_run(w, &span.own, &field.shown);
                }
            }
            write_run(w, &span.own, after);
        }
    }
    write_letters(w, "a:endParaRPr", &p.mark);
    w.end();
}

pub fn write_levels(w: &mut Writer, tag: &str, levels: &Levels, lists: &Lists) {
    w.start(tag);
    for (i, l) in levels.iter().enumerate() {
        if l.letters.is_empty() && l.para.is_empty() {
            continue;
        }
        w.start(&format!("a:lvl{}pPr", i + 1));
        write_props(w, &l.para, lists);
        write_letters(w, "a:defRPr", &l.letters);
        w.end();
    }
    w.end();
}

pub fn write(w: &mut Writer, t: &Text, lists: &Lists) {
    write_shape(w, t, lists, 2);
}

pub fn write_shape(w: &mut Writer, t: &Text, lists: &Lists, shape: usize) {
    let mut sequence = 0;
    w.start("p:txBody");
    w.start("a:bodyPr");
    if let Some(insets) = t.inset {
        for (key, v) in INSETS.into_iter().zip(insets) {
            numeric(w, key, length::bounded(v, 1));
        }
    }
    if let Some(a) = t.anchor {
        w.attr(
            "anchor",
            match a {
                Anchor::Top => "t",
                Anchor::Middle => "ctr",
                Anchor::Bottom => "b",
            },
        );
    }
    if let Some(v) = t.wrap {
        w.attr("wrap", if v { "square" } else { "none" });
    }
    if let Some(fit) = t.fit {
        w.empty(
            match fit {
                Fit::Shrink => "a:normAutofit",
                Fit::Grow => "a:spAutoFit",
                Fit::None => "a:noAutofit",
            },
            &[],
        );
    }
    w.end();
    if let Some(levels) = &t.levels {
        write_levels(w, "a:lstStyle", levels, lists);
    }
    let mut any = false;
    for block in &t.blocks {
        if let Block::Paragraph(p) = block {
            write_paragraph(w, p, lists, shape, &mut sequence);
            any = true;
        }
    }
    if !any {
        w.empty("a:p", &[]);
    }
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn parse(source: &str) -> Text {
        let mut r = Reader::new(source, &[("a", "drawing"), ("p", "slide")]);
        r.root().unwrap();
        read(&mut r, &mut Default::default()).unwrap()
    }
    fn roundtrip(text: &Text) -> Text {
        let mut w = Writer::new();
        w.start("p:sp");
        w.attr("xmlns:p", "slide");
        w.attr("xmlns:a", "drawing");
        write(&mut w, text, &Default::default());
        let source = String::from_utf8(w.finish()).unwrap();
        let mut r = Reader::new(&source, &[("a", "drawing"), ("p", "slide")]);
        r.root().unwrap();
        assert!(matches!(r.next().unwrap(),libopc::xml::Event::Start(t) if t.key()==("p","txBody")));
        read(&mut r, &mut Default::default()).unwrap()
    }
    #[test]
    fn character_override_keeps_inherited_indents() {
        let xml = r#"<p:txBody xmlns:p="slide" xmlns:a="drawing">
        <a:lstStyle><a:lvl1pPr marL="350000" indent="-120000"/></a:lstStyle>
        <a:p><a:pPr><a:buChar char="•"/></a:pPr></a:p></p:txBody>"#;
        let mut r = Reader::new(xml, &[("a", "drawing"), ("p", "slide")]);
        r.root().unwrap();
        let mut lists = Lists::default();
        let t = read(&mut r, &mut lists).unwrap();
        let mut w = Writer::fragment();
        write(&mut w, &t, &lists);
        let output = String::from_utf8(w.finish()).unwrap();
        assert!(output.contains(r#"<a:pPr lvl="0"><a:buChar char="•"/></a:pPr>"#), "{output}");
        assert!(output.contains(r#"marL="350000" indent="-120000""#));
    }

    #[test]
    fn run_defaults_soft_breaks_and_empty_paragraphs() {
        let text = parse(
            r#"<p:txBody xmlns:p="slide" xmlns:d="drawing">
        <d:bodyPr anchor="ctr" lIns="900" wrap="none"><d:normAutofit/></d:bodyPr>
        <d:lstStyle><d:lvl3pPr algn="r"><d:defRPr sz="3200"/></d:lvl3pPr></d:lstStyle>
        <d:p><d:pPr lvl="2" marL="300" indent="-100" algn="ctr">
        <d:lnSpc><d:spcPct val="125000"/></d:lnSpc><d:spcAft><d:spcPts val="600"/></d:spcAft>
        <d:defRPr b="1" sz="1950"><d:latin typeface="Inter"/></d:defRPr></d:pPr>
        <d:r><d:t> Hola &amp; 世界 </d:t></d:r><d:br/><d:r><d:rPr b="0" i="1" u="dbl" lang="pl-PL">
        <d:solidFill><d:srgbClr val="2A7011"/></d:solidFill></d:rPr><d:t>Witaj</d:t></d:r></d:p>
        <d:p><d:endParaRPr sz="1400"/></d:p></p:txBody>"#,
        );
        assert_eq!(text.plain(), " Hola & 世界 \u{2028}Witaj\n");
        assert_eq!(text.inset, Some([900, 45720, 91440, 45720]));
        assert_eq!(text.levels.as_ref().unwrap()[2].letters.size, Some(64));
        let Block::Paragraph(p) = &text.blocks[0] else { panic!() };
        assert_eq!(p.style, Some(StyleId(2)));
        assert_eq!(p.own.line, Some(LineHeight::Factor(300)));
        assert_eq!(p.own.after, Some(6 * length::POINT));
        assert_eq!(p.spans()[0].own.size, Some(39));
        assert_eq!(p.spans()[1].own.bold, Some(false));
        assert_eq!(p.spans()[1].own.colour, Some(libdocument::Colour::Rgb(0x2a7011)));
        assert_eq!(roundtrip(&text), text);
    }

    #[test]
    fn slide_number_and_date_remain_fields_between_runs() {
        let text = parse(
            r#"<p:txBody xmlns:p="slide" xmlns:a="drawing">
            <a:p><a:r><a:t>Ω</a:t></a:r><a:fld type="slidenum"><a:t>7</a:t></a:fld>
            <a:br/><a:fld type="datetime13"><a:rPr b="1"/><a:t>1 &amp; 2</a:t></a:fld>
            <a:r><a:t>!</a:t></a:r></a:p><a:p><a:fld type="datetime"/></a:p></p:txBody>"#,
        );
        let Block::Paragraph(p) = &text.blocks[0] else { panic!() };
        assert_eq!(p.text(), "Ω\u{fffc}\u{2028}\u{fffc}!");
        assert_eq!(
            p.objects(),
            &[
                Object::Field(Field { kind: FieldKind::PageNumber, shown: "7".into() }),
                Object::Field(Field { kind: FieldKind::Date("datetime13".into()), shown: "1 & 2".into() }),
            ]
        );
        assert_eq!(p.spans()[1].own.bold, Some(true));
        let Block::Paragraph(empty) = &text.blocks[1] else { panic!() };
        assert_eq!(empty.objects().len(), 1);
        assert!(supported(&empty.objects()[0]));
        assert_eq!(roundtrip(&text), text);
    }

    #[test]
    fn template_number_keeps_its_empty_cache() {
        let deck = libslides::templates::deck(0);
        let master = &deck.masters[0];
        let number = master
            .shapes
            .iter()
            .chain(master.layouts.iter().flat_map(|l| &l.shapes))
            .find(|s| s.role.is_some_and(|r| r.kind == libslides::RoleKind::Number))
            .unwrap();
        let text = number.text.as_ref().unwrap();
        let exported = roundtrip(text);
        let Block::Paragraph(p) = &exported.blocks[0] else { panic!() };
        assert_eq!(p.objects(), &[Object::Field(Field { kind: FieldKind::PageNumber, shown: String::new() })]);
    }

    #[test]
    fn fields_use_visible_text_and_do_not_mix_in_extension_text() {
        let text = parse(
            r#"<p:txBody xmlns:p="slide" xmlns:a="drawing">
        <a:bodyPr/><a:p><a:fld id="1"><a:t>23</a:t></a:fld><a:extLst><a:t>skip</a:t></a:extLst>
        <a:br/><a:br/></a:p></p:txBody>"#,
        );
        assert_eq!(text.plain(), "23\u{2028}\u{2028}");
        assert_eq!(roundtrip(&text), text);
    }
}
