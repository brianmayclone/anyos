// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Opens, saves, prints and exports the presentation. What would be lost is named
//! before a file is overwritten.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use anyos_std::i18n::{t, tf};
use libanyui_client::{FilePanel, QuestionBox, Widget};
use libslides::{Deck, Desk, Loss};

use crate::dialogs::complain;
use crate::{app, changed, NAME};

/// Larger files are refused before they are read.
const LARGEST: u32 = 256 << 20;
const OPENED: &str = "pptx,pptm,potx,potm,ppsx,ppsm";
const SAVED: &str = "pptx";

#[derive(Default)]
pub struct File {
    /// Empty for a presentation that has no file yet.
    pub path: String,
    origin: Option<libpptx::Origin>,
    /// The state of the presentation that is in the file.
    saved: u64,
    /// Restored after a crash. The copy can have less than the file at `path`, so that
    /// Save asks for a place.
    restored: bool,
}

impl File {
    pub fn name(&self) -> String {
        if self.path.is_empty() { String::from(t("Untitled")) } else { String::from(anyos_std::path::basename(&self.path)) }
    }

    /// Without the ending.
    fn stem(&self) -> String {
        let name = self.name();
        if self.path.is_empty() { name } else { name.rsplit_once('.').map_or(name.clone(), |(stem, _)| stem.into()) }
    }

    fn folder(&self) -> String {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string()
    }
}

fn ending(path: &str) -> String {
    anyos_std::path::basename(path).rsplit_once('.').map_or(String::new(), |(_, ending)| ending.to_ascii_lowercase())
}

pub fn is_changed() -> bool {
    app().desk.version() != app().file.saved
}

fn show(deck: Deck, file: File) {
    let a = app();
    crate::clip::forget_slides();
    a.desk = Desk::new(deck);
    a.file = File { saved: a.desk.version(), ..file };
    a.titled = None;
    a.list.choose(Vec::new());
    crate::safety::clear();
    changed();
    a.focus();
}

pub fn open_new(deck: Deck) {
    show(deck, File::default());
}

/// What was kept before the program or the computer stopped. It is not saved yet.
pub fn restore(mut deck: Deck, path: String) {
    for loss in missing(&path) {
        if !deck.losses.contains(&loss) {
            deck.losses.push(loss);
        }
    }
    show(deck, File { path, restored: true, ..Default::default() });
    app().file.saved = 0;
}

/// What the file has, but a copy of it has not.
fn missing(path: &str) -> Vec<Loss> {
    let mut about = [0u32; 7];
    if path.is_empty() || anyos_std::fs::stat(path, &mut about) != 0 {
        return Vec::new();
    }
    let data = if about[1] > LARGEST { None } else { anyos_std::fs::read_to_vec(path).ok() };
    let Some((deck, origin)) = data.and_then(|data| libpptx::read(&data).ok()) else {
        return alloc::vec![Loss::Damaged];
    };
    let mut losses = libpptx::losses(&deck);
    if origin.has_macros() && !losses.contains(&Loss::Macros) {
        losses.push(Loss::Macros);
    }
    losses
}

