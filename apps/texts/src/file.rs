// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Opens and saves the document. What a file holds and the editor would lose
//! is named before the file is overwritten.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client::{FilePanel, MessageBox, MessageBoxType, QuestionBox, RichProp, RtfError, Widget};
use librtf::plain::{Encoding, Plain};
use librtf::Losses;

use crate::app;

/// Larger files are refused before they are read.
const LARGEST: u32 = 64 << 20;
/// Letters of a new document in logical pixels, 12 points.
const SIZE: u32 = 16;
/// The same for text files.
const PLAIN_SIZE: u32 = 14;

#[derive(Default)]
pub struct File {
    /// Empty for a document that has no file yet.
    pub path: String,
    /// The name to suggest for it.
    suggestion: String,
    /// Set for text files. Its text is only in the editor.
    pub plain: Option<Plain>,
    losses: u32,
}

impl File {
    pub fn name(&self) -> String {
        match (self.path.as_str(), self.suggestion.as_str()) {
            ("", "") => String::from(t("Untitled")),
            ("", name) => String::from(name),
            (path, _) => String::from(anyos_std::path::basename(path)),
        }
    }
}

fn complain(text: &str) {
    MessageBox::show(MessageBoxType::Alert, text, None);
}

fn is_rtf(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ending)| ending.eq_ignore_ascii_case("rtf"))
}

fn changed() -> bool {
    app().editor.prop(RichProp::Version) != app().saved.get()
}

/// Shows the state of the file that has just been opened, saved or converted.
fn settle(saved: bool) {
    let s = app();
    let plain = s.file.borrow().plain.as_ref().map(|p| p.encoding);
    s.bar.show(plain.is_none());
    s.kind.set_text(match plain {
        None => t("Formatted text"),
        Some(Encoding::Utf8 | Encoding::Utf8Mark) => "UTF-8",
        Some(Encoding::Utf16Little | Encoding::Utf16Big) => "UTF-16",
        Some(Encoding::Western) => "Windows-1252",
    });
    if saved {
        s.saved.set(s.editor.prop(RichProp::Version));
    }
    s.titled.set(None);
    s.shown.set((-1, 0, 0));
    crate::commands::update_menu();
    crate::update();
}

fn set_mode(plain: bool) {
    let editor = app().editor;
    editor.set_prop(RichProp::Document, if plain { 2 } else { 1 });
    editor.set_font_size(if plain { PLAIN_SIZE } else { SIZE });
}

pub fn show_new() {
    set_mode(false);
    app().editor.set_lines("");
    app().file.replace(File::default());
    settle(true);
}

pub fn new() {
    unless_unsaved(show_new);
}

/// Goes on at once, or after the user has saved or given up the changes.
pub fn unless_unsaved(then: impl FnOnce() + 'static) {
    if !changed() {
        return then();
    }
    let question = tf("Save the changes in {}?", &[&app().file.borrow().name()]);
    let answers = [t("Save"), t("Don't Save"), t("Cancel")];
    ask(t("Save changes"), &question, t("Your changes are lost if you do not save them."), &answers, |answer| {
        match answer {
            0 => save_then(then),
            1 => then(),
            _ => {}
        }
    });
}

/// A question whose answer brings the caret back into the text.
fn ask(title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
    QuestionBox::show(&app().win, title, question, detail, answers, |answer| {
        app().editor.focus();
        on_answer(answer);
    });
}

pub fn choose() {
    unless_unsaved(|| {
        let panel = FilePanel {
            owner: app().win.id(),
            files: true,
            types: &[(t("Texts"), "rtf,txt"), (t("All files"), "")],
            first_type: 1,
            ..Default::default()
        };
        let chosen = panel.run().pop();
        app().editor.focus();
        if let Some(path) = chosen {
            open(path);
        }
    });
}

/// Replaces the document. A file that cannot be shown leaves it as it is.
pub fn open(path: String) {
    let s = app();
    let name = String::from(anyos_std::path::basename(&path));
    let mut about = [0u32; 7];
    if anyos_std::fs::stat(&path, &mut about) == 0 && about[1] > LARGEST {
        return complain(&tf("{} is too large for this program.", &[&name]));
    }
    let Ok(data) = anyos_std::fs::read_to_vec(&path) else {
        return complain(&tf("{} cannot be read.", &[&name]));
    };
    let mut file = File { path, ..File::default() };
    if librtf::looks_like_rtf(&data) {
        let before = s.file.borrow().plain.is_some();
        set_mode(false);
        match s.editor.set_rtf(&data) {
            Ok(losses) => file.losses = losses,
            Err(error) => {
                set_mode(before);
                return complain(&tf(match error {
                    RtfError::TooLarge => "{} is too large for this program.",
                    RtfError::NotRtf => "{} is damaged and cannot be opened.",
                }, &[&name]));
            }
        }
    } else {
        let Some(mut plain) = librtf::plain::read(&data) else {
            return complain(&tf("{} is no text.", &[&name]));
        };
        if !s.editor.set_lines(&plain.text) {
            return complain(&tf("{} is too large for this program.", &[&name]));
        }
        set_mode(true);
        plain.text = String::new();
        file.plain = Some(plain);
    }
    s.file.replace(file);
    settle(true);
    s.editor.focus();
}

pub fn save() {
    save_then(|| {});
}

