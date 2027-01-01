// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What the search bar does in the document.

use alloc::string::String;
use libanyui_client::{FindStep, Finds, FIND_CASE, FIND_WORD};
use libdocument::edit::{Place, Search};

use crate::{app, changed, moved};

pub struct Finder;

fn search(text: &str, flags: u32) -> Search {
    Search { text: String::from(text), case: flags & FIND_CASE != 0, words: flags & FIND_WORD != 0 }
}

impl Finds for Finder {
    fn focus(&self) {
        app().focus();
    }

    fn selected_text(&self) -> String {
        app().text.editor.text()
    }

    fn find(&self, text: &str, flags: u32, step: FindStep) -> (u32, u32) {
        if text.is_empty() {
            return (0, 0);
        }
        let search = search(text, flags);
        let editor = &mut app().text.editor;
        match step {
            FindStep::Stay => {}
            FindStep::Here => {
                // The match that is selected may go on with another letter.
                let start = editor.selection().ends().0.clone();
                editor.place(start, false);
                editor.find_next(&search, false);
            }
            FindStep::Next | FindStep::Previous => {
                editor.find_next(&search, matches!(step, FindStep::Previous));
            }
        }
        if !matches!(step, FindStep::Stay) {
            app().text.chosen = None;
            moved();
        }
        let editor = &app().text.editor;
        let all = editor.find(&search);
        let (start, end) = editor.selection().ends();
        let number = all.iter().position(|(address, range)| *start == Place::new(address.clone(), range.start) && end.at == range.end);
        (number.map_or(0, |n| n as u32 + 1), all.len() as u32)
    }

    fn replace(&self, text: &str, flags: u32, with: &str, all: bool) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let editor = &mut app().text.editor;
        let before = editor.version();
        let search = search(text, flags);
        let count = if all {
            editor.replace_all(&search, with) as u32
        } else {
            editor.replace(&search, with);
            (editor.version() != before) as u32
        };
        changed();
        count
    }
}
