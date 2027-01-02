// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Opens, saves, prints and exports the document. What a file holds and this program
//! would lose is named before the file is overwritten.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client::{FilePanel, QuestionBox, Widget};
use libdocument::{Document, Loss};

use crate::dialogs::complain;
use crate::formats::{self, Format, Origin, Refused};
use crate::{app, NAME};

/// Larger files are refused before they are read.
const LARGEST: u32 = 256 << 20;

#[derive(Default)]
pub struct File {
    /// Empty for a document that has no file yet.
    pub path: String,
    pub format: Option<&'static Format>,
    origin: Origin,
    /// What the file holds and the document does not.
    missing: Vec<Loss>,
    /// The state of the document that is in the file.
    saved: u64,
}

impl File {
    pub fn at(path: String) -> Self {
        Self { path, ..Default::default() }
    }

    pub fn name(&self) -> String {
        if self.path.is_empty() { String::from(t("Untitled")) } else { String::from(anyos_std::path::basename(&self.path)) }
    }
}

pub fn is_changed() -> bool {
    if let Some(pdf) = &app().pdf {
        return pdf.is_changed();
    }
    app().text.editor.version() != app().file.saved
}

pub fn show(document: Document, file: File) {
    let a = app();
    crate::commands::forget_copy();
    a.text.open(document);
    a.file = File { saved: a.text.editor.version(), ..file };
    a.pdf = None;
    a.view.opened(&a.text);
    crate::dress();
    a.focus();
}

pub fn new() {
    unless_unsaved(|| show(Document::new(), File::default()));
}

fn ask(title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
    QuestionBox::show(&app().win, title, question, detail, answers, |answer| {
        app().focus();
        on_answer(answer);
    });
}

