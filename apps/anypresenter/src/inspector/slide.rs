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
use libslides::{templates, Fill, Ink, LayoutId};

use super::with;
use crate::app;

pub struct Panel {
    layout: Choice,
    /// What the entries of the list stand for, and their names.
    layouts: RefCell<(Vec<LayoutId>, Vec<String>)>,
    template: Choice,
    ground: Well,
    skip: Switch,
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
        Self { layout, layouts: RefCell::default(), template, ground, skip }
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
    }
}