fn ask(title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
    QuestionBox::show(&app().win, title, question, detail, answers, |answer| {
        app().focus();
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

pub fn choose() {
    unless_unsaved(|| {
        let folder = app().file.folder();
        let panel = FilePanel {
            owner: app().win.id(),
            files: true,
            folder: &folder,
            types: &[(t("Presentations"), OPENED), (t("All files"), "")],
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

/// Replaces the presentation. A file that cannot be shown leaves it as it is.
pub fn open(path: String) {
    let name = String::from(anyos_std::path::basename(&path));
    let mut about = [0u32; 7];
    if anyos_std::fs::stat(&path, &mut about) == 0 && about[1] > LARGEST {
        return complain(&tf("{} is too large for this program.", &[&name]));
    }
    let Ok(data) = anyos_std::fs::read_to_vec(&path) else {
        return complain(&tf("{} cannot be read.", &[&name]));
    };
    match libpptx::read(&data) {
        Ok((deck, _)) if deck.slides.is_empty() => complain(&tf("{} has no slides.", &[&name])),
        Ok((deck, origin)) => show(deck, File { path, origin: Some(origin), ..Default::default() }),
        Err(error) => complain(&match error {
            libpptx::Error::NotAPackage => tf("{} is no presentation that {} can open.", &[&name, &NAME]),
            libpptx::Error::Encrypted => tf("{} is protected by a password and cannot be opened.", &[&name]),
            libpptx::Error::TooLarge => tf("{} is too large for this program.", &[&name]),
            libpptx::Error::Missing | libpptx::Error::Damaged => tf("{} is damaged and cannot be opened.", &[&name]),
        }),
    }
}

pub fn save() {
    save_then(|| {});
}

/// `then` runs only after the file is safe.
fn save_then(then: impl FnOnce() + 'static) {
    let file = &app().file;
    // Templates and files with macros stay as they are.
    if !file.path.is_empty() && !file.restored && ending(&file.path) == SAVED {
        checked(file.path.clone(), then);
    } else {
        save_as_then(then);
    }
}

/// What the file would not have any more.
fn losses() -> Vec<Loss> {
    let a = app();
    let deck = a.desk.deck();
    let origin = a.file.origin.as_ref();
    if origin.is_some_and(|o| o.unchanged(deck) && !o.has_macros()) {
        return Vec::new();
    }
    let mut losses = libpptx::losses(deck);
    if origin.is_some_and(|o| o.has_macros()) && !losses.contains(&Loss::Macros) {
        losses.push(Loss::Macros);
    }
    losses
}

/// Names what would be lost before the file is written.
fn checked(path: String, then: impl FnOnce() + 'static) {
    let losses = named(&losses());
    if losses.is_empty() {
        return write(path, then);
    }
    let question = tf("Not everything in {} can be saved.", &[&anyos_std::path::basename(&path)]);
    let lost = t("These parts of the file would be lost:");
    if path != app().file.path {
        let detail = format!("{lost}\n{losses}\n{}", t("The original stays as it is."));
        return ask(t("Save"), &question, &detail, &[t("Save Anyway"), t("Cancel")], move |answer| {
            if answer == 0 {
                write(path, then);
            }
        });
    }
    let detail = format!("{lost}\n{losses}\n{}", t("Save a copy to keep the original as it is."));
    let answers = [t("Save a Copy..."), t("Save Anyway"), t("Cancel")];
    ask(t("Save"), &question, &detail, &answers, move |answer| match answer {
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

fn ask_path(kind: (&str, &str)) -> Option<String> {
    let a = app();
    let (name, folder) = (format!("{}.{}", a.file.stem(), kind.1), a.file.folder());
    let panel = FilePanel {
        owner: a.win.id(), save: true, files: true, name: &name, folder: &folder,
        types: &[kind], first_type: 1, complete: true, ..Default::default()
    };
    let chosen = panel.run().pop();
    app().focus();
    chosen
}

fn save_as_then(then: impl FnOnce() + 'static) {
    let Some(path) = ask_path((t("PowerPoint presentation"), SAVED)) else { return };
    if ending(&path) != SAVED {
        return complain(t("Presentations cannot be saved with this file extension."));
    }
    checked(path, then);
}

fn write(path: String, then: impl FnOnce()) {
    let a = app();
    // With macros inside, the original cannot become a file without them.
    let origin = a.file.origin.as_ref().filter(|o| !o.has_macros());
    let Ok(data) = libpptx::write(a.desk.deck(), origin) else {
        return complain(t("The presentation is too large for this format."));
    };
    // A file that cannot be read must not take the place of a good one.
    let Ok((_, origin)) = libpptx::read(&data) else {
        return complain(t("The changes could not be written. The file was not changed."));
    };
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return complain(t(error.save_message()));
    }
    a.desk.end_notes();
    a.titled = None;
    a.file = File { path, origin: Some(origin), saved: a.desk.version(), restored: false };
    crate::safety::clear();
    then();
}

/// The slides as a PDF file, one on each page. `range` counts from 1.
fn pdf(range: Option<(u32, u32)>) -> Option<Vec<u8>> {
    let a = app();
    let deck = a.desk.deck();
    let (first, last) = range.unwrap_or((1, u32::MAX));
    let numbers = (0..deck.slides.len()).filter(|n| (first as usize..=last as usize).contains(&(n + 1)) && (range.is_some() || !deck.slides[*n].hidden));
    libtypeset::slides::pdf(&a.file.stem(), deck, numbers, &mut a.supply)
}

pub fn export() {
    let Some(path) = ask_path(("PDF", "pdf")) else { return };
    // Under another ending it could take the place of the presentation itself.
    if ending(&path) != "pdf" {
        return complain(t("The name of a PDF file must end with .pdf."));
    }
    let Some(data) = pdf(None) else {
        return complain(t("All slides are skipped. Show at least one again first."));
    };
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        complain(t(error.save_message()));
    }
}

pub fn print() {
    let a = app();
    libprint::print_from(Some(&a.win), &a.file.name(), &a.file.folder(), |options| pdf(options.range), || app().focus());
}