/// `then` runs only after the file is safe.
fn save_then(then: impl FnOnce() + 'static) {
    let s = app();
    let (path, losses) = {
        let file = s.file.borrow();
        (file.path.clone(), file.losses)
    };
    if path.is_empty() {
        return save_as_then(then);
    }
    if losses == 0 {
        return write(path, then);
    }
    let question = tf("Not everything in {} can be saved.", &[&s.file.borrow().name()]);
    let detail = format!("{}\n{}\n{}", t("These parts of the file would be lost:"), named(losses),
        t("Save a copy to keep the original as it is."));
    let answers = [t("Save a Copy..."), t("Save Anyway"), t("Cancel")];
    ask(t("Save"), &question, &detail, &answers, |answer| match answer {
        0 => save_as_then(then),
        1 => write(path, then),
        _ => {}
    });
}

fn named(losses: u32) -> String {
    let parts = [
        (Losses::NESTED_TABLES, "Tables inside of tables"),
        (Losses::SECTIONS, "Sections with their own columns, margins or headers"),
        (Losses::BOOKMARKS, "Bookmarks"),
        (Losses::ENCODING, "Letters in an unknown character set"),
        (Losses::DAMAGED, "Damaged parts"),
        (Losses::OTHER, "Special features of other programs"),
    ];
    let names: Vec<String> = parts.iter().filter(|(flag, _)| losses & flag != 0).map(|(_, name)| format!("•  {}", t(name))).collect();
    names.join("\n")
}

pub fn save_as() {
    save_as_then(|| {});
}

fn save_as_then(then: impl FnOnce() + 'static) {
    let s = app();
    let (name, folder, plain, losses) = {
        let file = s.file.borrow();
        let folder = file.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
        let plain = file.plain.is_some();
        let name = file.name();
        let name = if file.path.is_empty() && !name.contains('.') {
            format!("{name}.{}", if plain { "txt" } else { "rtf" })
        } else if file.losses != 0 {
            // Not the name of the original, which is to be kept.
            tf("Copy of {}", &[&name])
        } else {
            name
        };
        (name, folder, plain, file.losses)
    };
    let rich = (t("Formatted text"), "rtf");
    let text = (t("Plain text"), "txt");
    let types = if plain { [text, rich] } else { [rich, text] };
    let panel = FilePanel {
        owner: s.win.id(),
        save: true,
        files: true,
        name: &name,
        folder: &folder,
        types: &types,
        first_type: 1,
        complete: true,
        ..Default::default()
    };
    let chosen = panel.run().pop();
    s.editor.focus();
    let Some(path) = chosen else { return };
    if losses != 0 && path == s.file.borrow().path {
        // The same file again, so the question is still open.
        return save_then(then);
    }
    if plain && is_rtf(&path) {
        make_rich();
    } else if !plain && !is_rtf(&path) {
        let question = t("Save as plain text?");
        let detail = t("Formatting, pictures and tables are lost. Only the text stays.");
        let answers = [t("Save as Plain Text"), t("Cancel")];
        ask(t("Save"), question, detail, &answers, |answer| {
            if answer == 0 {
                make_plain();
                write(path, then);
            }
        });
        return;
    }
    write(path, then);
}

fn write(path: String, then: impl FnOnce()) {
    let s = app();
    let data = match &s.file.borrow().plain {
        Some(plain) => librtf::plain::write(&Plain { text: s.editor.lines(), ..plain.clone() }),
        None => s.editor.rtf(),
    };
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return complain(t(error.save_message()));
    }
    {
        let mut file = s.file.borrow_mut();
        file.path = path;
        file.losses = 0;
        // A text with new letters went out in another encoding.
        if let Some(plain) = &mut file.plain {
            if let Some(written) = librtf::plain::read(&data) {
                plain.encoding = written.encoding;
            }
        }
    }
    settle(true);
    then();
}

/// The document needs a new file after its kind has changed.
fn detach(ending: &str) {
    let mut file = app().file.borrow_mut();
    if !file.path.is_empty() {
        let name = file.name();
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
        file.suggestion = format!("{stem}.{ending}");
        file.path = String::new();
    }
    file.losses = 0;
}

fn make_rich() {
    let editor = app().editor;
    let text = editor.lines();
    set_mode(false);
    editor.set_lines(&text);
    app().file.borrow_mut().plain = None;
    detach("rtf");
    settle(false);
}

fn make_plain() {
    let editor = app().editor;
    let text = editor.lines();
    set_mode(true);
    editor.set_lines(&text);
    app().file.borrow_mut().plain = Some(Plain::default());
    detach("txt");
    settle(false);
}

/// Turns formatted text into plain text and back.
pub fn convert() {
    let s = app();
    if s.file.borrow().plain.is_some() {
        return make_rich();
    }
    if s.editor.char_count() == 0 {
        return make_plain();
    }
    let answers = [t("Make Plain Text"), t("Cancel")];
    let detail = t("Formatting, pictures and tables are lost. Only the text stays.");
    ask(t("Make Plain Text"), t("Remove all formatting?"), detail, &answers, |answer| {
        if answer == 0 {
            make_plain();
        }
    });
}

pub fn print() {
    let s = app();
    let title = s.file.borrow().name();
    let name = title.clone();
    libprint::print_with_completion(Some(&s.win), &title, move |options| {
        let s = app();
        if s.file.borrow().plain.is_some() {
            libprint::text(&name, &s.editor.lines(), 4, options)
        } else {
            libprint::formatted(&name, &s.editor, options)
        }
    }, || app().editor.focus());
}
