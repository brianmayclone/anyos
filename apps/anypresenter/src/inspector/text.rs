// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Font, size, colour, alignment and lists of the text.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libanyui_client as ui;
use libdocument::{Align, Colour, Letters, LineHeight, NumberKind, Para, Underline};
use libinspector::*;
use libslides::{Anchor, Ink, Text, Theme};

use super::with;
use crate::app;
use crate::commands as c;

/// The fonts of the system for text. Before them come those of the template.
const FONTS: [&str; 3] = ["Inter", "EB Garamond", "JetBrains Mono"];
const SIZES: [u16; 16] = [10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 54, 66, 80, 96];
const LINES: [(&str, i32); 5] = [("Single", 240), ("1.15", 276), ("1.5", 360), ("Double", 480), ("Triple", 720)];
const LISTS: [(&str, Option<NumberKind>); 5] = [
    ("None", None), ("Bullets", Some(NumberKind::Bullet)), ("1, 2, 3", Some(NumberKind::Decimal)),
    ("a, b, c", Some(NumberKind::LowerLetter)), ("I, II, III", Some(NumberKind::UpperRoman)),
];
const ANCHORS: [(&str, Anchor); 3] = [("Top", Anchor::Top), ("Middle", Anchor::Middle), ("Bottom", Anchor::Bottom)];

pub struct Panel {
    groups: [ui::View; 3],
    font: Choice,
    /// What the entries of the list stand for.
    fonts: RefCell<Vec<String>>,
    size: Choice,
    sizes: RefCell<Vec<u16>>,
    marks: [Mark; 4],
    colour: Well,
    aligns: [Mark; 4],
    anchor: Choice,
    line: Choice,
    list: Choice,
}

fn format(letters: Letters) {
    with(|desk| desk.change_text(|e| e.format(&letters)));
}

impl Panel {
    pub fn new(page: &ui::View) -> Self {
        let font_group = group(page, "Font");
        let font = choice(&row(&font_group), &[], 0, ROOM, |n| {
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
        let line = row(&align_group);
        caption(&line, "In the shape");
        let anchor = choice(&line, &ANCHORS.map(|a| a.0), CONTROL, CONTROL_W, |n| {
            if let Some((_, anchor)) = ANCHORS.get(n) {
                with(|desk| desk.change_shapes(|s| s.text.get_or_insert_with(Text::default).anchor = Some(*anchor)));
            }
        });

        let list_group = group(page, "Paragraph");
        let own = row(&list_group);
        caption(&own, "List");
        let list = choice(&own, &LISTS.map(|l| l.0), CONTROL, CONTROL_W, |n| {
            if let Some((_, kind)) = LISTS.get(n) {
                with(|desk| c::set_list(desk, *kind));
            }
        });
        let own = row(&list_group);
        caption(&own, "Line spacing");
        let comma = anyos_std::i18n::decimal(5).contains(',');
        let names = LINES.map(|l| if comma { l.0.replace('.', ",") } else { l.0.into() });
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let line = choice(&own, &names, CONTROL, CONTROL_W, |n| {
            if let Some((_, factor)) = LINES.get(n) {
                let para = Para { line: Some(LineHeight::Factor(*factor)), ..Default::default() };
                with(|desk| desk.change_text(|e| e.arrange(&para)));
            }
        });
        Self { groups: [font_group, align_group, list_group], font, fonts: RefCell::default(), size, sizes: RefCell::default(), marks, colour, aligns, anchor, line, list }
    }

    pub fn show(&self, on: bool) {
        self.groups.iter().for_each(|g| g.set_visible(on));
        let desk = &app().desk;
        let whole = desk.first().and_then(|s| desk.whole(s));
        let (Some(now), Some(whole)) = (desk.now().filter(|_| on), whole) else { return };

        let theme = &whole.theme;
        // Those of the template follow it when another one is chosen.
        let mut fonts: Vec<String> = [Theme::HEADING, Theme::BODY].iter().chain(&FONTS).map(|f| String::from(*f)).collect();
        let font = now.letters.font.as_deref().map(|f| if f.is_empty() { Theme::BODY } else { f });
        if let Some(own) = font.filter(|f| !fonts.iter().any(|known| known == f)) {
            fonts.push(String::from(own));
        }
        if *self.fonts.borrow() != fonts {
            let names = fonts.iter().map(|f| match f.as_str() {
                Theme::HEADING => anyos_std::i18n::tf("{} (headings)", &[&theme.heading]),
                Theme::BODY => anyos_std::i18n::tf("{} (body)", &[&theme.body]),
                name => name.replace(['|', '\n'], " "),
            });
            self.font.set_items(&names.collect::<Vec<_>>().join("|"));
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
        self.colour.show(now.letters.colour.and_then(Ink::of_text).map_or(0, |ink| ink.resolve(theme)));
        for (mark, align) in self.aligns.iter().zip([Align::Left, Align::Centre, Align::Right, Align::Justify]) {
            mark.show(now.para.align == Some(align));
        }
        self.anchor.show(ANCHORS.iter().position(|a| a.1 == whole.anchor));
        self.line.show(LINES.iter().position(|l| now.para.line == Some(LineHeight::Factor(l.1))));
        let none = now.para.item == Some(None) || now.list.is_none() || now.list == Some(NumberKind::None);
        self.list.show(if none { Some(0) } else { LISTS.iter().position(|l| l.1 == now.list) });
    }
}
