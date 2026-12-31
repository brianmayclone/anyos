// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Paper, margins, sections, headers, and what a file says about itself.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::twips;
use libdocument::{Block, Length, Loss, NumberKind, PageSetup, Paragraph, Section, SectionStart, Story, StyleId};
use librtf::prolog::{children, destination};
use librtf::token::Groups;
use librtf::Control;

use crate::controls::{flag, has, put, to_twips, value};
use crate::object::words;
use crate::reader::Reader;
use crate::writer::Writer;

/// Groups that the writer makes anew.
pub fn is_own_group(group: &[u8]) -> bool {
    matches!(name(group), "info" | "stylesheet" | "header" | "headerl" | "headerr" | "headerf" | "footer" | "footerl" | "footerr" | "footerf")
}

fn name(group: &[u8]) -> &str {
    destination(group, 0, group.len()).0
}

/// Settings that the writer makes anew.
fn is_own_setting(word: &str) -> bool {
    librtf::describes_section(word)
        || matches!(
            word,
            "paperw" | "paperh" | "margl" | "margr" | "margt" | "margb" | "gutter" | "landscape" | "facingp" | "deftab" | "widowctrl"
                | "pgnstart" | "saftnnrlc" | "fet" | "sectd" | "deflang" | "plain" | "pard"
        )
}

const NUMBERS: [(&str, NumberKind); 5] = [
    ("pgnucrm", NumberKind::UpperRoman),
    ("pgnlcrm", NumberKind::LowerRoman),
    ("pgnucltr", NumberKind::UpperLetter),
    ("pgnlcltr", NumberKind::LowerLetter),
    ("pgndec", NumberKind::Decimal),
];

