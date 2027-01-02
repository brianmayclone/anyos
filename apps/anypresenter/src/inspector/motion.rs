// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! How a shape comes and goes in the show.

use libanyui_client as ui;
use libinspector::*;
use libslides::{Build, Effect, Part, Start, Way};

use super::slide::{milliseconds, WAYS};
use super::with;
use crate::app;

const NAMES: [(&str, Option<Effect>); 6] = [
    ("No animation", None),
    ("At once", Some(Effect::None)),
    ("Fade", Some(Effect::Fade { black: false })),
    ("Fly", Some(Effect::Fly(Way::Left))),
    ("Wipe over", Some(Effect::Wipe(Way::Left))),
    ("Grow", Some(Effect::Zoom)),
];
const STARTS: [(&str, Start); 3] = [("With a click", Start::Click), ("With the one before", Start::With), ("After the one before", Start::After)];

struct Group {
    part: Part,
    view: ui::View,
    effect: Choice,
    /// Seen only if there is an animation.
    more: [ui::View; 4],
    way: Choice,
    start: Choice,
    time: Number,
    delay: Number,
}

pub struct Panel([Group; 2]);

/// The animation of the last chosen shape.
fn own(part: Part) -> Option<Build> {
    let (desk, shape) = (&app().desk, app().desk.first()?.id);
    desk.slide()?.builds.iter().find(|b| b.shape == shape && b.part == part && b.paragraph.is_none()).cloned()
}

impl Group {
    fn new(body: &ui::View, title: &str, part: Part) -> Self {
        let view = group(body, title);
        let effect = choice(&row(&view), &NAMES.map(|n| n.0), 0, ROOM, move |n| {
            if let Some((_, effect)) = NAMES.get(n) {
                let way = own(part).and_then(|b| b.effect.way()).unwrap_or_default();
                with(|desk| desk.set_build(part, effect.map(|e| e.towards(way))));
            }
        });
        let more = [(); 4].map(|_| row(&view));
        caption(&more[0], "Direction");
        let way = choice(&more[0], &WAYS.map(|w| w.0), CONTROL, CONTROL_W, move |n| {
            if let Some((_, way)) = WAYS.get(n) {
                with(|desk| desk.change_builds(part, |b| b.effect = b.effect.towards(*way)));
            }
        });
        let start = choice(&more[1], &STARTS.map(|s| s.0), 0, ROOM, move |n| {
            if let Some((_, start)) = STARTS.get(n) {
                with(|desk| desk.change_builds(part, |b| b.start = *start));
            }
        });
        caption(&more[2], "Duration");
        let time = number(&more[2], CONTROL, CONTROL_W, move |s| with(|desk| desk.change_builds(part, |b| b.time = milliseconds(s))));
        caption(&more[3], "Delay");
        let delay = number(&more[3], CONTROL, CONTROL_W, move |s| with(|desk| desk.change_builds(part, |b| b.delay = milliseconds(s))));
        Self { part, view, effect, more, way, start, time, delay }
    }

    fn show(&self, any: bool) {
        self.view.set_visible(any);
        let build = own(self.part);
        let now = build.as_ref().map(|b| b.effect.towards(Way::Left));
        self.effect.show(NAMES.iter().position(|n| n.1 == now));
        let way = build.as_ref().and_then(|b| b.effect.way());
        self.more[0].set_visible(way.is_some());
        self.more[1..].iter().for_each(|row| row.set_visible(build.is_some()));
        self.way.show(way.and_then(|way| WAYS.iter().position(|w| w.1 == way)));
        self.start.show(build.as_ref().and_then(|b| STARTS.iter().position(|s| s.1 == b.start)));
        self.time.show(build.as_ref().map(|b| b.time as f64 / 1000.), "s");
        self.delay.show(build.as_ref().map(|b| b.delay as f64 / 1000.), "s");
    }
}

impl Panel {
    pub fn new(body: &ui::View) -> Self {
        Self([Group::new(body, "Appears in the show", Part::In), Group::new(body, "Leaves in the show", Part::Out)])
    }

    pub fn show(&self, any: bool) {
        self.0.iter().for_each(|g| g.show(any));
    }
}
