//! Printing for programs of anyOS. [`print`] shows the common dialog, lets the
//! program make the PDF and brings it to the printer or into a file.
//! [`text`] and [`picture`] make the pages for the usual cases.
#![no_std]

extern crate alloc;
pub mod pages;
#[cfg(not(feature = "host"))]
mod formatted;
#[cfg(not(feature = "host"))]
pub use formatted::formatted;
#[cfg(not(feature = "host"))]
mod queue;
#[cfg(not(feature = "host"))]
pub use queue::{submit, tend};

#[cfg(not(feature = "host"))]
use anyos_std::{format, fs, i18n::t, vec, String, Vec};
#[cfg(not(feature = "host"))]
use libanyui_client::{FilePanel, MessageBox, MessageBoxType, PrintDialog, PrintOptions, PrintTarget, Widget, Window};
use libpdfwrite::layout::{self, Glyph};
#[cfg(not(feature = "host"))]
use libpdfwrite::layout::Sheet;

/// The fonts of the system in the order in which a letter is looked for:
/// JetBrains Mono, then Inter, DejaVu and the one for Chinese and Japanese.
#[cfg(not(feature = "host"))]
const FONTS: [u32; 4] = [4, 0, 6, 8];
#[cfg(not(feature = "host"))]
const TEXT_SIZE: f64 = 10.;
/// Pictures are made smaller than this, about 240 pixels to the inch on A4.
#[cfg(not(feature = "host"))]
const MOST_EDGE: usize = 2400;

/// Shows the dialog and returns at once. `make` gets the choice of the user and
/// gives the PDF file, or nothing if there is no page to print.
#[cfg(not(feature = "host"))]
pub fn print(owner: Option<&Window>, title: &str, make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static) {
    print_with_completion(owner, title, make, || {});
}

/// Like [`print`], but the dialog begins with other paper than the usual one.
#[cfg(not(feature = "host"))]
pub fn print_on(owner: Option<&Window>, title: &str, first: PrintOptions, make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static) {
    show(owner, title, "", first, make, || {});
}

/// Like [`print`], with one notification when the dialog and local work are
/// over. Cancellation, owner loss and errors also finish the request. The
/// callback can run synchronously. A queued job may still be printing.
#[cfg(not(feature = "host"))]
pub fn print_with_completion(
    owner: Option<&Window>,
    title: &str,
    make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static,
    done: impl FnOnce() + 'static,
) {
    show(owner, title, "", PrintOptions::default(), make, done);
}

/// Like [`print_with_completion`] for a file that lies in `folder`. A PDF file
/// is offered the same place.
#[cfg(not(feature = "host"))]
pub fn print_from(
    owner: Option<&Window>,
    title: &str,
    folder: &str,
    make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static,
    done: impl FnOnce() + 'static,
) {
    show(owner, title, folder, PrintOptions::default(), make, done);
}

#[cfg(not(feature = "host"))]
fn show(
    owner: Option<&Window>,
    title: &str,
    folder: &str,
    first: PrintOptions,
    make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static,
    done: impl FnOnce() + 'static,
) {
    let (name, folder) = (String::from(title), String::from(folder));
    let window = owner.map_or(0, |w| w.id());
    PrintDialog::show(owner, title, first, move |choice| {
        handle_choice(window, &name, &folder, choice, make);
        done();
    });
}

#[cfg(not(feature = "host"))]
fn handle_choice(
    owner: u32,
    name: &str,
    folder: &str,
    choice: Option<(PrintTarget, PrintOptions)>,
    make: impl FnOnce(&PrintOptions) -> Option<Vec<u8>>,
) {
    let Some((target, options)) = choice else { return };
    let path = match target {
        PrintTarget::Printer => None,
        PrintTarget::Pdf => {
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            let name = format!("{stem}.pdf");
            let panel = FilePanel {
                owner, save: true, files: true, name: &name, folder,
                types: &[("PDF", "pdf")], first_type: 1, complete: true, ..Default::default()
            };
            match panel.run().pop() {
                Some(path) => Some(path),
                None => return,
            }
        }
    };
    let Some(file) = make(&options) else {
        return complain("There is no page to print, or there are too many. Choose other pages.");
    };
    match path {
        Some(path) if fs::write_bytes(&path, &file).is_err() => complain("Could not save the file"),
        Some(_) => {}
        None => submit(file, options.copies),
    }
}

