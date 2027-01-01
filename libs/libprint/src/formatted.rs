//! Pages of a `RichTextEditor`.

use anyos_std::{vec, Vec};
use libanyui_client::{PageItem, PrintOptions, RichTextEditor};

use crate::pages::Paper;

/// Fonts to look for a letter that the one of the text does not have.
const OTHERS: [u32; 4] = [0, 6, 4, 8];

/// The text as it is in the editor, broken into pages for the paper.
pub fn formatted(title: &str, editor: &RichTextEditor, options: &PrintOptions) -> Option<Vec<u8>> {
    if !libfont_client::init() {
        return None;
    }
    let paper = Paper::new(options);
    let (width, height) = paper.dimensions();
    let pages = editor.pages(width, height);
    let mut items: Vec<Vec<PageItem>> = (0..pages.count()).map(|_| vec![]).collect();
    for (page, item) in pages.items() {
        items.get_mut(page)?.push(item);
    }
    paper.pdf(title, items.len(), |number, page| {
        for item in &items[number] {
            match *item {
                PageItem::Rectangle { x, y, w, h, color } => page.area(x, y, w, h, color)?,
                PageItem::Picture { x, y, w, h, pixels, width, height } => {
                    page.picture(x, y, w, h, pixels, width, height)?
                }
                PageItem::Letter { letter, x, y, size, font, thick, sloped, color } => {
                    let drawn = page.has_picture(font, letter).then_some(font);
                    let Some(used) = drawn.or_else(|| core::iter::once(font).chain(OTHERS).find(|f| page.has_outline(*f, letter))) else {
                        continue;
                    };
                    // The ascent of a large size, as it is rounded.
                    let ascent = libfont_client::ascent(font, 1000).unwrap_or(970) as f64 / 1000.;
                    let slope = if sloped { 0.2 } else { 0. };
                    let baseline = y + ascent * size;
                    page.sloped_letter(used, letter, size, slope, x, baseline, color)?;
                    if thick {
                        page.sloped_letter(used, letter, size, slope, x + size / 40., baseline, color)?;
                    }
                }
            }
        }
        Some(())
    })
}
