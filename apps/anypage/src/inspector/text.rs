// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Style, letters, alignment, spacing and lists.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::RefCell;
use libanyui_client as ui;
use libdocument::length::{Length, POINT};
use libdocument::*;
use ui::Widget;

use libinspector::*;
use crate::commands as c;
use crate::{app, changed};

/// The fonts of the system for text.
const FONTS: [&str; 3] = ["Inter", "EB Garamond", "JetBrains Mono"];
const SIZES: [u16; 14] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72];
const LINES: [(&str, i32); 5] = [("Single", 240), ("1.15", 276), ("1.5", 360), ("Double", 480), ("Triple", 720)];
const LISTS: [(&str, Option<NumberKind>); 7] = [
    ("None", None),
    ("Bullets", Some(NumberKind::Bullet)),
    ("1, 2, 3", Some(NumberKind::Decimal)),
    ("a, b, c", Some(NumberKind::LowerLetter)),
    ("A, B, C", Some(NumberKind::UpperLetter)),
    ("i, ii, iii", Some(NumberKind::LowerRoman)),
    ("I, II, III", Some(NumberKind::UpperRoman)),
];

pub struct Panel {
    groups: [ui::View; 5],
    style: Choice,
    styles: RefCell<Vec<StyleId>>,
    font: Choice,
    /// A font of the file that the list does not have.
    fonts: RefCell<Vec<String>>,
    size: Choice,
    sizes: RefCell<Vec<u16>>,
    marks: [Mark; 4],
    colour: Well,
    ground: Well,
    aligns: [Mark; 4],
    line: Choice,
    before: Number,
    after: Number,
    list: Choice,
}

fn format(letters: Letters) {
    app().text.editor.format(&letters);
    changed();
}

fn arrange(para: Para) {
    app().text.editor.arrange(&para);
    changed();
}

fn points(value: f64) -> Length {
    (value.clamp(0., 1584.) * POINT as f64) as Length
}

impl Panel {
    pub fn new(page: &ui::View) -> Self {
        let style_group = group(page, "Style");
        let style = choice(&row(&style_group), &[], 0, ROOM, |n| {
            let style = app().inspector.text.styles.borrow().get(n).copied();
            if let Some(style) = style {
                app().text.editor.set_style(style);
                changed();
            }
        });

        let font_group = group(page, "Font");
        let font = choice(&row(&font_group), &FONTS, 0, ROOM, |n| {
            let name = app().inspector.text.fonts.borrow().get(n).cloned();
            if let Some(name) = name {
                format(Letters { font: Some(name.as_str().into()), ..Default::default() });
            }
        });
        let line = row(&font_group);
        let size = choice(&line, &[], 0, 72, |n| {
            let size = app().inspector.text.sizes.borrow().get(n).copied();
            if size.is_some() {
                format(Letters { size, ..Default::default() });
            }
        });
        let marks = [("bold", "Bold", c::BOLD), ("italic", "Italic", c::ITALIC), ("underline", "Underline", c::UNDERLINE), ("strikethrough", "Strikethrough", c::STRIKE)];
        let mut x = 84 - 36;
        let marks = marks.map(|(glyph, tip, id)| {
            x += 36;
            mark(&line, x, glyph, tip, id)
        });
        let line = row(&font_group);
        caption(&line, "Text color");
        let colour = well(&line, "Text color", ui::Palette::Strong, |rgb| format(Letters { colour: Some(Colour::Rgb(rgb)), ..Default::default() }));
        cross(&line, "Automatic", || format(Letters { colour: Some(Colour::Auto), ..Default::default() }));
        let line = row(&font_group);
        caption(&line, "Highlight");
        let ground = well(&line, "Highlight", ui::Palette::Light, |rgb| format(Letters { ground: Some(Colour::Rgb(rgb)), ..Default::default() }));
        cross(&line, "No Color", || format(Letters { ground: Some(Colour::Auto), ..Default::default() }));

        let align_group = group(page, "Alignment");
        let line = row(&align_group);
        let aligns = [("align-left", "Align left", c::LEFT), ("align-center", "Center", c::CENTRE), ("align-right", "Align right", c::RIGHT), ("align-justified", "Justify", c::JUSTIFY)];
        let mut x = -36;
        let aligns = aligns.map(|(glyph, tip, id)| {
            x += 36;
            mark(&line, x, glyph, tip, id)
        });
        action(&line, 160, "indent-decrease", "Decrease indent", c::OUTDENT);
        action(&line, 196, "indent-increase", "Increase indent", c::INDENT);

        let space_group = group(page, "Spacing");
        let own = row(&space_group);
        caption(&own, "Line spacing");
        let comma = anyos_std::i18n::decimal(5).contains(',');
        let names = LINES.map(|l| if comma { l.0.replace('.', ",") } else { l.0.into() });
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let line = choice(&own, &names, CONTROL, CONTROL_W, |n| {
            if let Some((_, factor)) = LINES.get(n) {
                arrange(Para { line: Some(LineHeight::Factor(*factor)), ..Default::default() });
            }
        });
        let own = row(&space_group);
        caption(&own, "Before paragraph");
        let before = number(&own, CONTROL, CONTROL_W, |v| arrange(Para { before: Some(points(v)), ..Default::default() }));
        let own = row(&space_group);
        caption(&own, "After paragraph");
        let after = number(&own, CONTROL, CONTROL_W, |v| arrange(Para { after: Some(points(v)), ..Default::default() }));

        let list_group = group(page, "List");
        let list = choice(&row(&list_group), &LISTS.map(|l| l.0), 0, ROOM, |n| {
            if let Some((_, kind)) = LISTS.get(n) {
                app().text.editor.set_list(*kind);
                changed();
            }
        });
        Self {
            groups: [style_group, font_group, align_group, space_group, list_group],
            style, styles: RefCell::default(), font, fonts: RefCell::default(), size, sizes: RefCell::default(),
            marks, colour, ground, aligns, line, before, after, list,
        }
    }

