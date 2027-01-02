// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Small pictures of all slides on the left: go to one, choose several, move them.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libpages::pixels::{blend, copy, fill, frame_box};
use libpages::Pane;
use libslides::{Deck, Desk, Master, Slide};
use libtypeset::slides::Slides;

use crate::commands::{self as c, run};
use crate::{app, changed, paint};

/// Points of the window.
pub const WIDTH: u32 = 208;
const THUMB: f64 = 148.;
const LEFT: f64 = 36.;
const GAP: f64 = 14.;

struct Thumb {
    slide: Rc<Slide>,
    master: Option<Rc<Master>>,
    place: usize,
    size: (usize, usize),
    pixels: Vec<u32>,
}

pub struct List {
    pub pane: Pane,
    wanted: bool,
    room: bool,
    /// Numbers of the chosen slides. The one that is shown always counts.
    chosen: Vec<u32>,
    thumbs: BTreeMap<u32, Thumb>,
    pub dirty: bool,
    /// The slide that was last brought into view.
    seen: u32,
    /// Where the button went down, where the pointer is, and whether it moved.
    drag: Option<(i32, i32, bool)>,
    /// Becomes the only chosen one when the button goes up without a move.
    single: Option<usize>,
}

impl List {
    pub fn new(win: &ui::Window) -> Self {
        let pane = Pane::new();
        pane.scroll.set_dock(ui::DOCK_LEFT);
        pane.scroll.set_size(WIDTH, 300);
        pane.scroll.set_color(ui::theme::colors().sidebar_bg);
        win.add(&pane.scroll);
        Self { pane, wanted: true, room: true, chosen: Vec::new(), thumbs: BTreeMap::new(), dirty: true, seen: 0, drag: None, single: None }
    }

    pub fn theme_changed(&mut self) {
        self.pane.scroll.set_color(ui::theme::colors().sidebar_bg);
        self.dirty = true;
    }

    pub fn toggle(&mut self) {
        self.wanted = !self.wanted;
        self.fit(self.room);
    }

    pub fn fit(&mut self, room: bool) {
        self.room = room;
        self.pane.scroll.set_visible(self.wanted && room);
        self.dirty = true;
    }

    pub fn has_focus(&self) -> bool {
        self.pane.canvas.has_focus()
    }

    /// Places of the chosen slides, rising.
    pub fn places(&self, desk: &Desk) -> Vec<usize> {
        let now = desk.place();
        let all = desk.deck().slides.iter().enumerate();
        if !desk.deck().slides.get(now).is_some_and(|s| self.chosen.contains(&s.id)) {
            return alloc::vec![now];
        }
        all.filter(|(_, s)| self.chosen.contains(&s.id)).map(|(n, _)| n).collect()
    }

    pub fn choose(&mut self, chosen: Vec<u32>) {
        self.chosen = chosen;
        self.dirty = true;
    }

    fn step(deck: &Deck) -> (f64, f64) {
        let high = THUMB * deck.height as f64 / deck.width.max(1) as f64;
        (high, high + GAP)
    }

    /// In front of which slide something is dropped.
    fn target(&self, desk: &Desk, y: i32) -> usize {
        let (high, step) = Self::step(desk.deck());
        (((y as f64 - GAP - high / 2.) / step + 1.).max(0.) as usize).min(desk.deck().slides.len())
    }

