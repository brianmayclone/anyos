// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Opens, saves, prints and exports the document. What a file holds and this program
//! would lose is named before the file is overwritten.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client::{FilePanel, QuestionBox};
use libdocument::{Document, Editor, Loss};

use crate::dialogs::complain;
use crate::formats::{self, Format, Refused};
use crate::{app, NAME};

/// Larger files are refused before they are read.
const LARGEST: u32 = 256 << 20;

#[derive(Default)]
pub struct File {
    /// Empty for a document that has no file yet.
    pub path: String,
    pub format: Option<&'static Format>,
    /// The state of the document that is in the file.
    saved: u64,
}

impl File {
    pub fn name(&self) -> String {
        if self.path.is_empty() { String::from(t("Untitled")) } else { String::from(anyos_std::path::basename(&self.path)) }
    }
}

pub fn is_changed() -> bool {
    app().editor.version() != app().file.saved
}

pub fn show(document: Document, file: File) {
    let a = app();
    crate::commands::forget_copy();
    a.editor = Editor::new(document);
    a.file = File { saved: a.editor.version(), ..file };
    a.view.chosen = None;
    a.view.page = 0;
    a.view.layout.reset();
    a.view.arrange();
    a.view.pane.scroll_to(0, 0);
    crate::changed();
}

pub fn new() {
    unless_unsaved(|| show(formats::blank(), File::default()));
}

fn ask(title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
    QuestionBox::show(&app().win, title, question, detail, answers, |answer| {
        app().view.focus();
        on_answer(answer);
    });
}

/// Goes on at once, or after the user has saved or given up the changes.
pub fn unless_unsaved(then: impl FnOnce() + 'static) {
    if !is_changed() {
        return then();
    }
    let question = tf("Save the changes in {}?", &[&app().file.name()]);
    let answers = [t("Save"), t("Don't Save"), t("Cancel")];
    ask(t("Save changes"), &question, t("Your changes are lost if you do not save them."), &answers, |answer| match answer {
        0 => save_then(then),
        1 => then(),
        _ => {}
    });
}

fn endings(formats: &[&Format]) -> String {
    formats.iter().flat_map(|f| f.endings).copied().collect::<Vec<_>>().join(",")
}

pub fn choose() {
    unless_unsaved(|| {
        let all: Vec<&Format> = formats::FORMATS.iter().collect();
        let known = endings(&all);
        let panel = FilePanel {
            owner: app().win.id(),
            files: true,
            types: &[(t("Documents"), &known), (t("All files"), "")],
            first_type: 1,
            ..Default::default()
        };
        let chosen = panel.run().pop();
        app().view.focus();
        if let Some(path) = chosen {
            open(path);
        }
    });
}

/// Replaces the document. A file that cannot be shown leaves it as it is.
pub fn open(path: String) {
    let name = String::from(anyos_std::path::basename(&path));
    let mut about = [0u32; 7];
    if anyos_std::fs::stat(&path, &mut about) == 0 && about[1] > LARGEST {
        return complain(&tf("{} is too large for this program.", &[&name]));
    }
    let Ok(data) = anyos_std::fs::read_to_vec(&path) else {
        return complain(&tf("{} cannot be read.", &[&name]));
    };
    let Some(format) = formats::of(&data) else {
        return complain(&tf("{} is no document that {} can open.", &[&name, &NAME]));
    };
    match (format.read)(&data) {
        Ok(document) => show(document, File { path, format: Some(format), saved: 0 }),
        Err(refused) => complain(&tf(match refused {
            Refused::Damaged => "{} is damaged and cannot be opened.",
            Refused::TooLarge => "{} is too large for this program.",
            Refused::Locked => "{} is protected by a password and cannot be opened.",
        }, &[&name])),
    }
}

pub fn save() {
    save_then(|| {});
}

/// `then` runs only after the file is safe.
fn save_then(then: impl FnOnce() + 'static) {
    let a = app();
    let writable = a.file.format.is_some_and(|f| f.write.is_some());
    if a.file.path.is_empty() || !writable {
        return save_as_then(then);
    }
    let path = a.file.path.clone();
    let losses = named(&a.editor.document().losses);
    if losses.is_empty() {
        return write(path, then);
    }
    let question = tf("Not everything in {} can be saved.", &[&a.file.name()]);
    let detail = format!("{}\n{losses}\n{}", t("These parts of the file would be lost:"), t("Save a copy to keep the original as it is."));
    let answers = [t("Save a Copy..."), t("Save Anyway"), t("Cancel")];
    ask(t("Save"), &question, &detail, &answers, |answer| match answer {
        0 => save_as_then(then),
        1 => write(path, then),
        _ => {}
    });
}

