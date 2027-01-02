// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! New text boxes, shapes and pictures on the slide.

use anyos_std::i18n::tf;
use libanyui_client as ui;
use libslides::length::INCH;
use libslides::{Anchor, Fill, Fit, Ink, Kind, Length, Line, Outline, Place, RoleKind, Shape, Slot, Text, Tip};
use ui::Widget;

use crate::dialogs::complain;
use crate::{app, changed};

/// Shapes of the menu: the name of the outline and the one for the user. Names that
/// begin with a dash are lines.
pub const SHAPES: [(&str, &str); 14] = [
    ("rect", "Rectangle"), ("roundRect", "Rounded Rectangle"), ("ellipse", "Ellipse"), ("triangle", "Triangle"), ("diamond", "Diamond"),
    ("hexagon", "Hexagon"), ("star5", "Five-pointed Star"), ("heart", "Heart"), ("cloud", "Cloud"), ("rightArrow", "Arrow Right"),
    ("leftRightArrow", "Double Arrow"), ("wedgeRoundRectCallout", "Speech Bubble"), ("-line", "Straight Line"), ("-arrow", "Arrow"),
];

/// Bytes of a picture that can be inserted.
const LARGEST: usize = 64 << 20;

pub fn text_box() {
    let a = app();
    let place = a.desk.middle(INCH * 4, INCH / 2);
    let mut shape = Shape::text_box(place, "");
    if let Some(text) = &mut shape.text {
        text.fit = Some(Fit::Grow);
    }
    a.desk.insert(alloc::vec![shape]);
    if let Some(id) = a.desk.chosen().first().copied() {
        a.desk.write_in(id);
    }
}

pub fn shape(number: usize) {
    let Some((name, _)) = SHAPES.get(number) else { return };
    let desk = &mut app().desk;
    let accent = Ink::theme(Slot::Accent1);
    let shape = if name.starts_with('-') {
        let end = if *name == "-arrow" { Tip::Triangle } else { Tip::None };
        Shape {
            place: Some(desk.middle(INCH * 3, 0)),
            kind: Kind::Line(Outline::named("line")),
            line: Some(Line { ink: Some(accent), width: 28_575, end, ..Default::default() }),
            ..Default::default()
        }
    } else {
        let wide = matches!(*name, "rect" | "roundRect" | "rightArrow" | "leftRightArrow" | "wedgeRoundRectCallout" | "cloud");
        let mut text = Text::new("");
        text.anchor = Some(Anchor::Middle);
        let mut levels = libslides::Levels::default();
        for level in &mut levels {
            level.letters.colour = Some(Ink::theme(Slot::Ground).to_text());
            level.para.align = Some(libdocument::Align::Centre);
        }
        text.levels = Some(levels.into());
        Shape {
            place: Some(desk.middle(if wide { INCH * 5 / 2 } else { INCH * 3 / 2 }, INCH * 3 / 2)),
            kind: Kind::Form(Outline::named(name)),
            fill: Some(Fill::Even(accent)),
            text: Some(text),
            ..Default::default()
        }
    };
    desk.insert(alloc::vec![shape]);
}

/// An empty placeholder for a picture is the only chosen shape.
pub fn wants_picture() -> bool {
    let desk = &app().desk;
    desk.chosen().len() == 1 && desk.first().is_some_and(|s| is_open(s))
}

fn is_open(shape: &Shape) -> bool {
    matches!(shape.kind, Kind::Form(_)) && shape.role.is_some_and(|r| r.kind == RoleKind::Picture)
}

/// The largest area with these proportions in the middle of another one.
fn inside(room: Place, w: Length, h: Length) -> Place {
    let part = (room.area.w as f64 / w.max(1) as f64).min(room.area.h as f64 / h.max(1) as f64);
    let (w, h) = ((w as f64 * part) as Length, (h as f64 * part) as Length);
    Place::new(room.area.x + (room.area.w - w) / 2, room.area.y + (room.area.h - h) / 2, w, h)
}

pub fn picture() {
    let panel = ui::FilePanel { owner: app().win.id(), files: true, kinds: "png,jpg,jpeg,gif,bmp", ..Default::default() };
    let chosen = panel.run().pop();
    app().focus();
    let Some(path) = chosen else { return };
    let data = anyos_std::fs::read_to_vec(&path).unwrap_or_default();
    let known = libtypeset::decode::kind(&data).filter(|_| data.len() <= LARGEST);
    let Some((kind, width, height)) = known else {
        return complain(&tf("{} is no picture that can be inserted.", &[&anyos_std::path::basename(&path)]));
    };
    let desk = &mut app().desk;
    let media = desk.add_media(kind, data);
    let picture = Kind::Picture { media, crop: [0; 4], outline: Outline::default() };
    // At 96 pixels to the inch, but never larger than most of the slide.
    let (w, h) = (width as Length * INCH / 96, height as Length * INCH / 96);
    let (all_w, all_h) = (desk.deck().width, desk.deck().height);
    let room = desk.first().filter(|s| is_open(s)).and_then(|s| desk.whole(s)).map(|w| w.place);
    match room {
        Some(room) => desk.change_shapes(|shape| {
            (shape.kind, shape.place, shape.text) = (picture.clone(), Some(inside(room, w, h)), None);
        }),
        None => {
            let most = Place::new(all_w / 10, all_h / 10, all_w * 8 / 10, all_h * 8 / 10);
            let place = if w > most.area.w || h > most.area.h { inside(most, w, h) } else { desk.middle(w, h) };
            desk.insert(alloc::vec![Shape { place: Some(place), kind: picture, ..Default::default() }]);
        }
    }
    changed();
}
