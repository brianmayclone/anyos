//! Opens and saves the workbook. What a file cannot hold is named before it is written.
use crate::{app, changed, formats::{self, Format, Opened, Trouble}, question, ui};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libsheet::{edit::Document, Workbook};
use ui::Widget;

/// Larger files are refused before they are read.
const LARGEST: u32 = 256 << 20;

#[derive(Default)]
pub struct File {
    /// Empty for a workbook that has no file yet
    path: String,
    /// The name to suggest for it
    suggestion: String,
    /// What the file has and the workbook does not
    losses: Vec<&'static str>,
    /// The losses that the user knows about
    agreed: Vec<&'static str>,
    title: String,
    /// It belongs to a document of another program
    pub embedded: Option<crate::embedded::Embedded>,
}

impl File {
    pub fn is_at(&self, path: &str) -> bool {
        self.path == path
    }
    pub fn name(&self) -> String {
        if self.embedded.is_some() {
            return t("Table in a Document").into();
        }
        match (self.path.as_str(), self.suggestion.as_str()) {
            ("", "") => t("Untitled").into(),
            ("", name) => name.into(),
            (path, _) => anyos_std::path::basename(path).into(),
        }
    }
}

pub fn refresh_title() {
    let a = app();
    let name = a.file.name();
    let title = if a.doc.is_changed() { tf("{} — Edited", &[&name]) } else { name };
    if title != a.file.title {
        a.win.set_title(&title);
        a.file.title = title;
    }
}

fn start(book: Workbook, file: File) {
    let a = app();
    a.writing = None;
    (a.clip, a.chart_clip) = (None, None);
    let active = book.sheets().get(book.active).filter(|s| !s.hidden).or(book.sheets().iter().find(|s| !s.hidden)).unwrap_or(&book.sheets()[0]).id();
    a.doc = Document::new(book);
    a.file = file;
    a.sheet = active;
    a.board.forget();
    a.board.switch(None, a.doc.book().sheet(active).expect("chosen"));
    changed();
    a.board.canvas.focus();
}

pub fn new() {
    unless_unsaved(|| start(crate::empty_book(), File::default()));
}

/// An empty workbook for a file that is not there yet.
pub fn begin(path: String) {
    start(crate::empty_book(), File { path, ..File::default() });
}

/// Goes on at once, or after the user has saved or given up the changes.
pub fn unless_unsaved(then: impl FnOnce() + 'static) {
    if !crate::writing::finish() {
        return;
    }
    if !app().doc.is_changed() {
        return then();
    }
    let question = tf("Save the changes in {}?", &[&app().file.name()]);
    let answers = [t("Save"), t("Don't Save"), t("Cancel")];
    question::ask(&question, t("Your changes are lost if you do not save them."), &answers, |answer| match answer {
        0 => save_then(then),
        1 => then(),
        _ => {}
    });
}

pub fn choose() {
    unless_unsaved(|| {
        let every: Vec<&str> = formats::ALL.iter().map(|f| f.endings).collect();
        let every = every.join(",");
        let panel = ui::FilePanel { owner: app().win.id(), files: true, types: &[(t("Tables"), &every), (t("All files"), "")], first_type: 1, ..Default::default() };
        let chosen = panel.run().pop();
        app().board.canvas.focus();
        if let Some(path) = chosen {
            open(path);
        }
    });
}

fn trouble(trouble: Trouble, name: &str) {
    question::complain(&tf(match trouble {
        Trouble::Other => "{} is no table that this program can read.",
        Trouble::Damaged => "{} is damaged and cannot be opened.",
        Trouble::TooLarge => "{} is too large for this program.",
        Trouble::TooOld => "{} comes from Excel 95 or an older version and cannot be opened.",
        Trouble::OldNumbers => "{} comes from Numbers '09 or an older version and cannot be opened.",
        Trouble::Password => "{} is protected with a password and cannot be opened.",
    }, &[&name]));
}

/// Replaces the workbook. A file that cannot be read leaves it as it is.
pub fn open(path: String) {
    let name = String::from(anyos_std::path::basename(&path));
    let mut about = [0u32; 7];
    if anyos_std::fs::stat(&path, &mut about) == 0 && about[1] > LARGEST {
        return trouble(Trouble::TooLarge, &name);
    }
    let Ok(data) = anyos_std::fs::read_to_vec(&path) else {
        return question::complain(&tf("{} cannot be read.", &[&name]));
    };
    let opened = formats::reader(&path, &data)(&data);
    if let Ok(Opened { unsure: Some(decimal), .. }) = &opened {
        return ask_decimal(*decimal, data, path);
    }
    show(opened, path);
}

/// `1.234` can be a bit more than one or more than a thousand. Only the user knows.
fn ask_decimal(first: char, data: Vec<u8>, path: String) {
    let other = if first == '.' { ',' } else { '.' };
    let name = |sign: char| if sign == ',' { t("Comma: 0,5") } else { t("Point: 0.5") };
    let detail = t("The file has numbers such as 1.234 or 1,234. They can mean more than a thousand or a bit more than one.");
    question::ask(t("Which sign stands before the decimals in this file?"), detail, &[name(first), name(other), t("Cancel")], move |answer| {
        let decimal = match answer {
            0 => first,
            1 => other,
            _ => return,
        };
        show(formats::read_text_with(&data, Some(decimal)), path);
    });
}

