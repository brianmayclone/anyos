//! Opening, saving and printing.
use crate::{app, changed, commands, dialogs, search, ui, Doc, Tool};
use anyos_std::i18n::{t, tf};
use anyos_std::{fs, String, Vec};
use libpdf::{font, Document, Substitutes};
use libpdfedit::{Editor, Shape};
use ui::Widget;

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn warn(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Warning, text, None);
}

/// Fonts of the system for files that do not bring their own.
fn substitutes() -> Substitutes {
    let load = |name: &str| fs::read_to_vec(&anyos_std::format!("/System/fonts/{name}.ttf")).ok().and_then(font::load);
    let (serif, mono) = (load("eb-garamond"), load("jetbrains-mono"));
    Substitutes {
        sans: [load("inter-regular"), load("inter-bold"), load("inter-italic"), load("inter-bold")],
        serif: core::array::from_fn(|_| serif.clone()),
        mono: core::array::from_fn(|_| mono.clone()),
        symbols: load("dejavu-sans"),
    }
}

pub fn open_dialog() {
    if let Some(path) = choose(t("Open PDF file"), "pdf") {
        open(&path);
    }
}
/// Where the open file is.
fn folder() -> &'static str {
    app().doc.as_ref().and_then(|d| d.path.rsplit_once('/')).map_or("", |p| p.0)
}
fn choose(title: &str, kinds: &str) -> Option<String> {
    ui::FilePanel { owner: app().win.id(), files: true, folder: folder(), title, kinds, ..Default::default() }.run().into_iter().next()
}

pub fn open(path: &str) {
    let Ok(data) = fs::read_to_vec(path) else { return warn(t("This file could not be read.")) };
    let Some(mut document) = Document::open(data) else { return warn(t("This is not a PDF file.")) };
    if document.is_locked() {
        return warn(t("This PDF file is protected with a password. It cannot be opened yet."));
    }
    if document.pages().is_empty() {
        return warn(t("This PDF file is damaged and has no pages."));
    }
    document.substitutes = substitutes();
    document.file_mut().jpeg = Some(jpeg);
    let mut editor = Editor::new(document);
    editor.show_values();
    let a = app();
    a.doc = Some(Doc { editor, path: path.into(), name: name_of(path).into(), agreed: false });
    a.paint.forget(true);
    a.thumbs.choose(Vec::new());
    a.thumbs.pages_changed();
    (a.page, a.chosen, a.note, a.tool) = (0, None, None, Tool::Select);
    a.layout.pages.clear();
    a.side.scroll.set_visible(a.thumbs.visible);
    search::again();
    changed();
    a.main.scroll_to(0, 0);
}

/// The new bytes of the file. Says so if they cannot be made.
fn bytes() -> Option<Vec<u8>> {
    let made = app().doc.as_ref()?.editor.save();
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
    if doc.editor.is_changed() && bytes().is_some_and(|data| write(&path, &data)) {
        if let Some(doc) = &mut a.doc {
            doc.editor.mark_saved();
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
        doc.editor.mark_saved();
        doc.name = name_of(&path).into();
        doc.path = path;
    }
    changed();
    done
}

/// Runs `then` when no change can be lost any more.
pub fn leave(then: fn()) {
    match &app().doc {
        Some(doc) if doc.editor.is_changed() => dialogs::unsaved(&doc.name, then),
        _ => then(),
    }
}

pub fn add_pages() {
    let Some(path) = choose(t("Add pages from a file…"), "pdf") else { return };
    let Ok(data) = fs::read_to_vec(&path) else { return warn(t("This file could not be read.")) };
    let a = app();
    let at = a.thumbs.chosen(a.page).last().map_or(0, |p| p + 1);
    let Some(doc) = &mut a.doc else { return };
    match doc.editor.insert_file(at, data) {
        Some(count) => {
            a.thumbs.choose((at..at + count).collect());
            commands::pages_changed();
            crate::go_to(at);
        }
        None => warn(t("The pages of this file cannot be added.")),
    }
}

pub fn extract() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    let pages = a.thumbs.chosen(a.page);
    let stem = doc.name.rsplit_once('.').map_or(doc.name.as_str(), |n| n.0);
    let name = tf("{} – page {}.pdf", &[&stem, &(pages[0] + 1)]);
    let Some(path) = ask_place(&name) else { return };
    if path == doc.path {
        return warn(t("Choose another name, or the open file would be replaced."));
    }
    match doc.editor.extract(&pages) {
        Some(data) => {
            write(&path, &data);
        }
        None => warn(t("The changes could not be written. The file was not changed.")),
    }
}

