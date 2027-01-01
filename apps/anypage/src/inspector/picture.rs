// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Size and place of the picture that is selected.

use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::length::{part, points, Length, CENTIMETRE};
use libdocument::{Float, Picture, Spot, Wrap};
use ui::Widget;

use super::parts::*;
use crate::app;

pub struct Panel {
    size: ui::View,
    place: ui::View,
    /// For a table of anyCal.
    sheet: ui::View,
    width: Number,
    height: Number,
    wrap: Choice,
    side: Choice,
    /// The row for the position. A picture in the text has none.
    beside: ui::View,
}

fn change_picture(change: impl FnOnce(&mut Picture)) {
    app().text.change_picture(change);
    crate::changed();
}

/// Between half a millimetre and the largest paper.
fn length(centimetres: f64) -> Length {
    (centimetres.clamp(0.05, 55.) * CENTIMETRE as f64) as Length
}

const WRAPS: [&str; 5] = ["In line with text", "Around", "Above and below", "In front of text", "Behind text"];

fn float(picture: &mut Picture) -> &mut Float {
    let gap = points(9);
    picture.float.get_or_insert(Float {
        across: (libdocument::From::Text, Spot::Start),
        down: (libdocument::From::Text, Spot::At(0)),
        wrap: Wrap::Around,
        gaps: [gap, 0, gap, 0],
    })
}

impl Panel {
    pub fn new(page: &ui::View) -> Self {
        let sheet = group(page, "Spreadsheet");
        let edit = ui::Button::new(t("Edit in anyCal"));
        edit.on_click(|_| crate::commands::run(crate::commands::EDIT_SPREADSHEET));
        place(&row(&sheet), &edit, 0, ROOM);
        let size = group(page, "Size");
        let line = row(&size);
        caption(&line, "Width");
        // The proportions stay.
        let width = number(&line, CONTROL, CONTROL_W, |v| change_picture(|p| {
            let new = length(v);
            (p.width, p.height) = (new, part(p.height, p.width.max(1), new).max(1));
        }));
        let line = row(&size);
        caption(&line, "Height");
        let height = number(&line, CONTROL, CONTROL_W, |v| change_picture(|p| {
            let new = length(v);
            (p.width, p.height) = (part(p.width, p.height.max(1), new).max(1), new);
        }));
        let flow = group(page, "Text wrap");
        let wrap = choice(&row(&flow), &WRAPS, 0, ROOM, |n| change_picture(|p| match n {
            0 => p.float = None,
            n => float(p).wrap = [Wrap::Around, Wrap::Between, Wrap::InFront, Wrap::Behind][(n - 1).min(3)],
        }));
        let beside = row(&flow);
        caption(&beside, "Position");
        let side = choice(&beside, &["Left", "Center", "Right"], CONTROL, CONTROL_W, |n| change_picture(|p| {
            float(p).across.1 = [Spot::Start, Spot::Centre, Spot::End][n.min(2)];
        }));
        Self { size, place: flow, sheet, width, height, wrap, side, beside }
    }

    pub fn show(&self, on: bool) {
        let sheet = on && app().text.is_spreadsheet();
        self.sheet.set_visible(sheet);
        self.size.set_visible(on);
        // Files keep such a table only in the line.
        self.place.set_visible(on && !sheet);
        let Some(picture) = app().text.picture().filter(|_| on) else { return };
        let value = |l: Length| Some(l as f64 / CENTIMETRE as f64);
        self.width.show(value(picture.width), "cm");
        self.height.show(value(picture.height), "cm");
        self.wrap.show(Some(match picture.float.map(|f| f.wrap) {
            None => 0,
            Some(Wrap::Around) => 1,
            Some(Wrap::Between) => 2,
            Some(Wrap::InFront) => 3,
            Some(Wrap::Behind) => 4,
        }));
        self.beside.set_visible(picture.float.is_some());
        self.side.show(match picture.float.map(|f| f.across.1) {
            Some(Spot::Start) => Some(0),
            Some(Spot::Centre) => Some(1),
            Some(Spot::End) => Some(2),
            _ => None,
        });
    }
}