impl Reader<'_> {
    pub(crate) fn settings(&mut self) {
        let source = self.source;
        self.out.even_differs = has(&source.settings, "facingp");
        self.out.tab = twips(value(&source.settings, "deftab").unwrap_or(720).clamp(0, 31680));
        for group in source.groups.iter().filter(|g| name(g) == "info") {
            let Some(groups) = Groups::new(group) else { continue };
            for (start, end) in children(group, &groups, 0) {
                let Some(inner) = group.get(start..=end) else { continue };
                let about = &mut self.out.about;
                match name(inner) {
                    "title" => about.title = words(inner),
                    "subject" => about.subject = words(inner),
                    "author" => about.author = words(inner),
                    "keywords" => about.keywords = words(inner),
                    "doccomm" => about.comment = words(inner),
                    "creatim" => about.created = time(inner),
                    "revtim" => about.changed = time(inner),
                    _ => {}
                }
            }
        }
    }

    /// Gives the sections to the paragraphs that end them, and the last one to the document.
    pub(crate) fn sections(&mut self, body: &mut [Block]) {
        let source = self.source;
        let mut section = Rc::new(self.section(&source.settings, &source.groups));
        let ends = source.paragraphs.iter().filter(|p| p.cell.is_none());
        let paragraphs = body.iter_mut().filter_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None });
        let mut following = source.sections.iter();
        // Tables take no paragraph away from the text around them.
        for (_, paragraph) in ends.zip(paragraphs).filter(|(from, _)| from.ends_section) {
            let Some(next) = following.next() else { break };
            Rc::make_mut(paragraph).section = Some(section);
            section = Rc::new(self.section(&next.controls, &next.groups));
        }
        self.out.section = section;
    }

    fn section(&mut self, own: &[Control], groups: &[Vec<u8>]) -> Section {
        let whole = &self.source.settings;
        let usual = PageSetup::default();
        // A file without paper follows the printer, which has A4 here.
        let sized = value(whole, "paperw").is_some();
        let of = |section: &str, document: &str, usual: Length, given: i32| {
            let found = value(own, section).or_else(|| value(whole, document)).map(|n| n.clamp(0, 31680));
            // To whole twips, so that saving does not change it.
            found.map_or(twips(if sized { given } else { to_twips(usual) }), twips)
        };
        let mut page = PageSetup {
            width: of("pgwsxn", "paperw", usual.width, 12240),
            height: of("pghsxn", "paperh", usual.height, 15840),
            left: of("marglsxn", "margl", usual.left, 1800),
            right: of("margrsxn", "margr", usual.right, 1800),
            top: of("margtsxn", "margt", usual.top, 1440),
            bottom: of("margbsxn", "margb", usual.bottom, 1440),
            gutter: of("guttersxn", "gutter", 0, 0),
            header: of("headery", "headery", usual.header, 720),
            footer: of("footery", "footery", usual.footer, 720),
            ..usual
        };
        page.width = page.width.max(twips(720));
        page.height = page.height.max(twips(720));
        if value(own, "colw").is_some() {
            self.out.lose(Loss::Other("Columns of different widths".into()));
        }
        if own.iter().any(|c| c.word.starts_with("pgbrdr")) {
            self.out.lose(Loss::Other("Lines around pages".into()));
        }
        let mut section = Section {
            start: match own.iter().rev().find_map(|c| c.word.strip_prefix("sbk")) {
                Some("none") => SectionStart::Continuous,
                Some("col") => SectionStart::NewColumn,
                Some("even") => SectionStart::EvenPage,
                Some("odd") => SectionStart::OddPage,
                _ => SectionStart::NewPage,
            },
            page,
            first_differs: has(own, "titlepg"),
            number: has(own, "pgnrestart").then(|| value(own, "pgnstarts").unwrap_or(1)),
            number_kind: NUMBERS.iter().find(|n| has(own, n.0)).map_or(NumberKind::Decimal, |n| n.1),
            ..Default::default()
        };
        section.columns.count = value(own, "cols").unwrap_or(1).clamp(1, 45) as u8;
        section.columns.gap = twips(value(own, "colsx").unwrap_or(720).clamp(0, 31680));
        section.columns.line = has(own, "linebetcol");
        for group in groups {
            let name = name(group);
            let (margins, rest) = match (name.strip_prefix("header"), name.strip_prefix("footer")) {
                (Some(rest), _) => (&mut section.headers, rest),
                (_, Some(rest)) => (&mut section.footers, rest),
                _ => continue,
            };
            let place = match rest {
                "f" => &mut margins.first,
                "l" => &mut margins.even,
                _ => &mut margins.usual,
            };
            if let Some(blocks) = self.part(group) {
                self.out.stories.push(Story { blocks, ..Default::default() });
                *place = Some(self.out.stories.len() - 1);
            } else {
                self.out.lose(Loss::Other("Headers and footers".into()));
            }
        }
        section
    }
}

/// `{\creatim\yr2026\mo12\dy31\hr18\min35}`
fn time(group: &[u8]) -> String {
    let words = crate::controls::parse(group);
    let part = |word, most| value(&words, word).unwrap_or(0).clamp(0, most);
    if part("yr", 9999) == 0 {
        return String::new();
    }
    alloc::format!("{:04}-{:02}-{:02}T{:02}:{:02}:00Z", part("yr", 9999), part("mo", 12), part("dy", 31), part("hr", 23), part("min", 59))
}

fn time_words(time: &str) -> Option<String> {
    let number = |from: usize, to: usize| time.get(from..to)?.parse::<u16>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute) = (number(11, 13).unwrap_or(0), number(14, 16).unwrap_or(0));
    Some(alloc::format!("\\yr{year}\\mo{month}\\dy{day}\\hr{hour}\\min{minute}"))
}

