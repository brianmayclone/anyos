//! Files that commands read and write, and how a PDF file is opened.
use crate::{Desk, PdfPages};
use anyos_std::i18n::{t, tf};
use anyos_std::{fs, String, Vec};
use libanyui_client as ui;
use libpdf::{font, Document, Substitutes};
use ui::Widget;

/// Why a file cannot be shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    NoPdf,
    Damaged,
    Password,
}
impl Refused {
    /// One sentence in the language of the user.
    pub fn text(self) -> &'static str {
        t(match self {
            Refused::NoPdf => "This is not a PDF file.",
            Refused::Damaged => "This PDF file is damaged and has no pages.",
            Refused::Password => "This PDF file is protected with a password. It cannot be opened yet.",
        })
    }
}

/// Reads a file, with the fonts of the system for what it does not bring.
pub(crate) fn read(data: Vec<u8>) -> Result<PdfPages, Refused> {
    let mut document = Document::open(data).ok_or(Refused::NoPdf)?;
    if document.is_locked() {
        return Err(Refused::Password);
    }
    if document.pages().is_empty() {
        return Err(Refused::Damaged);
    }
    document.substitutes = substitutes();
    document.file_mut().jpeg = Some(jpeg);
    Ok(PdfPages::new(document, t))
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

impl Desk {
    pub fn read(data: Vec<u8>) -> Result<PdfPages, Refused> {
        read(data)
    }
    fn choose(self, title: &str, kinds: &str) -> Option<String> {
        let path = (self.path)();
        let folder = path.rsplit_once('/').map_or("", |p| p.0);
        ui::FilePanel { owner: (self.host.window)().id(), files: true, folder, title, kinds, ..Default::default() }.run().into_iter().next()
    }

    pub(crate) fn add_pages(self) {
        let Some(path) = self.choose(t("Add pages from a file…"), "pdf") else { return };
        let Ok(data) = fs::read_to_vec(&path) else { return warn(t("This file could not be read.")) };
        let Some((view, pdf)) = (self.pdf)() else { return };
        let at = view.chosen().last().map_or(0, |p| p + 1);
        match pdf.insert_file(at, data) {
            Some((count, done)) => {
                self.host.react(done);
                view.thumbs.choose((at..at + count).collect());
            }
            None => warn(t("The pages of this file cannot be added.")),
        }
    }

    pub(crate) fn extract(self) {
        let Some((view, pdf)) = (self.pdf)() else { return };
        let (pages, open) = (view.chosen(), (self.path)());
        let (folder, name) = open.rsplit_once('/').unwrap_or(("", &open));
        let stem = name.rsplit_once('.').map_or(name, |n| n.0);
        let name = tf("{} – page {}.pdf", &[&stem, &(pages[0] + 1)]);
        let panel = ui::FilePanel { owner: (self.host.window)().id(), save: true, folder, name: &name, title: t("Save as…"), types: &[("PDF", "pdf")], first_type: 1, complete: true, ..Default::default() };
        let Some(path) = panel.run().into_iter().next() else { return };
        if path == open {
            return warn(t("Choose another name, or the open file would be replaced."));
        }
        match pdf.extract(&pages) {
            Some(data) if fs::write_bytes(&path, &data).is_ok() => {}
            Some(_) => warn(t("Could not save the file")),
            None => warn(t("The changes could not be written. The file was not changed.")),
        }
    }

    pub(crate) fn insert_picture(self) {
        let Some(path) = self.choose(t("Insert picture"), "png,jpg,jpeg,gif,bmp,webp,tif,tiff") else { return };
        let Some(picture) = read_picture(&path) else { return warn(t("This file is not a supported picture.")) };
        let Some((view, pdf)) = (self.pdf)() else { return };
        let page = view.page();
        self.host.react(pdf.add_picture(page, view.seen_part(page), &picture));
    }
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
