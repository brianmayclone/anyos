// SPDX-License-Identifier: MIT
//! DrawingML list markers are properties of the individual paragraph or level.
//! Keep inheritance (absent marker) separate from an explicit buNone.
use alloc::{
    format,
    string::{String, ToString},
};
use libdocument::{list::LEVELS, Item, Letters, Level, ListShape, Lists, NumberKind, Para};
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libslides::Ink;

const LIMIT: usize = 1024;
const FORMATS: [(&str, NumberKind); 5] = [
    ("arabic", NumberKind::Decimal),
    ("alphaLc", NumberKind::LowerLetter),
    ("alphaUc", NumberKind::UpperLetter),
    ("romanLc", NumberKind::LowerRoman),
    ("romanUc", NumberKind::UpperRoman),
];

#[derive(Default)]
pub struct Bullet {
    kind: Option<NumberKind>,
    sign: String,
    start: Option<i32>,
    letters: Letters,
}

impl Bullet {
    pub fn read(&mut self, r: &mut Reader, t: &Tag) -> Result<(), Error> {
        match t.key() {
            ("a", "buNone") => self.kind = Some(NumberKind::None),
            ("a", "buChar") => {
                if let Some(sign) = t.attr("", "char").filter(|s| !s.is_empty()) {
                    if sign.len() > 64 {
                        return Err(Error::TooLarge);
                    }
                    self.kind = Some(NumberKind::Bullet);
                    self.sign = sign.into();
                }
            }
            ("a", "buAutoNum") => {
                let name = t.attr("", "type").unwrap_or("arabicPeriod");
                let (kind, punctuation) = FORMATS
                    .iter()
                    .find_map(|(prefix, kind)| name.strip_prefix(*prefix).map(|p| (*kind, p)))
                    .unwrap_or((NumberKind::Decimal, "Period"));
                self.kind = Some(kind);
                self.sign = match punctuation {
                    "ParenBoth" | "ParenR" | "Plain" => punctuation,
                    _ => "Period",
                }
                .into();
                self.start = t.attr("", "startAt").and_then(|v| v.parse::<i32>().ok()).map(|n| n.clamp(1, 32767));
            }
            ("a", "buFont") => {
                if let Some(name) = t.attr("", "typeface") {
                    if name.len() > 256 {
                        return Err(Error::TooLarge);
                    }
                    self.letters.font = Some(name.into());
                }
            }
            ("a", "buFontTx") => self.letters.font = None,
            ("a", "buClr") => self.letters.colour = crate::ink::solid(r)?.map(Ink::to_text),
            ("a", "buClrTx") => self.letters.colour = None,
            _ => {}
        }
        Ok(())
    }

    pub fn apply(self, p: &mut Para, depth: usize, lists: &mut Lists) -> Result<(), Error> {
        let Some(kind) = self.kind else { return Ok(()) };
        if kind == NumberKind::None {
            p.item = Some(None);
            return Ok(());
        }
        if depth >= LEVELS {
            return Err(Error::Damaged);
        }
        let n = depth + 1;
        let text = if kind == NumberKind::Bullet {
            self.sign
        } else {
            match self.sign.as_str() {
                "ParenBoth" => format!("(%{n})"),
                "ParenR" => format!("%{n})"),
                "Plain" => format!("%{n}"),
                _ => format!("%{n}."),
            }
        };
        let mut level = Level::new(kind, &text, depth);
        level.start = self.start.unwrap_or(1);
        level.letters = self.letters;
        level.left = p.left.unwrap_or(level.left);
        level.first = p.first.unwrap_or(level.first);
        let same = lists.lists.iter().rposition(|l| {
            l.starts[depth].is_none() && lists.shapes.get(l.shape).and_then(|s| s.levels.get(depth)) == Some(&level)
        });
        let index = if let Some(i) = same {
            i
        } else if let Some(shape) =
            lists.lists.last().and_then(|list| lists.shapes.get_mut(list.shape)).filter(|s| s.levels.len() == depth)
        {
            // A nested list restarts when the parent advances.
            shape.levels.push(level);
            lists.lists.len() - 1
        } else {
            if lists.lists.len() >= LIMIT || lists.shapes.len() >= LIMIT {
                return Err(Error::TooLarge);
            }
            let mut shape = ListShape::default();
            for d in 0..depth {
                shape.levels.push(Level::new(NumberKind::None, "", d));
            }
            shape.levels.push(level);
            lists.add(shape)
        };
        p.item = Some(Some(Item { list: index, level: depth as u8 }));
        Ok(())
    }
}