impl Writer<'_> {
    pub(crate) fn settings(&mut self) {
        let document = self.document;
        let first = self.first_section();
        let mut own = Vec::new();
        for (word, length) in [
            ("paperw", first.page.width),
            ("paperh", first.page.height),
            ("margl", first.page.left),
            ("margr", first.page.right),
            ("margt", first.page.top),
            ("margb", first.page.bottom),
            ("gutter", first.page.gutter),
        ] {
            put(&mut own, word, to_twips(length));
        }
        if first.page.width > first.page.height {
            flag(&mut own, "landscape");
        }
        if document.even_differs {
            flag(&mut own, "facingp");
        }
        put(&mut own, "deftab", if document.tab > 0 { to_twips(document.tab) } else { 720 });
        flag(&mut own, "widowctrl");
        put(&mut own, "fet", 2);
        self.out.settings.retain(|c| !is_own_setting(&c.word) && !c.word.is_empty());
        self.out.settings.extend(own);
        let (controls, groups) = self.section(&first);
        flag(&mut self.out.settings, "sectd");
        self.out.settings.extend(controls);
        let about = self.about();
        self.out.groups.extend(about);
        self.out.groups.extend(groups);
    }

    fn first_section(&self) -> Rc<Section> {
        let found = self.document.body.iter().find_map(|b| match b {
            Block::Paragraph(p) => p.section.clone(),
            _ => None,
        });
        found.unwrap_or_else(|| self.document.section.clone())
    }

    fn about(&self) -> Option<Vec<u8>> {
        let about = &self.document.about;
        let mut out = Vec::new();
        for (word, text) in [
            ("title", &about.title),
            ("subject", &about.subject),
            ("author", &about.author),
            ("keywords", &about.keywords),
            ("doccomm", &about.comment),
        ] {
            if !text.is_empty() {
                out.extend_from_slice(alloc::format!("{{\\{word} ").as_bytes());
                out.extend_from_slice(&librtf::escaped(text));
                out.push(b'}');
            }
        }
        for (word, text) in [("creatim", &about.created), ("revtim", &about.changed)] {
            if let Some(words) = time_words(text) {
                out.extend_from_slice(alloc::format!("{{\\{word}{words}}}").as_bytes());
            }
        }
        (!out.is_empty()).then(|| [b"{\\info", out.as_slice(), b"}"].concat())
    }

    pub(crate) fn section(&mut self, from: &Section) -> (Vec<Control>, Vec<Vec<u8>>) {
        let mut out = Vec::new();
        flag(&mut out, match from.start {
            SectionStart::NewPage => "sbkpage",
            SectionStart::Continuous => "sbknone",
            SectionStart::EvenPage => "sbkeven",
            SectionStart::OddPage => "sbkodd",
            SectionStart::NewColumn => "sbkcol",
        });
        let page = &from.page;
        if page.width > page.height {
            flag(&mut out, "lndscpsxn");
        }
        for (word, length) in [
            ("pgwsxn", page.width),
            ("pghsxn", page.height),
            ("marglsxn", page.left),
            ("margrsxn", page.right),
            ("margtsxn", page.top),
            ("margbsxn", page.bottom),
            ("guttersxn", page.gutter),
            ("headery", page.header),
            ("footery", page.footer),
        ] {
            put(&mut out, word, to_twips(length));
        }
        if from.columns.count > 1 {
            put(&mut out, "cols", from.columns.count as i32);
            put(&mut out, "colsx", to_twips(from.columns.gap));
            if from.columns.line {
                flag(&mut out, "linebetcol");
            }
        }
        if from.first_differs {
            flag(&mut out, "titlepg");
        }
        if let Some(number) = from.number {
            flag(&mut out, "pgnrestart");
            put(&mut out, "pgnstarts", number);
        }
        if let Some(kind) = NUMBERS.iter().find(|n| n.1 == from.number_kind) {
            flag(&mut out, kind.0);
        }
        flag(&mut out, "saftnnrlc");
        let usual = if self.document.even_differs { "r" } else { "" };
        let mut groups = Vec::new();
        for (side, margins) in [("header", from.headers), ("footer", from.footers)] {
            let places = [(usual, margins.usual), ("l", margins.even.filter(|_| self.document.even_differs)), ("f", margins.first)];
            for (place, story) in places {
                let Some(story) = story.and_then(|n| self.document.stories.get(n)) else { continue };
                let inner = self.part(&story.blocks, false);
                groups.push([b"{\\", side.as_bytes(), place.as_bytes(), b" ", &inner, b"}"].concat());
            }
        }
        (out, groups)
    }
}

/// Between two tables, so that they do not become one.
pub fn small_gap(usual: Option<StyleId>) -> Paragraph {
    let mut gap = Paragraph::default();
    gap.style = usual;
    gap.mark.size = Some(2);
    gap.own.before = Some(0);
    gap.own.after = Some(0);
    gap
}
