// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Typing, and moving with the keys. Commands with Ctrl are in [`crate::keys`].

use libanyui_client as ui;
use libdocument::edit::Step;
use libpages::{Key, Reaction};

use super::Writing;

impl Writing {
    pub(super) fn press(&mut self, e: Key) -> Reaction {
        let step = match (e.code, e.ctrl) {
            _ if e.alt => None,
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
            (ui::KEY_PAGE_UP, _) => Some(Step::PageUp),
            (ui::KEY_PAGE_DOWN, _) => Some(Step::PageDown),
            _ => None,
        };
        if let Some(step) = step {
            self.chosen = None;
            self.editor.go(step, e.shift, &self.layout, self.page);
            return self.moved();
        }
        match e.code {
            ui::KEY_BACKSPACE | ui::KEY_DELETE if self.chosen.is_some() => return Reaction::default(),
            ui::KEY_BACKSPACE | ui::KEY_DELETE if e.ctrl => self.editor.erase_word(e.code == ui::KEY_BACKSPACE),
            _ if e.ctrl => return Reaction::default(),
            ui::KEY_ENTER if e.shift => self.editor.insert("\u{2028}"),
            ui::KEY_ENTER => self.editor.enter(),
            ui::KEY_BACKSPACE => self.editor.backspace(),
            ui::KEY_DELETE => self.editor.delete(),
            ui::KEY_TAB => self.tab(e.shift),
            ui::KEY_ESCAPE => {
                // Out of a header or a note, back to the text.
                if self.editor.selection().caret.address.story != 0 {
                    self.go_to(self.page);
                }
                self.chosen = None;
                return self.moved();
            }
            _ => {
                let Some(letter) = e.letter.filter(|_| !e.alt) else { return Reaction::default() };
                self.chosen = None;
                let mut bytes = [0; 4];
                self.editor.insert(letter.encode_utf8(&mut bytes));
            }
        }
        self.changed()
    }

    fn tab(&mut self, back: bool) {
        let editor = &mut self.editor;
        if editor.next_cell(back) {
            return;
        }
        let begin = editor.selection().caret.at == 0 || !editor.selection().is_empty();
        match (editor.now().list.is_some() && begin, back) {
            (true, back) => editor.indent(if back { -1 } else { 1 }),
            (false, true) => editor.indent(-1),
            (false, false) => editor.insert("\t"),
        }
    }
}
