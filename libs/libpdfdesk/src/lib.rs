//! Everything around a PDF file that two programs need: toolbar, menus, keys,
//! and the dialogs for pictures, signatures and pages of other files.
//!
//! The program owns the window, the [`libpages::PageView`], the [`PdfPages`]
//! and the [`Bar`], and tells a [`Desk`] where they are. Opening, saving,
//! printing and closing belong to the program. It calls [`Desk::finish`]
//! before them, so that nothing is lost that is still being written.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

mod commands;
pub mod dialog;
mod files;
mod signature;

pub use commands::*;
pub use files::Refused;
pub use libpdfpages::PdfPages;

use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use libpages::{Host, PageView, Paged, Reaction};
use libpdfpages::Kind;

/// How the commands find what they work on.
#[derive(Clone, Copy)]
pub struct Desk {
    pub host: Host,
    pub bar: fn() -> &'static mut Bar,
    /// Nothing while no PDF file is shown.
    pub pdf: fn() -> Option<(&'static mut PageView, &'static mut PdfPages)>,
    /// Of the open file, for names and for the folder of the dialogs. Empty
    /// for a file without a place.
    pub path: fn() -> String,
    /// Runs a command of the program or, with [`Desk::run`], one from here.
    /// Buttons call it, and commands that waited for an answer.
    pub run: fn(u32),
}

/// The toolbar. It is hidden until [`Bar::show`].
pub struct Bar {
    bar: ui::Toolbar,
    tools: Vec<(u32, &'static str, ui::IconButton)>,
    colour: ui::ColorWell,
    find: ui::SearchField,
    /// The shape that its button draws.
    shape: Kind,
    /// A command that waits for the answer to a question.
    again: Option<u32>,
    /// The last signature, only for this run of the program.
    signature: Vec<Vec<[f64; 2]>>,
}

impl Bar {
    /// `own` are buttons of the program, in front of the others: number,
    /// symbol and tip. Dock it before what fills the window.
    pub fn new(win: &ui::Window, desk: Desk, own: &[(u32, &'static str, &'static str)]) -> Self {
        let bar = ui::bars::toolbar(win);
        bar.set_visible(false);
        let mut tools = Vec::new();
        for (id, glyph, tip) in own.iter().chain(TOOLBAR) {
            if *id == 0 {
                bar.add_separator();
                continue;
            }
            let (id, button) = (*id, bar.add_tool(glyph, t(tip)));
            button.on_click(move |_| (desk.run)(id));
            tools.push((id, *glyph, button));
        }
        let colour = ui::ColorWell::new();
        colour.set_size(34, ui::bars::FIELD_H);
        colour.set_tooltip(t("Color"));
        colour.on_color_chosen(t("Color"), ui::Palette::All, move |colour| {
            let colour = libpages::pixels::rgb(colour);
            desk.restyle(|style| style.colour = colour);
        });
        bar.add(&colour);
        // The toolbar makes it as narrow as needed: the field stands at the right.
        let space = ui::Label::new("");
        space.set_size(4000, ui::bars::FIELD_H);
        bar.add(&space);
        let find = ui::SearchField::new();
        find.set_size(170, ui::bars::FIELD_H);
        find.set_placeholder(t("Search"));
        find.on_text_changed(move |e| desk.search(e.text()));
        find.on_submit(move |_| desk.find_next(ui::get_modifiers() & ui::MOD_SHIFT != 0));
        bar.add(&find);
        Bar { bar, tools, colour, find, shape: Kind::Square, again: None, signature: Vec::new() }
    }
    pub fn show(&self, on: bool) {
        self.bar.set_visible(on);
    }
    /// Another file is shown from now on.
    pub fn opened(&mut self) {
        self.find.set_text("");
        self.again = None;
    }
    /// Greys out a button of the program.
    pub fn enable(&self, id: u32, on: bool) {
        for (_, _, button) in self.tools.iter().filter(|b| b.0 == id) {
            button.set_enabled(on);
        }
    }
}

impl Desk {
    /// Ends what is being written before command `id`. False: a question is
    /// open, and the command runs after a yes without being called again.
    pub fn finish(self, id: u32) -> bool {
        let asking = (self.pdf)().is_some_and(|(view, _)| view.is_asking());
        let done = self.host.finish();
        // After a yes the user wants to see what was written, not take it back.
        if !done && !asking && !matches!(id, UNDO | REDO) {
            (self.bar)().again = Some(id);
        }
        done
    }
    /// Call it from [`Host::after`]: it goes on with a command that waited.
    pub fn after(self, _: &Reaction) {
        let Some((view, pdf)) = (self.pdf)() else { return };
        if view.is_asking() {
            return;
        }
        // After a no the file is still signed, or the field is open again.
        let agreed = !view.has_field() && !pdf.has_to_ask();
        if let Some(id) = (self.bar)().again.take().filter(|_| agreed) {
            (self.run)(id);
        }
    }

    /// Page, places that were found or what the page does not show, and the
    /// zoom: for the status bar.
    pub fn facts(self) -> (String, String) {
        let Some((view, pdf)) = (self.pdf)() else { return Default::default() };
        let mut facts = tf("Page {} / {}", &[&(view.page() + 1), &pdf.pages()]);
        let more = match pdf.found() {
            _ if !pdf.is_looking() => pdf.hint(view.page()).map(String::from),
            (count, Some(now)) => Some(tf("Match {} of {}", &[&(now + 1), &count])),
            _ => Some(t(if view.is_searching() { "Searching…" } else { "Nothing found" }).into()),
        };
        if let Some(more) = more {
            facts.push_str("  ·  ");
            facts.push_str(&more);
        }
        (facts, format!("{} %", view.percent()))
    }
}
