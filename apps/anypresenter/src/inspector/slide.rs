// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Layout, template and ground of the slides.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libinspector::*;
use libslides::whole::Sheet;
use libslides::{templates, Effect, Fill, Ink, LayoutId, Way};

use super::with;
use crate::app;

const EFFECTS: [(&str, Effect); 8] = [
    ("No transition", Effect::None),
    ("Fade over", Effect::Fade { black: false }),
    ("Fade through black", Effect::Fade { black: true }),
    ("Push away", Effect::Push(Way::Left)),
    ("Wipe over", Effect::Wipe(Way::Left)),
    ("Slide over the old one", Effect::Cover(Way::Left)),
    ("Pull the old one away", Effect::Uncover(Way::Left)),
    ("Grow", Effect::Zoom),
];
pub const WAYS: [(&str, Way); 4] = [("To the left", Way::Left), ("To the right", Way::Right), ("Upwards", Way::Up), ("Downwards", Way::Down)];
/// Seconds that a transition or the time of a slide may take.
const LONGEST: f64 = 3600.;

pub struct Panel {
    layout: Choice,
    /// What the entries of the list stand for, and their names.
    layouts: RefCell<(Vec<LayoutId>, Vec<String>)>,
    template: Choice,
    ground: Well,
    skip: Switch,
    effect: Choice,
    way: Choice,
    time: Number,
    click: Switch,
    itself: Switch,
    after: Number,
}

pub fn milliseconds(seconds: f64) -> u32 {
    (seconds.clamp(0., LONGEST) * 1000. + 0.5) as u32
}

/// Changes how the chosen slides come in and go on.
fn change(set: impl Fn(&mut libslides::Transition)) {
    let places = chosen();
    with(|desk| desk.set_change(&places, set));
}

/// The numbers of the chosen slides.
fn chosen() -> Vec<usize> {
    app().list.places(&app().desk)
}

impl Panel {
    pub fn new(body: &ui::View) -> Self {
        let own = group(body, "Layout");
        let layout = choice(&row(&own), &[], 0, ROOM, |n| {
            let id = app().inspector.slide.layouts.borrow().0.get(n).copied();
            if let Some(id) = id {
                let places = chosen();
                with(|desk| desk.set_layout(&places, id));
            }
        });
        let own = group(body, "Template for all slides");
        let template = choice(&row(&own), &templates::NAMES, 0, ROOM, |n| {
            if n < templates::NAMES.len() {
                with(|desk| desk.set_template(n));
            }
        });
        let own = group(body, "Slide");
        let line = row(&own);
        caption(&line, "Background");
        let ground = well(&line, "Background", ui::Palette::Light, |rgb| with(|desk| desk.change_slide(|s| s.ground = Some(Fill::Even(Ink::rgb(rgb))))));
        cross(&line, "As in the template", || with(|desk| desk.change_slide(|s| s.ground = None)));
        let skip = switch(&own, "Skip in the show", |on| {
            let places = chosen();
            let differs = app().desk.slide().is_some_and(|s| s.hidden != on);
            if differs {
                with(|desk| desk.hide_slides(&places));
            }
        });
        let own = group(body, "Transition");
        let effect = choice(&row(&own), &EFFECTS.map(|e| e.0), 0, ROOM, |n| {
            if let Some((_, effect)) = EFFECTS.get(n) {
                change(|c| c.effect = effect.towards(c.effect.way().unwrap_or_default()));
            }
        });
        let line = row(&own);
        caption(&line, "Direction");
        let way = choice(&line, &WAYS.map(|w| w.0), CONTROL, CONTROL_W, |n| {
            if let Some((_, way)) = WAYS.get(n) {
                change(|c| c.effect = c.effect.towards(*way));
            }
        });
        let line = row(&own);
        caption(&line, "Duration");
        let time = number(&line, CONTROL, CONTROL_W, |seconds| change(|c| c.time = milliseconds(seconds)));
        let own = group(body, "Next slide");
        let click = switch(&own, "With a click", |on| change(|c| c.on_click = on));
        let itself = switch(&own, "By itself", |on| change(|c| c.after = on.then_some(c.after.unwrap_or(5000))));
        let line = row(&own);
        caption(&line, "After");
        let after = number(&line, CONTROL, CONTROL_W, |seconds| change(|c| c.after = Some(milliseconds(seconds))));
        Self { layout, layouts: RefCell::default(), template, ground, skip, effect, way, time, click, itself, after }
    }

    pub fn show(&self) {
        let desk = &app().desk;
        let (deck, Some(slide)) = (desk.deck(), desk.slide()) else { return };
        let several = deck.masters.len() > 1;
        let all = deck.masters.iter().enumerate().flat_map(|(m, master)| master.layouts.iter().enumerate().map(move |(n, layout)| {
            let name = t(&layout.name).replace('|', " ");
            (LayoutId { master: m, layout: n }, if several { alloc::format!("{}: {name}", master.name) } else { name })
        }));
        let new: (Vec<LayoutId>, Vec<String>) = all.unzip();
        if *self.layouts.borrow() != new {
            self.layout.set_items(&new.1.join("|"));
            self.layouts.replace(new);
        }
        self.layout.show(self.layouts.borrow().0.iter().position(|l| *l == slide.layout));
        // A file of another program has a look of its own.
        let name = deck.master(slide.layout).map(|m| m.name.as_str());
        self.template.show(templates::NAMES.iter().position(|n| Some(*n) == name));
        let sheet = Sheet::Slide(slide);
        let theme = deck.theme(sheet);
        self.ground.show(match deck.ground(sheet) {
            Fill::Even(ink) => ink.resolve(&theme),
            Fill::Gradient(g) => g.stops.first().map_or(0xFF_FFFF, |s| s.1.resolve(&theme)),
            _ => 0xFF_FFFF,
        });
        self.skip.show(slide.hidden);
        let how = slide.change;
        let same = |e: &(&str, Effect)| e.1 == how.effect.towards(Way::Left);
        self.effect.show(EFFECTS.iter().position(same));
        self.way.show(how.effect.way().and_then(|way| WAYS.iter().position(|w| w.1 == way)));
        self.time.show((how.effect != Effect::None).then_some(how.time as f64 / 1000.), "s");
        self.click.show(how.on_click);
        self.itself.show(how.after.is_some());
        self.after.show(how.after.map(|after| after as f64 / 1000.), "s");
    }
}
