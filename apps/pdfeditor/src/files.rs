//! Opening, saving and printing.
use crate::{app, changed, dialogs, ui, Doc};
use anyos_std::i18n::t;
use anyos_std::{fs, String, Vec};
use libpages::Paged;
use libpdfdesk::Desk;
use ui::Widget;

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn warn(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Warning, text, None);
}

pub fn open_dialog() {
    let panel = ui::FilePanel { owner: app().win.id(), files: true, folder: folder(), title: t("Open PDF file"), kinds: "pdf", ..Default::default() };
    if let Some(path) = panel.run().into_iter().next() {
        open(&path);
    }
}
/// Where the open file is.
fn folder() -> &'static str {
    app().doc.as_ref().and_then(|d| d.path.rsplit_once('/')).map_or("", |p| p.0)
}
pub fn open(path: &str) {
    let Ok(data) = fs::read_to_vec(path) else { return warn(t("This file could not be read.")) };
    let pdf = match Desk::read(data) {
        Ok(pdf) => pdf,
        Err(refused) => return warn(refused.text()),
    };
    let a = app();
    let doc = a.doc.insert(Doc { pdf, path: path.into(), name: name_of(path).into() });
    a.bar.opened();
    a.view.opened(&doc.pdf);
    a.view.thumbs.show(a.view.thumbs.is_visible());
    changed();
}

/// The new bytes of the file. Says so if they cannot be made.
fn bytes() -> Option<Vec<u8>> {
    let made = app().doc.as_ref()?.pdf.save();
    if made.is_err() {
        warn(t("The changes could not be written. The file was not changed."));
    }
    made.ok()
}
fn write(path: &str, data: &[u8]) -> bool {
    // The old file stays until the new one is complete.
    let done = fs::write_bytes(path, data).is_ok();
    if !done {
        warn(t("Could not save the file"));
    }
    done
}

pub fn save() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    if doc.path.is_empty() {
        save_as();
        return;
    }
    let path = doc.path.clone();
    if doc.pdf.is_changed() && bytes().is_some_and(|data| write(&path, &data)) {
        if let Some(doc) = &mut a.doc {
            doc.pdf.mark_saved();
        }
    }
    changed();
}

fn ask_place(name: &str) -> Option<String> {
    ui::FilePanel { owner: app().win.id(), save: true, folder: folder(), name, title: t("Save as…"), types: &[("PDF", "pdf")], first_type: 1, complete: true, ..Default::default() }.run().into_iter().next()
}
/// Says whether the file is safe.
pub fn save_as() -> bool {
    let a = app();
    let Some(name) = a.doc.as_ref().map(|d| d.name.clone()) else { return false };
    let Some(path) = ask_place(&name) else { return false };
    let done = bytes().is_some_and(|data| write(&path, &data));
    if let Some(doc) = a.doc.as_mut().filter(|_| done) {
        doc.pdf.mark_saved();
        doc.name = name_of(&path).into();
        doc.path = path;
    }
    changed();
    done
}

/// Runs `then` when no change can be lost any more.
pub fn leave(then: fn()) {
    match &app().doc {
        Some(doc) if doc.pdf.is_changed() => dialogs::unsaved(&doc.name, then),
        _ => then(),
    }
}

pub fn print() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    libprint::print(Some(&a.win), &doc.name, |options| {
        let pdf = &app().doc.as_ref()?.pdf;
        match options.range {
            None => pdf.save().ok(),
            Some((first, last)) => {
                let count = pdf.pages();
                let pages: Vec<usize> = (first.max(1) as usize - 1..(last as usize).min(count)).collect();
                pdf.extract(&pages)
            }
        }
    });
}
