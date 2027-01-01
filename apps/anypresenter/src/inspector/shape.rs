// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Colours, line, shadow, size and place of shapes.

use libanyui_client as ui;
use libinspector::*;
use libslides::length::{CENTIMETRE, POINT};
use libslides::{Fill, Ink, Kind, Length, Line, Shadow, Shape, TURN};

use super::with;
use crate::app;
use crate::commands as c;

const DEGREE: f64 = 60_000.;

pub struct Panel {
    groups: [ui::View; 3],
    fill_row: ui::View,
    fill: Well,
    line: Well,
    width: Number,
    shadow: Switch,
    places: [Number; 4],
    turn: Number,
}

fn soft() -> Shadow {
    Shadow { ink: Ink::rgb(0).clear(90), blur: 8 * POINT, away: 4 * POINT, turn: TURN / 8 }
}

/// Changes the line of the chosen shapes, from the one that is seen.
fn change_line(change: impl Fn(&mut Line)) {
    with(|desk| {
        let now = desk.first().and_then(|s| desk.whole(s)).map(|w| w.line).unwrap_or_default();
        desk.change_shapes(|shape| {
            let mut line = shape.line.clone().unwrap_or_else(|| now.clone());
            change(&mut line);
            shape.line = Some(line);
        });
    });
}

impl Panel {
    pub fn new(body: &ui::View) -> Self {
        let looks = group(body, "Shape");
        let fill_row = row(&looks);
        caption(&fill_row, "Fill");
        let fill = well(&fill_row, "Fill", ui::Palette::Strong, |rgb| with(|d| d.change_shapes(|s| s.fill = Some(Fill::Even(Ink::rgb(rgb))))));
        cross(&fill_row, "No Color", || with(|d| d.change_shapes(|s| s.fill = Some(Fill::None))));
        let own = row(&looks);
        caption(&own, "Outline");
        let line = well(&own, "Outline", ui::Palette::Strong, |rgb| change_line(|l| l.ink = Some(Ink::rgb(rgb))));
        cross(&own, "No Color", || change_line(|l| l.ink = None));
        let own = row(&looks);
        caption(&own, "Line width");
        let width = number(&own, CONTROL, CONTROL_W, |v| change_line(|l| l.width = (v.clamp(0.25, 100.) * POINT as f64) as Length));
        let shadow = switch(&looks, "Shadow", |on| with(|d| d.change_shapes(|s| s.shadow = Some(on.then(soft)))));

        let order = group(body, "Arrange");
        let line_up = row(&order);
        for (n, (glyph, tip, id)) in [
            ("layout-align-left", "Align Left Edges", c::ALIGN_LEFT), ("layout-align-center", "Align Centers", c::ALIGN_CENTRE),
            ("layout-align-right", "Align Right Edges", c::ALIGN_RIGHT), ("layout-align-top", "Align Top Edges", c::ALIGN_TOP),
            ("layout-align-middle", "Align Middles", c::ALIGN_MIDDLE), ("layout-align-bottom", "Align Bottom Edges", c::ALIGN_BOTTOM),
        ].into_iter().enumerate() {
            action(&line_up, n as i32 * 36, glyph, tip, id);
        }
        let line_up = row(&order);
        for (n, (glyph, tip, id)) in [
            ("stack-front", "Bring to Front", c::FRONT), ("stack-forward", "Bring Forward", c::FORWARD), ("stack-backward", "Send Backward", c::BACKWARD),
            ("stack-back", "Send to Back", c::BACK), ("layout-distribute-vertical", "Distribute Horizontally", c::SPREAD_ACROSS),
            ("layout-distribute-horizontal", "Distribute Vertically", c::SPREAD_DOWN),
        ].into_iter().enumerate() {
            action(&line_up, n as i32 * 36, glyph, tip, id);
        }

        let place = group(body, "Size and position");
        let places = [("Width", 0), ("Height", 1), ("From the left", 2), ("From the top", 3)].map(|(name, which)| {
            let own = row(&place);
            caption(&own, name);
            number(&own, CONTROL, CONTROL_W, move |v| with(|desk| desk.change_places(|p| {
                let value = (v.clamp(-200., 200.) * CENTIMETRE as f64) as Length;
                match which {
                    0 => p.area.w = value.max(0),
                    1 => p.area.h = value.max(0),
                    2 => p.area.x = value,
                    _ => p.area.y = value,
                }
            })))
        });
        let own = row(&place);
        caption(&own, "Rotation");
        let turn = number(&own, CONTROL, CONTROL_W, |v| with(|desk| desk.change_places(|p| p.turn = (v.clamp(-3600., 3600.) * DEGREE) as i32)));
        Self { groups: [looks, order, place], fill_row, fill, line, width, shadow, places, turn }
    }

    pub fn show(&self, shape: Option<&Shape>) {
        self.groups.iter().for_each(|g| g.set_visible(shape.is_some()));
        let Some((shape, whole)) = shape.and_then(|s| Some((s, app().desk.whole(s)?))) else { return };
        self.fill_row.set_visible(matches!(shape.kind, Kind::Form(_)));
        let fill = match &whole.fill {
            Fill::Even(ink) => Some(ink.resolve(&whole.theme)),
            Fill::Gradient(g) => g.stops.first().map(|s| s.1.resolve(&whole.theme)),
            _ => None,
        };
        for (well, colour) in [(&self.fill, fill), (&self.line, whole.line.ink.map(|ink| ink.resolve(&whole.theme)))] {
            match colour {
                Some(colour) => well.show(colour),
                None => well.show_none(),
            }
        }
        self.width.show(whole.line.ink.map(|_| whole.line.width as f64 / POINT as f64), "pt");
        self.shadow.show(whole.shadow.is_some());
        let area = whole.place.area;
        for (field, value) in self.places.iter().zip([area.w, area.h, area.x, area.y]) {
            field.show(Some(value as f64 / CENTIMETRE as f64), "cm");
        }
        self.turn.show(Some(whole.place.turn as f64 / DEGREE), "°");
    }
}