#[cfg(not(feature = "host"))]
fn complain(text: &'static str) {
    MessageBox::show(MessageBoxType::Alert, t(text), None);
}

#[cfg(not(feature = "host"))]
fn sheet(options: &PrintOptions) -> Sheet {
    let (w, h) = options.paper;
    Sheet { size: if options.landscape { (h, w) } else { (w, h) }, range: options.range }
}

/// Pages of plain text in the font of the console.
#[cfg(not(feature = "host"))]
pub fn text(title: &str, text: &str, tab: usize, options: &PrintOptions) -> Option<Vec<u8>> {
    if !libfont_client::init() {
        return None;
    }
    let emoji = |c: char, asked: bool| {
        let picture = coloured(FONTS[0], c, asked)?;
        let mut shown = String::from(c);
        if asked {
            shown.push('\u{fe0f}');
        }
        let width = libfont_client::measure_fine(FONTS[0], 100, &shown).0;
        Some(Glyph { advance: width as f64 / 25600., path: Vec::new(), picture: Some(picture) })
    };
    let glyph = |c: char| FONTS.iter().find_map(|font| outline(*font, c));
    // A letter that no font has shows as an empty place.
    let blank = Glyph { advance: outline(FONTS[0], ' ').map_or(0.6, |g| g.advance), path: Vec::new(), picture: None };
    // What libfont skips on the screen: controls for order, joining and
    // hyphenation, the frame of a key and the selectors of emoji.
    let hidden = |c: char| matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}' | '\u{20e3}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}');
    layout::text_pages(title, text, TEXT_SIZE, tab, &sheet(options), |c, asked| {
        if hidden(c) { Glyph::default() } else if c.is_control() { blank.clone() } else { emoji(c, asked).or_else(|| glyph(c)).or_else(|| glyph('\u{fffd}')).unwrap_or_else(|| blank.clone()) }
    })
}
fn outline(font: u32, c: char) -> Option<Glyph> {
    let outline = libfont_client::outline(font, c)?;
    let scale = 1. / outline.units_per_em as f64;
    Some(Glyph { advance: outline.advance as f64 * scale, path: layout::truetype(&outline.points, scale), picture: None })
}
/// A letter that is a picture in the font of the system, as emoji are.
fn coloured(font: u32, c: char, emoji: bool) -> Option<(libpdfwrite::Picture, libpdfwrite::Rect)> {
    let c = libfont_client::coloured(font, c, emoji)?;
    Some((libpdfwrite::Picture { width: c.width, height: c.height, pixels: c.pixels.into(), stencil: false }, c.area))
}

/// One page with a picture of `0xAARRGGBB` pixels.
#[cfg(not(feature = "host"))]
pub fn picture(title: &str, pixels: &[u32], width: usize, height: usize, options: &PrintOptions) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || pixels.len() / width < height {
        return None;
    }
    // Each step takes the mean of a square, so that lines stay.
    let step = width.max(height).div_ceil(MOST_EDGE);
    let (w, h) = (width.div_ceil(step), height.div_ceil(step));
    let mut out = vec![0u8; w * h * 4];
    for (n, target) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = (n % w * step, n / w * step);
        let mut sum = [0u32; 4];
        let mut count = 0;
        for row in y..(y + step).min(height) {
            for p in &pixels[row * width + x..row * width + (x + step).min(width)] {
                let a = p >> 24;
                for (s, shift) in sum.iter_mut().zip([16, 8, 0]) {
                    *s += (p >> shift & 255) * a / 255;
                }
                sum[3] += a;
                count += 1;
            }
        }
        // On white paper, as printers know no transparency.
        let white = 255 - sum[3] / count;
        for (byte, s) in target.iter_mut().zip(sum) {
            *byte = (s / count + white).min(255) as u8;
        }
        target[3] = 255;
    }
    let picture = libpdfwrite::Picture { width: w, height: h, pixels: out.into(), stencil: false };
    layout::picture_page(title, picture, (width, height), &sheet(options))
}