pub fn simplified(lists: &Lists) -> bool {
    lists.shapes.iter().any(|s| {
        s.levels.iter().enumerate().any(|(i, l)| match l.kind {
            NumberKind::None | NumberKind::Bullet => false,
            NumberKind::DecimalZero => true,
            _ => {
                let token = format!("%{}", i + 1);
                !(l.text == format!("{token}.")
                    || l.text == format!("{token})")
                    || l.text == format!("({token})")
                    || l.kind == NumberKind::Decimal && l.text == token)
                    || !(1..=32767).contains(&l.start)
            }
        })
    })
}

pub fn write(w: &mut Writer, p: &Para, lists: &Lists) {
    let Some(marker) = p.item else { return };
    let Some((item, level)) = marker.and_then(|i| lists.level(i).map(|l| (i, l))) else {
        w.empty("a:buNone", &[]);
        return;
    };
    if level.kind == NumberKind::None {
        w.empty("a:buNone", &[]);
        return;
    }
    if let Some(ink) = level.letters.colour.and_then(Ink::of_text) {
        w.start("a:buClr");
        crate::ink::write_colour(w, ink);
        w.end();
    }
    if let Some(face) = &level.letters.font {
        w.empty("a:buFont", &[("typeface", face)]);
    }
    if level.kind == NumberKind::Bullet {
        w.empty("a:buChar", &[("char", &level.text)]);
        return;
    }
    let prefix = FORMATS.iter().find(|(_, kind)| *kind == level.kind).map_or("arabic", |(name, _)| *name);
    let suffix = if level.text.ends_with(')') {
        if level.text.starts_with('(') {
            "ParenBoth"
        } else {
            "ParenR"
        }
    } else if prefix == "arabic" && !level.text.ends_with('.') {
        "Plain"
    } else {
        "Period"
    };
    let start = lists.lists[item.list].starts.get(item.level as usize).copied().flatten().unwrap_or(level.start);
    w.start("a:buAutoNum");
    w.attr("type", &format!("{prefix}{suffix}"));
    if start != 1 {
        w.attr("startAt", &start.clamp(1, 32767).to_string());
    }
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use libdocument::Numbers;

    fn parse(body: &str, depth: usize, lists: &mut Lists) -> Result<Para, Error> {
        let xml = format!(r#"<a:pPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{body}</a:pPr>"#);
        let mut r = Reader::new(&xml, crate::package::NAMES);
        r.root()?;
        let mut b = Bullet::default();
        r.children::<Error>(|r, t| b.read(r, &t))?;
        let mut p = Para { left: Some(2100), first: Some(-800), ..Para::default() };
        b.apply(&mut p, depth, lists)?;
        Ok(p)
    }

    fn emit(p: &Para, lists: &Lists) -> String {
        let mut w = Writer::fragment();
        write(&mut w, p, lists);
        String::from_utf8(w.finish()).unwrap()
    }

    #[test]
    fn absence_cancellation_and_symbol() {
        let mut lists = Lists::default();
        assert_eq!(parse("", 0, &mut lists).unwrap().item, None);
        assert_eq!(parse("<a:buNone/>", 0, &mut lists).unwrap().item, Some(None));
        let body = r#"<a:buClr><a:srgbClr val="123456"/></a:buClr><a:buFont typeface="Inter"/><a:buChar char="•"/>"#;
        let p = parse(body, 2, &mut lists).unwrap();
        assert_eq!(emit(&p, &lists), body);
        let l = lists.level(p.item.flatten().unwrap()).unwrap();
        assert_eq!((l.left, l.first), (2100, -800));
        assert_eq!(parse(body, 9, &mut lists), Err(Error::Damaged));
    }

    #[test]
    fn count_reuse_and_restart() {
        let mut lists = Lists::default();
        let top = r#"<a:buAutoNum type="alphaUcParenBoth" startAt="3"/>"#;
        let sub = r#"<a:buAutoNum type="romanLcParenR"/>"#;
        let mut numbers = Numbers::default();
        for (xml, d, want) in [(top, 0, "(C)"), (sub, 1, "i)"), (sub, 1, "ii)"), (top, 0, "(D)"), (sub, 1, "i)")] {
            let p = parse(xml, d, &mut lists).unwrap();
            assert_eq!(emit(&p, &lists), xml);
            assert_eq!(numbers.next(&lists, p.item.flatten().unwrap()).as_deref(), Some(want));
        }
        assert_eq!(lists.lists.len(), 1);
    }
}
