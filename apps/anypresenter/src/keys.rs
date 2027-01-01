// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Keys: a text that is open gets them first, then the slide or the list, then the menu.

use libanyui_client as ui;
use libdocument::edit::Step;
use libslides::desk::Stroke;
use libslides::length::POINT;
use ui::KeyEvent;

use crate::commands::{self, of_key, run};
use crate::{app, changed};

pub fn connect() {
    // Only the window listens, as every key comes here once.
    app().win.on_key_down(|e| {
        let a = app();
        let (board, list) = (a.board.pane.canvas.has_focus(), a.list.has_focus());
        let used = board && if a.desk.writing().is_some() { write(e) } else { on_slide(e) } || list && in_list(e);
        if used {
            app().board.wake();
            changed();
        } else if let Some(id) = of_key(e, board || list) {
            run(id);
        }
    });
}

fn write(e: &KeyEvent) -> bool {
    let desk = &mut app().desk;
    desk.lay(&mut app().supply);
    let step = match (e.keycode, e.ctrl()) {
        _ if e.alt() => None,
        (ui::KEY_LEFT, false) => Some(Step::Left),
        (ui::KEY_RIGHT, false) => Some(Step::Right),
        (ui::KEY_LEFT, true) => Some(Step::WordLeft),
        (ui::KEY_RIGHT, true) => Some(Step::WordRight),
        (ui::KEY_UP, false) => Some(Step::Up),
        (ui::KEY_DOWN, false) => Some(Step::Down),
        (ui::KEY_UP, true) => Some(Step::ParagraphUp),
        (ui::KEY_DOWN, true) => Some(Step::ParagraphDown),
        (ui::KEY_HOME, false) => Some(Step::LineStart),
        (ui::KEY_END, false) => Some(Step::LineEnd),
        (ui::KEY_HOME, true) => Some(Step::Start),
        (ui::KEY_END, true) => Some(Step::End),
        _ => None,
    };
    if let Some(step) = step {
        desk.step(step, e.shift());
        return true;
    }
    match e.keycode {
        ui::KEY_BACKSPACE if e.ctrl() => desk.write(Stroke::Other, |t| t.erase_word(true)),
        ui::KEY_DELETE if e.ctrl() => desk.write(Stroke::Other, |t| t.erase_word(false)),
        ui::KEY_PAGE_UP | ui::KEY_PAGE_DOWN => return on_slide(e),
        _ if e.ctrl() || e.alt() => return false,
        ui::KEY_ESCAPE => {
            let id = desk.writing().map(|w| w.shape);
            desk.choose(id.into_iter().collect());
        }
        ui::KEY_ENTER if e.shift() => desk.write(Stroke::Other, |t| t.insert("\u{2028}")),
        ui::KEY_ENTER => desk.write(Stroke::Other, |t| t.enter()),
        ui::KEY_BACKSPACE => desk.write(Stroke::Erase, |t| t.backspace()),
        ui::KEY_DELETE => desk.write(Stroke::Other, |t| t.delete()),
        // At the start of a line it changes the level, as everywhere in presentations.
        ui::KEY_TAB if e.shift() || desk.writing().is_some_and(|w| w.editor.selection().caret.at == 0 || !w.editor.selection().is_empty()) => {
            desk.indent(if e.shift() { -1 } else { 1 });
        }
        ui::KEY_TAB => desk.write(Stroke::Other, |t| t.insert("\t")),
        _ => {
            let Some(letter) = char::from_u32(e.char_code).filter(|c| !c.is_control()) else { return false };
            let mut bytes = [0; 4];
            let letter: &str = letter.encode_utf8(&mut bytes);
            // Each word is a step of its own.
            desk.write(if letter == " " { Stroke::Other } else { Stroke::Letter }, |t| t.insert(letter));
        }
    }
    true
}

fn on_slide(e: &KeyEvent) -> bool {
    let desk = &mut app().desk;
    if e.ctrl() || e.alt() {
        return false;
    }
    let chosen = !desk.chosen().is_empty() && desk.writing().is_none();
    let by = if e.shift() { 10 * POINT } else { POINT };
    match e.keycode {
        ui::KEY_LEFT if chosen => desk.nudge(-by, 0),
        ui::KEY_RIGHT if chosen => desk.nudge(by, 0),
        ui::KEY_UP if chosen => desk.nudge(0, -by),
        ui::KEY_DOWN if chosen => desk.nudge(0, by),
        ui::KEY_UP | ui::KEY_LEFT | ui::KEY_PAGE_UP => turn(-1),
        ui::KEY_DOWN | ui::KEY_RIGHT | ui::KEY_PAGE_DOWN => turn(1),
        ui::KEY_ESCAPE => desk.choose(Default::default()),
        ui::KEY_TAB => next(e.shift()),
        ui::KEY_ENTER | ui::KEY_F2 if chosen => {
            let id = desk.chosen()[desk.chosen().len() - 1];
            return desk.write_in(id);
        }
        _ => {
            // Typing begins in the chosen shape.
            let letter = char::from_u32(e.char_code).filter(|c| !c.is_control());
            let (Some(letter), [id]) = (letter, desk.chosen()) else { return false };
            let id = *id;
            if !desk.write_in(id) {
                return false;
            }
            let mut bytes = [0; 4];
            let letter: &str = letter.encode_utf8(&mut bytes);
            desk.write(Stroke::Letter, |t| t.insert(letter));
        }
    }
    true
}

/// The next shape, from the back to the front.
fn next(back: bool) {
    let desk = &mut app().desk;
    let Some(all) = desk.slide().map(|s| s.shapes.iter().filter(|s| !s.hidden).map(|s| s.id).collect::<alloc::vec::Vec<_>>()) else { return };
    if all.is_empty() {
        return;
    }
    let now = desk.chosen().last().and_then(|id| all.iter().position(|a| a == id));
    let new = match (now, back) {
        (Some(n), false) => (n + 1) % all.len(),
        (Some(n), true) => (n + all.len() - 1) % all.len(),
        (None, false) => 0,
        (None, true) => all.len() - 1,
    };
    desk.choose(alloc::vec![all[new]]);
}

fn turn(by: i32) {
    let a = app();
    let place = a.desk.place() as i32 + by;
    if place >= 0 {
        a.desk.go_to(place as usize);
        a.list.choose(Default::default());
    }
}

fn in_list(e: &KeyEvent) -> bool {
    if e.ctrl() || e.alt() {
        return false;
    }
    let last = app().desk.deck().slides.len() as i32;
    match e.keycode {
        ui::KEY_UP | ui::KEY_LEFT => turn(-1),
        ui::KEY_DOWN | ui::KEY_RIGHT => turn(1),
        ui::KEY_PAGE_UP => turn(-4),
        ui::KEY_PAGE_DOWN => turn(4),
        ui::KEY_HOME => turn(-(app().desk.place() as i32)),
        ui::KEY_END => turn(last - 1 - app().desk.place() as i32),
        ui::KEY_ENTER => run(commands::NEW_SLIDE),
        _ => return false,
    }
    true
}