    /// One picture is made for each call, so that the window never waits.
    pub fn draw(&mut self, desk: &Desk, supply: &mut Slides) {
        if !self.wanted || !self.room {
            return;
        }
        let deck = desk.deck();
        let (high, step) = Self::step(deck);
        self.dirty |= self.pane.follow((WIDTH - 12, (GAP + step * deck.slides.len() as f64) as u32));
        let now = desk.slide().map_or(0, |s| s.id);
        if self.seen != now {
            self.seen = now;
            self.dirty = true;
            let (top, seen) = (GAP + step * desk.place() as f64, self.pane.seen.1 as f64);
            let y = self.pane.offset().1 as f64;
            if top < y || top + high > y + seen {
                self.pane.scroll_to(0, (top - seen / 3.) as i32);
            }
        }
        let s = ui::theme::get_scale_factor().max(100) as f64 / 100.;
        let size = (((THUMB * s) as usize).max(1), ((high * s) as usize).max(1));
        let y = self.pane.offset().1 as f64;
        let first = ((y - GAP) / step).max(0.) as usize;
        let last = (((y + self.pane.seen.1 as f64) / step) as usize + 1).min(deck.slides.len());
        for place in first.min(last)..last {
            let slide = &deck.slides[place];
            let master = deck.master(slide.layout);
            let fresh = self.thumbs.get(&slide.id).is_some_and(|t| {
                Rc::ptr_eq(&t.slide, slide) && t.place == place && t.size == size && match (&t.master, master) {
                    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
            });
            if !fresh {
                let (w, h, pixels) = paint::fitted(deck, place, supply, size.0, size.1, true, &|_| false);
                debug_assert!(w <= size.0 && h <= size.1);
                let mut exact = alloc::vec![0xFFFF_FFFFu32; size.0 * size.1];
                copy(&mut exact, size, &pixels, w, h, 0, 0);
                self.thumbs.insert(slide.id, Thumb { slide: slide.clone(), master: master.cloned(), place, size, pixels: exact });
                self.dirty = true;
                break;
            }
        }
        if self.thumbs.len() > deck.slides.len() + 20 {
            self.thumbs.retain(|id, _| deck.place_of(*id).is_some());
        }
        let all = self.pane.pixels();
        if !core::mem::take(&mut self.dirty) || all.0 == 0 || all.1 == 0 {
            return;
        }
        let tc = ui::theme::colors();
        let ground = tc.sidebar_bg | 0xFF00_0000;
        let mut frame = alloc::vec![ground; all.0 * all.1];
        let chosen = self.places(desk);
        let at = |place: usize| (((LEFT) * s) as i32, ((GAP + step * place as f64 - y) * s) as i32);
        for place in first.min(last)..last {
            let (x, y) = at(place);
            let (r, b) = (x + size.0 as i32, y + size.1 as i32);
            if chosen.contains(&place) {
                let room = (5. * s) as i32;
                fill(&mut frame, all, [(4. * s) as i32, y - room, r + room, b + room], tc.accent, if self.has_focus() { 90 } else { 55 });
            }
            match self.thumbs.get(&deck.slides[place].id) {
                // One that is a little out of date is better than none.
                Some(t) if t.size == size => copy(&mut frame, all, &t.pixels, size.0, size.1, x, y),
                _ => fill(&mut frame, all, [x, y, r, b], 0xFF_FFFF, 255),
            }
            if deck.slides[place].hidden {
                fill(&mut frame, all, [x, y, r, b], tc.sidebar_bg, 150);
            }
            frame_box(&mut frame, all, [x - 1, y - 1, r + 1, b + 1], blend(ground, tc.text, 70), 1);
        }
        if let Some((_, to, true)) = self.drag {
            let y = at(self.target(desk, to)).1 - (GAP / 2. * s) as i32;
            fill(&mut frame, all, [(8. * s) as i32, y - s as i32, all.0 as i32 - (8. * s) as i32, y + s as i32 + 1], tc.accent, 255);
        }
        self.pane.canvas.copy_pixels_from(&frame);
        for place in first.min(last)..last {
            let (_, y) = at(place);
            let text = format!("{}", place + 1);
            let left = LEFT - 10. - text.len() as f64 * 7.;
            let colour = if deck.slides[place].hidden { tc.text_secondary } else { tc.text };
            self.pane.canvas.draw_text((left.max(2.) * s) as i32, y, colour, 0, (12. * s) as u16, &text);
        }
    }
}

const ITEMS: [(u32, &str); 8] = [
    (c::NEW_SLIDE, "New Slide"), (c::DUPLICATE, "Duplicate"), (c::CUT, "Cut"), (c::COPY, "Copy"), (c::PASTE, "Paste"),
    (c::HIDE, "Skip or Show Slide"), (0, "-"), (c::DELETE, "Delete"),
];

pub fn connect() {
    let list = &app().list;
    let menu = ui::ContextMenu::new(&ITEMS.map(|(id, name)| if id == 0 { name } else { t(name) }).join("|"));
    menu.on_item_click(|e| {
        if let Some((id, _)) = ITEMS.get(e.index as usize).filter(|i| i.0 != 0) {
            app().list.pane.canvas.focus();
            run(*id);
        }
    });
    app().win.add(&menu);
    list.pane.canvas.set_context_menu(&menu);
    list.pane.scroll.on_scroll(|_| {
        let list = &mut app().list;
        list.dirty |= list.pane.stick();
    });
    list.pane.canvas.on_mouse_down(|_, y, button| down(y, button));
    list.pane.canvas.on_mouse_move(|_, y| {
        let list = &mut app().list;
        let (all, seen) = (list.pane.offset().1, list.pane.seen.1 as i32);
        let Some(drag) = &mut list.drag else { return };
        drag.1 = y + all;
        drag.2 |= (drag.1 - drag.0).abs() > 6;
        list.dirty = true;
        // At the edge the others come into view.
        if drag.2 && (y < 16 || y > seen - 16) {
            list.pane.scroll_to(0, all + if y < 16 { -24 } else { 24 });
        }
    });
    list.pane.canvas.on_mouse_up(|_, _, _| {
        let a = app();
        let single = a.list.single.take();
        let Some((_, y, moved)) = a.list.drag.take() else { return };
        if moved {
            let (places, to) = (a.list.places(&a.desk), a.list.target(&a.desk, y));
            a.desk.move_slides(&places, to);
        } else if let Some(place) = single {
            a.list.chosen = a.desk.deck().slides.get(place).map(|s| s.id).into_iter().collect();
        }
        changed();
    });
}

fn down(y: i32, button: u32) {
    let a = app();
    a.inspector.finish();
    a.list.pane.canvas.focus();
    let (_, step) = List::step(a.desk.deck());
    let y = y + a.list.pane.offset().1;
    let place = ((y as f64 - GAP / 2.) / step).max(0.) as usize;
    let Some(id) = a.desk.deck().slides.get(place).map(|s| s.id) else { return };
    let mut chosen: Vec<u32> = a.list.places(&a.desk).iter().map(|p| a.desk.deck().slides[*p].id).collect();
    a.list.single = None;
    let keys = ui::get_modifiers();
    if button > 1 {
        // The menu is for what is chosen.
        if !chosen.contains(&id) {
            chosen = alloc::vec![id];
            a.desk.go_to(place);
        }
    } else if keys & ui::MOD_CTRL != 0 {
        if chosen.contains(&id) && chosen.len() > 1 {
            chosen.retain(|c| *c != id);
            if let Some(next) = a.desk.deck().place_of(chosen[0]).filter(|_| a.desk.place() == place) {
                a.desk.go_to(next);
            }
        } else if !chosen.contains(&id) {
            chosen.push(id);
        }
    } else if keys & ui::MOD_SHIFT != 0 {
        let now = a.desk.place();
        chosen = a.desk.deck().slides[place.min(now)..place.max(now) + 1].iter().map(|s| s.id).collect();
    } else {
        // Perhaps all of them are about to be moved.
        if chosen.len() > 1 && chosen.contains(&id) { a.list.single = Some(place) } else { chosen = alloc::vec![id] }
        a.desk.go_to(place);
    }
    a.list.chosen = chosen;
    if button == 1 {
        a.list.drag = Some((y, y, false));
    }
    changed();
}