fn show(opened: Result<Opened, Trouble>, path: String) {
    let name = String::from(anyos_std::path::basename(&path));
    match opened {
        Ok(mut opened) if !opened.book.sheets().is_empty() => {
            opened.book.locale = libnumfmt::Locale::of(app().language);
            crate::set_clock(&mut opened.book);
            opened.book.loaded(false);
            let file = if opened.copy { File { suggestion: formats::suggestion(&name), losses: opened.losses, ..File::default() } } else { File { path, losses: opened.losses, ..File::default() } };
            let text = formats::of(&file.path).is_some_and(|f| f.is_text());
            start(opened.book, file);
            if text {
                // A text file knows no widths
                widen_all();
            }
            if opened.macros {
                question::complain(t("This workbook has macros. They stay in the file, but they do not run here."));
            }
        }
        Ok(_) => trouble(Trouble::Damaged, &name),
        Err(error) => trouble(error, &name),
    }
}

pub fn save() {
    save_then(|| {});
}

/// `then` runs only after the file is safe.
fn save_then(then: impl FnOnce() + 'static) {
    let a = app();
    match formats::of(&a.file.path).filter(|f| f.write.is_some()) {
        Some(format) => agree(a.file.path.clone(), format, then),
        None => save_as_then(then),
    }
}

/// Names what would be lost, once for each file.
fn agree(path: String, format: &'static Format, then: impl FnOnce() + 'static) {
    let a = app();
    let mut losses = (format.losses)(a.doc.book());
    // Also in a file with another name these parts are missing
    losses.extend(&a.file.losses);
    let mut names: Vec<&'static str> = losses.into_iter().map(formats::loss).collect();
    names.sort_unstable();
    names.dedup();
    // Asked again only when something new would be lost
    if names.iter().all(|n| path == a.file.path && a.file.agreed.contains(n)) {
        return write(path, format, names, then);
    }
    let list: Vec<String> = names.iter().map(|n| format!("•  {}", t(n))).collect();
    let question = tf("Not everything can be saved as {}.", &[&t(format.name)]);
    let detail = format!("{}\n{}", t("These parts would be missing in the file:"), list.join("\n"));
    question::ask(&question, &detail, &[t("Save Anyway"), t("Cancel")], move |answer| {
        if answer == 0 {
            write(path, format, names, then);
        }
    });
}

pub fn save_as() {
    save_as_then(|| {});
}

fn save_as_then(then: impl FnOnce() + 'static) {
    let a = app();
    let folder: String = a.file.path.rsplit_once('/').map_or("", |(folder, _)| folder).into();
    let ending = |f: &Format| String::from(f.endings.split(',').next().unwrap_or(""));
    let name = a.file.name();
    let name = if formats::of(&name).is_some() { name } else { format!("{name}.{}", ending(&formats::ALL[0])) };
    let kinds: Vec<&'static Format> = formats::ALL.iter().filter(|f| f.write.is_some()).collect();
    let types: Vec<(&str, String)> = kinds.iter().map(|f| (t(f.name), ending(f))).collect();
    let types: Vec<(&str, &str)> = types.iter().map(|(name, ending)| (*name, ending.as_str())).collect();
    let first = formats::of(&name).and_then(|f| kinds.iter().position(|g| g.name == f.name)).unwrap_or(0) + 1;
    let panel = ui::FilePanel { owner: a.win.id(), save: true, files: true, name: &name, folder: &folder, types: &types, first_type: first, complete: true, ..Default::default() };
    let (paths, kind) = panel.run_with_type();
    a.board.canvas.focus();
    let Some(path) = paths.into_iter().next() else { return };
    // The ending counts, and only without a known one the chosen kind
    let format = formats::of(&path).filter(|f| f.write.is_some()).or(kinds.get(kind.wrapping_sub(1)).copied()).unwrap_or(&formats::ALL[0]);
    agree(path, format, then);
}

fn write(path: String, format: &Format, agreed: Vec<&'static str>, then: impl FnOnce()) {
    let a = app();
    let Some(make) = format.write else { return };
    let data = match make(a.doc.book(), a.sheet) {
        Ok(data) => data,
        Err(Trouble::TooLarge) => return trouble(Trouble::TooLarge, path.rsplit('/').next().unwrap_or(&path)),
        Err(_) => return question::complain(t("This workbook cannot be saved as a file of this kind.")),
    };
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return question::complain(t(error.save_message()));
    }
    if !crate::embedded::hand_over() {
        return;
    }
    if path != a.file.path {
        a.file.losses.clear();
    }
    a.file.agreed = agreed;
    a.file.path = path;
    a.doc.saved();
    a.bars_stale = true;
    then();
}

/// Makes the columns of a new sheet wide enough for what they have, up to a limit.
fn widen_all() {
    const MOST: u32 = 12_700 * 240;
    let a = app();
    let Some(used) = a.sheet().used() else { return };
    let widths: Vec<_> = (used.first.column..=used.last.column.min(200)).filter_map(|c| Some((c, crate::board::fitting(c)?.min(MOST)))).filter(|(c, w)| *w > a.sheet().width(*c)).collect();
    let mut book = a.doc.book().clone();
    if let Some(sheet) = book.sheet_mut(a.sheet) {
        for (column, width) in widths {
            sheet.columns.entry(column).or_default().width = Some(width);
        }
    }
    // Not a change of the user: nothing to undo or to save
    a.doc = Document::new(book);
    changed();
}