/// Goes on at once, or after the user has saved or given up the changes.
pub fn unless_unsaved(then: impl FnOnce() + 'static) {
    // What is saved there later would have no document.
    if app().tables.is_open() {
        return complain(t("A table of this document is still open in anyCal. Close it there first."));
    }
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
        let known = alloc::format!("{},pdf", endings(&all));
        let folder = app().file.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
        let panel = FilePanel {
            owner: app().win.id(),
            files: true,
            folder: &folder,
            types: &[(t("Documents"), &known), (t("All files"), "")],
            first_type: 1,
            ..Default::default()
        };
        let chosen = panel.run().pop();
        app().focus();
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
    if crate::pdf::is_pdf(&data) {
        return crate::pdf::open(path, data);
    }
    match formats::read(&data) {
        Ok((mut document, origin, format)) => {
            let missing = core::mem::take(&mut document.losses);
            show(document, File { path, format: Some(format), origin, missing, saved: 0 });
        }
        Err(Refused::Foreign) => complain(&tf("{} is no document that {} can open.", &[&name, &NAME])),
        Err(refused) => complain(&tf(match refused {
            Refused::Foreign | Refused::Damaged => "{} is damaged and cannot be opened.",
            Refused::TooOld => "{} comes from Word 95 or older and cannot be opened.",
            Refused::OldPages => "{} comes from Pages '09 or older and cannot be opened.",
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
    if app().pdf.is_some() {
        return crate::pdf::save(false, then);
    }
    let file = &app().file;
    let own = file.format.and_then(|f| f.ending(&file.origin));
    match file.format {
        // Templates and formats that are only read stay as they are.
        Some(format) if !file.path.is_empty() && own == Some(formats::ending(&file.path).as_str()) => {
            checked(file.path.clone(), format, then);
        }
        _ => save_as_then(then),
    }
}

/// Names what would be lost before the file is written.
fn checked(path: String, format: &'static Format, then: impl FnOnce() + 'static) {
    let a = app();
    let document = a.text.editor.document();
    if format.plain {
        if librtfdoc::plain::is_plain(document) && a.file.missing.is_empty() {
            return write(path, format, then);
        }
    }
    if format.plain && !librtfdoc::plain::is_plain(document) {
        let question = t("Save as plain text?");
        let detail = t("Formatting, pictures and tables are lost. Only the text stays.");
        return ask(t("Save"), question, detail, &[t("Save as Plain Text"), t("Cancel")], move |answer| {
            if answer == 0 {
                write(path, format, then);
            }
        });
    }
    let mut losses = format.losses(document, &a.file.origin);
    // What was not read is missing in a copy too.
    let missing = a.file.missing.iter().filter(|loss| !losses.contains(loss)).cloned().collect::<Vec<_>>();
    losses.extend(missing);
    let losses = named(&losses);
    if losses.is_empty() {
        return write(path, format, then);
    }
    let question = tf("Not everything in {} can be saved.", &[&anyos_std::path::basename(&path)]);
    let lost = t("These parts of the file would be lost:");
    if path != a.file.path {
        let detail = format!("{lost}\n{losses}\n{}", t("The original stays as it is."));
        return ask(t("Save"), &question, &detail, &[t("Save Anyway"), t("Cancel")], move |answer| {
            if answer == 0 {
                write(path, format, then);
            }
        });
    }
    let detail = format!("{lost}\n{losses}\n{}", t("Save a copy to keep the original as it is."));
    let answers = [t("Save a Copy..."), t("Save Anyway"), t("Cancel")];
    ask(t("Save"), &question, &detail, &answers, move |answer| match answer {
        0 => save_as_then(then),
        1 => write(path, format, then),
        _ => {}
    });
}

pub fn named(losses: &[Loss]) -> String {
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
    if app().pdf.is_some() {
        return crate::pdf::save(true, then);
    }
    let a = app();
    let writable: Vec<&'static Format> = formats::FORMATS.iter().filter(|f| f.saved.is_some()).collect();
    let folder = a.file.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
    let first = a.file.format.and_then(|own| writable.iter().position(|f| core::ptr::eq(*f, own))).unwrap_or(0);
    let ending = |f: &Format| f.ending(&a.file.origin).unwrap_or("");
    let name = a.file.name();
    let stem = if a.file.path.is_empty() { name.as_str() } else { name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem) };
    let name = format!("{stem}.{}", ending(writable[first]));
    let types: Vec<(&str, &str)> = writable.iter().map(|f| (t(f.name), ending(f))).collect();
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
    app().focus();
    let Some(path) = chosen else { return };
    let chosen = formats::ending(&path);
    let Some(format) = writable.into_iter().find(|f| ending(f) == chosen) else {
        return complain(t("Documents cannot be saved with this file extension."));
    };
    checked(path, format, then);
}

fn write(path: String, format: &'static Format, then: impl FnOnce()) {
    let a = app();
    let Some(data) = (format.write)(a.text.editor.document(), &a.file.origin) else {
        return complain(t("The document is too large for this format."));
    };
    // A file that cannot be read must not take the place of a good one.
    if (format.read)(&data).is_err() {
        return complain(t("The changes could not be written. The file was not changed."));
    }
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return complain(t(error.save_message()));
    }
    // The origin stays: kept parts of the document name styles and lists of the file that
    // it was read from. In the new file the same names can stand for something else.
    a.file.missing.clear();
    a.file.format = Some(format);
    a.file.path = path;
    a.file.saved = a.text.editor.version();
    a.titled = None;
    then();
}

/// The pages as a PDF file. `range` counts from 1.
fn pdf(range: Option<(u32, u32)>) -> Option<Vec<u8>> {
    let a = app();
    if a.pdf.is_some() {
        return crate::pdf::printed(range);
    }
    let count = a.text.layout.pages.len();
    let range = range.map_or(0..count, |(first, last)| (first.max(1) as usize - 1).min(count)..(last as usize).min(count));
    if range.is_empty() {
        return None;
    }
    let text = &a.text;
    libtypeset::pdf(&a.file.name(), text.editor.document(), &text.layout, range, &text.fonts, &mut text.pictures.borrow_mut())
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
    app().focus();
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
    let folder = a.file.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    libprint::print_from(Some(&a.win), &a.file.name(), folder, |options| pdf(options.range), || app().focus());
}
