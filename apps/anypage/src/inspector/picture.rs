// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Size and place of the picture that is selected.

use libanyui_client as ui;
use libdocument::length::{part, points, Length, CENTIMETRE};
use libdocument::{Float, Object, Picture, Spot, Wrap};
use ui::Widget;

use super::parts::*;
use crate::app;
use crate::pointer::change_picture;

pub struct Panel {
    groups: [ui::View; 2],
    width: Number,
    height: Number,
    wrap: Choice,
    side: Choice,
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
        let place = group(page, "Text wrap");
        let wrap = choice(&row(&place), &WRAPS, 0, ROOM, |n| change_picture(|p| match n {
            0 => p.float = None,
            n => float(p).wrap = [Wrap::Around, Wrap::Between, Wrap::InFront, Wrap::Behind][(n - 1).min(3)],
        }));
        let line = row(&place);
        caption(&line, "Position");
        let side = choice(&line, &["Left", "Center", "Right"], CONTROL, CONTROL_W, |n| change_picture(|p| {
            float(p).across.1 = [Spot::Start, Spot::Centre, Spot::End][n.min(2)];
        }));
        Self { groups: [size, place], width, height, wrap, side }
    }

    pub fn show(&self, on: bool) {
        self.groups.iter().for_each(|g| g.set_visible(on));
        let a = app();
        let Some((address, at)) = a.view.chosen.as_ref().filter(|_| on) else { return };
        let Some(Object::Picture(picture)) = a.editor.paragraph(address).and_then(|p| p.object_at(*at)) else { return };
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
        self.side.show(match picture.float.map(|f| f.across.1) {
            Some(Spot::Start) => Some(0),
            Some(Spot::Centre) => Some(1),
            Some(Spot::End) => Some(2),
            _ => None,
        });
    }
}