    pub fn show(&self, on: bool) {
        self.groups.iter().for_each(|g| g.set_visible(on));
        if !on {
            return;
        }
        let editor = &app().text.editor;
        let now = editor.now();
        let document = editor.document();

        // Table styles and those of notes are not for the user.
        let shown: Vec<StyleId> = document.styles.list.iter().enumerate()
            .filter(|(n, s)| s.kind == StyleKind::Paragraph && (s.shown || now.style == Some(StyleId(*n as u32))))
            .map(|(n, _)| StyleId(n as u32)).collect();
        if *self.styles.borrow() != shown {
            let names: Vec<String> = shown.iter().filter_map(|s| document.styles.get(*s)).map(|s| style_name(&s.name)).collect();
            self.style.set_items(&names.join("|"));
            self.styles.replace(shown);
        }
        self.style.show(self.styles.borrow().iter().position(|s| Some(*s) == now.style));

        // Text of a file that names no font is shown in the first one.
        let font = now.letters.font.as_deref().map(|f| if f.is_empty() { FONTS[0] } else { f });
        let mut fonts: Vec<String> = FONTS.iter().map(|f| String::from(*f)).collect();
        if let Some(own) = font.filter(|f| !FONTS.contains(f)) {
            fonts.push(String::from(own));
        }
        if *self.fonts.borrow() != fonts {
            self.font.set_items(&fonts.join("|").replace('\n', " "));
            self.fonts.replace(fonts);
        }
        self.font.show(self.fonts.borrow().iter().position(|f| font == Some(f.as_str())));

        let mut sizes: Vec<u16> = SIZES.iter().map(|s| s * 2).collect();
        if let Some(own) = now.letters.size {
            if let Err(at) = sizes.binary_search(&own) {
                sizes.insert(at, own);
            }
        }
        if *self.sizes.borrow() != sizes {
            let half = |s: &u16| if s % 2 == 0 { alloc::format!("{}", s / 2) } else { anyos_std::i18n::decimal(*s as u64 * 5) };
            self.size.set_items(&sizes.iter().map(half).collect::<Vec<_>>().join("|"));
            self.sizes.replace(sizes);
        }
        self.size.show(self.sizes.borrow().iter().position(|s| Some(*s) == now.letters.size));

        let lined = !matches!(now.letters.underline, None | Some(Underline::None));
        for (mark, on) in self.marks.iter().zip([now.letters.bold == Some(true), now.letters.italic == Some(true), lined, now.letters.strike == Some(true)]) {
            mark.show(on);
        }
        let rgb = |colour: Option<Colour>, usual: u32| match colour {
            Some(Colour::Rgb(rgb)) => rgb,
            _ => usual,
        };
        self.colour.show(rgb(now.letters.colour, 0));
        self.ground.show(rgb(now.letters.ground, 0xFF_FFFF));
        for (mark, align) in self.aligns.iter().zip([Align::Left, Align::Centre, Align::Right, Align::Justify]) {
            mark.show(now.para.align == Some(align));
        }
        self.line.show(LINES.iter().position(|l| now.para.line == Some(LineHeight::Factor(l.1))));
        let value = |length: Option<Length>| length.map(|l| l as f64 / POINT as f64);
        self.before.show(value(now.para.before), "pt");
        self.after.show(value(now.para.after), "pt");
        let none = now.para.item == Some(None);
        self.list.show(if none || now.list == Some(NumberKind::None) { Some(0) } else { LISTS.iter().skip(1).position(|l| l.1 == now.list).map(|n| n + 1) });
    }
}

/// Names of styles that every program has are translated.
fn style_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if let Some(level) = lower.strip_prefix("heading ").and_then(|l| l.parse::<u8>().ok()) {
        return anyos_std::i18n::tf("Heading {}", &[&level]);
    }
    let known = match lower.as_str() {
        "normal" | "standard" | "body text" | "text body" => "Body text",
        "title" => "Document title",
        "subtitle" => "Subtitle",
        "quote" => "Quote",
        "caption" => "Caption",
        "header" => "Page header",
        "footer" => "Page footer",
        "list paragraph" => "List paragraph",
        _ => return name.replace('|', " "),
    };
    String::from(t(known))
}