pub fn print() {
    let a = app();
    let Some(doc) = &a.doc else { return };
    libprint::print(Some(&a.win), &doc.name, |options| {
        let editor = &app().doc.as_ref()?.editor;
        match options.range {
            None => editor.save().ok(),
            Some((first, last)) => {
                let count = editor.document().pages().len();
                let pages: Vec<usize> = (first.max(1) as usize - 1..(last as usize).min(count)).collect();
                editor.extract(&pages)
            }
        }
    });
}

pub fn insert_picture() {
    let Some(path) = choose(t("Insert picture"), "png,jpg,jpeg,gif,bmp,webp,tif,tiff") else { return };
    let Some(picture) = read_picture(&path) else { return warn(t("This file is not a supported picture.")) };
    let a = app();
    let page = a.page;
    let Some(doc) = &mut a.doc else { return };
    let area = middle(doc, page, picture.width as f64 * 0.75, picture.height as f64 * 0.75, 0.6);
    let made = doc.editor.add_note(page, Shape::Picture { area, picture: &picture }, &Default::default());
    placed(page, made);
}
/// A new note is chosen, so that it can be moved at once.
pub fn placed(page: usize, note: Option<usize>) {
    let a = app();
    a.note = note.map(|n| (page, n));
    a.chosen = None;
    a.tool = Tool::Select;
    commands::notes_changed(page);
    changed();
}
/// A box in the middle of what is seen of the page, not larger than a part of it.
/// `w` and `h` count as the page is shown.
pub fn middle(doc: &Doc, page: usize, w: f64, h: f64, most: f64) -> libpdf::Rect {
    let a = app();
    let p = a.layout.pages[page];
    let (pw, ph) = (p.w / a.layout.scale, p.h / a.layout.scale);
    let part = (pw * most / w).min(ph * most / h).min(1.);
    let (w, h) = (w * part * a.layout.scale, h * part * a.layout.scale);
    let (_, y) = a.main.offset();
    let (top, bottom) = (p.y.max(y as f64), (p.y + p.h).min(y as f64 + a.main.seen.1 as f64));
    let cx = p.x + p.w / 2.;
    let cy = ((top + bottom) / 2.).clamp(p.y + h / 2., (p.y + p.h - h / 2.).max(p.y + h / 2.));
    let m = crate::layout::view(doc.editor.document(), page, p.x, p.y, p.w, p.h);
    crate::layout::to_page(m, [cx - w / 2., cy - h / 2., cx + w / 2., cy + h / 2.])
}

fn jpeg(data: &[u8], width: usize, height: usize) -> Option<Vec<u32>> {
    let info = libimage_client::probe(data).filter(|i| (i.width as usize, i.height as usize) == (width, height))?;
    let mut points = anyos_std::vec![0u32; width * height];
    let mut scratch = anyos_std::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut points, &mut scratch).ok().map(|_| points)
}
fn read_picture(path: &str) -> Option<libpdf::Picture> {
    let data = fs::read_to_vec(path).ok()?;
    let info = libimage_client::probe(&data)?;
    let (width, height) = (info.width as usize, info.height as usize);
    let count = width.checked_mul(height).filter(|n| *n > 0 && *n < 100_000_000 && width.max(height) < 100_000)?;
    let mut points = anyos_std::vec![0u32; count];
    let mut scratch = anyos_std::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut points, &mut scratch).ok()?;
    // More than print needs only makes the file large.
    let step = width.max(height).div_ceil(3000);
    let (w, h) = ((width / step).max(1), (height / step).max(1));
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for p in (0..step * step).map(|i| points[(y * step + i / step).min(height - 1) * width + (x * step + i % step).min(width - 1)]) {
                let alpha = p >> 24;
                for (s, v) in sum.iter_mut().zip([(p >> 16 & 255) * alpha, (p >> 8 & 255) * alpha, (p & 255) * alpha, alpha]) {
                    *s += v;
                }
            }
            let all = sum[3].max(1);
            pixels.extend([sum[0] / all, sum[1] / all, sum[2] / all, sum[3] / (step * step) as u32].map(|v| v as u8));
        }
    }
    Some(libpdf::Picture { width: w, height: h, pixels: pixels.into(), stencil: false })
}
