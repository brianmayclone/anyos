// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Copies shapes, slides and text. Other programs get the text of them.

use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as ui;
use libslides::desk::{Clip, Stroke};
use libslides::length::INCH;
use libslides::{text, Block, Deck, Slide};

use crate::{app, insert};

enum Copied {
    Shapes(Clip),
    Text(Vec<Block>),
    /// Only for the presentation that they come from, as they need its masters.
    Slides(Vec<Slide>),
}

/// What was copied here, with the number that the clipboard had then.
static mut COPIED: Option<(u32, Copied)> = None;

/// The clipboard refuses longer plain text.
const LONGEST: usize = 1 << 16;

/// Slides of another presentation cannot be pasted into this one.
#[allow(static_mut_refs)]
pub fn forget_slides() {
    unsafe {
        if matches!(COPIED, Some((_, Copied::Slides(_)))) {
            COPIED = None;
        }
    }
}

fn words(slides: &[Slide]) -> String {
    let texts = slides.iter().flat_map(|s| s.shapes.iter()).filter_map(|s| s.text.as_ref()).filter(|t| !t.is_empty());
    texts.map(|t| t.plain()).collect::<Vec<_>>().join("\n")
}

pub fn copy(slides: bool) {
    let a = app();
    let (copied, text) = if slides {
        let slides = a.desk.at(&a.list.places(&a.desk));
        let text = words(&slides);
        (Copied::Slides(slides), text)
    } else if let Some(writing) = a.desk.writing() {
        if writing.editor.selection().is_empty() {
            return;
        }
        (Copied::Text(writing.editor.copy()), writing.editor.text())
    } else {
        let clip = a.desk.copy();
        if clip.shapes.is_empty() {
            return;
        }
        let texts: Vec<String> = clip.shapes.iter().filter_map(|s| s.text.as_ref()).map(|t| text::plain(&t.blocks)).collect();
        (Copied::Shapes(clip), texts.join("\n"))
    };
    let mut end = text.len().min(LONGEST);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    ui::clipboard_set(if text.is_empty() { " " } else { &text[..end] });
    unsafe { COPIED = ui::clipboard_sequence().map(|number| (number, copied)) };
}

#[allow(static_mut_refs)]
pub fn paste() {
    let a = app();
    let own = unsafe { COPIED.as_ref() }.filter(|c| ui::clipboard_sequence() == Some(c.0));
    match own.map(|o| &o.1) {
        Some(Copied::Slides(slides)) => {
            let at = a.list.places(&a.desk).last().map_or(0, |p| p + 1);
            a.desk.insert_slides(at, slides.clone());
            a.list.choose(Vec::new());
        }
        Some(Copied::Shapes(clip)) => {
            // At the same place on another slide, beside the original on the same one.
            let away = if taken(a.desk.deck(), a.desk.place(), clip) { INCH / 4 } else { 0 };
            a.desk.paste(clip, away);
        }
        Some(Copied::Text(blocks)) if a.desk.writing().is_some() => a.desk.write(Stroke::Other, |e| {
            e.paste(blocks.clone());
        }),
        _ => plain(),
    }
}

fn taken(deck: &Deck, place: usize, clip: &Clip) -> bool {
    let shapes = deck.slides.get(place).map_or(&[][..], |s| &s.shapes);
    clip.shapes.iter().any(|c| shapes.iter().any(|s| s.place == c.place && s.place.is_some() || s.id == c.id && s.role.is_some() && s.role == c.role))
}

fn plain() {
    let mut buffer = alloc::vec![0u8; 1 << 20];
    let length = ui::clipboard_get(&mut buffer) as usize;
    let text = String::from_utf8_lossy(&buffer[..length.min(buffer.len())]).replace("\r\n", "\n");
    if text.trim().is_empty() {
        return;
    }
    if app().desk.writing().is_none() {
        insert::text_box();
    }
    app().desk.write(Stroke::Other, |e| e.insert(&text));
}