fn named(losses: &[Loss]) -> String {
    let names: Vec<String> = losses.iter().map(|loss| {
        let name = match loss {
            Loss::DeepTables => "Tables inside of tables",
            Loss::Shapes => "Drawings and text boxes",
            Loss::Formulas => "Formulas",
            Loss::Charts => "Charts",
            Loss::TrackedChanges => "Tracked changes",
            Loss::Comments => "Comments",
            Loss::Notes => "Footnotes and endnotes",
            Loss::Macros => "Macros",
            Loss::Forms => "Form fields",
            Loss::Fonts => "Embedded fonts",
            Loss::Encoding => "Letters in an unknown character set",
            Loss::Damaged => "Damaged parts",
            Loss::Other(name) => name,
        };
        format!("•  {}", t(name))
    }).collect();
    names.join("\n")
}

pub fn save_as() {
    save_as_then(|| {});
}

fn save_as_then(then: impl FnOnce() + 'static) {
    let a = app();
    let writable: Vec<&'static Format> = formats::FORMATS.iter().filter(|f| f.write.is_some()).collect();
    let folder = a.file.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
    let first = a.file.format.and_then(|own| writable.iter().position(|f| core::ptr::eq(*f, own))).unwrap_or(0);
    let name = a.file.name();
    let stem = if a.file.path.is_empty() { name.as_str() } else { name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem) };
    let name = format!("{stem}.{}", writable[first].endings[0]);
    let types: Vec<(&str, &str)> = writable.iter().map(|f| (t(f.name), f.endings[0])).collect();
    let panel = FilePanel {
        owner: a.win.id(),
        save: true,
        files: true,
        name: &name,
        folder: &folder,
        types: &types,
        first_type: first + 1,
        complete: true,
        ..Default::default()
    };
    let chosen = panel.run().pop();
    app().view.focus();
    let Some(path) = chosen else { return };
    let Some(format) = formats::by_path(&path).filter(|f| f.write.is_some()) else {
        return complain(t("Documents cannot be saved with this file extension."));
    };
    if !format.plain {
        app().file.format = Some(format);
        return write(path, then);
    }
    let question = t("Save as plain text?");
    let detail = t("Formatting, pictures and tables are lost. Only the text stays.");
    ask(t("Save"), question, detail, &[t("Save as Plain Text"), t("Cancel")], move |answer| {
        if answer == 0 {
            app().file.format = Some(format);
            write(path, then);
        }
    });
}

fn write(path: String, then: impl FnOnce()) {
    let a = app();
    let Some(make) = a.file.format.and_then(|f| f.write) else { return };
    let data = make(a.editor.document());
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return complain(t(error.save_message()));
    }
    a.file.path = path;
    a.file.saved = a.editor.version();
    crate::refresh();
    then();
}

/// The pages as a PDF file. `range` counts from 1.
fn pdf(range: Option<(u32, u32)>) -> Option<Vec<u8>> {
    let a = app();
    let count = a.view.layout.pages.len();
    let range = range.map_or(0..count, |(first, last)| (first.max(1) as usize - 1).min(count)..(last as usize).min(count));
    if range.is_empty() {
        return None;
    }
    libtypeset::pdf(&a.file.name(), a.editor.document(), &a.view.layout, range, &a.view.fonts, &mut a.view.pictures)
}

pub fn export() {
    let a = app();
    let name = a.file.name();
    let stem = if a.file.path.is_empty() { name.as_str() } else { name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem) };
    let folder = a.file.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
    let name = format!("{stem}.pdf");
    let panel = FilePanel {
        owner: a.win.id(), save: true, files: true, name: &name, folder: &folder,
        types: &[("PDF", "pdf")], first_type: 1, complete: true, ..Default::default()
    };
    let chosen = panel.run().pop();
    app().view.focus();
    let Some(path) = chosen else { return };
    let Some(data) = pdf(None) else {
        return complain(t("The document is too large for a PDF file."));
    };
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        complain(t(error.save_message()));
    }
}

pub fn print() {
    let a = app();
    libprint::print_with_completion(Some(&a.win), &a.file.name(), |options| pdf(options.range), || app().view.focus());
}
