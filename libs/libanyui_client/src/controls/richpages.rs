//! The pages of a `RichTextEditor`, for printing.
use alloc::vec::Vec;

/// What stands on a page. Places are logical pixels from its upper left.
pub enum PageItem<'a> {
    /// `y` is the upper edge of the letter and `font` a font of the system.
    Letter { letter: char, x: f64, y: f64, size: f64, font: u32, thick: bool, sloped: bool, color: u32 },
    Rectangle { x: f64, y: f64, w: f64, h: f64, color: u32 },
    /// The pixels are `0xAARRGGBB` in little endian, the first row on top.
    Picture { x: f64, y: f64, w: f64, h: f64, pixels: &'a [u8], width: usize, height: usize },
}

pub struct RichPages {
    pub(crate) data: Vec<u8>,
}

impl RichPages {
    pub fn count(&self) -> usize {
        number(&self.data, 0).unwrap_or(0) as usize
    }

    /// Everything on all pages in the order of drawing, each with its page.
    pub fn items(&self) -> impl Iterator<Item = (usize, PageItem<'_>)> {
        let data = &self.data;
        let mut at = 4;
        core::iter::from_fn(move || {
            let place = |n: usize| number(data, at + n * 4);
            let exact = |n: usize| place(n).map(|v| v as f64 / 100.);
            let (page, x, y) = (place(1)? as usize, exact(2)?, exact(3)?);
            let (item, length) = match place(0)? {
                1 => {
                    let flags = place(6)?;
                    let item = PageItem::Letter {
                        letter: char::from_u32(place(8)? as u32)?,
                        x,
                        y,
                        size: exact(4)?,
                        font: place(5)? as u32,
                        thick: flags & 1 != 0,
                        sloped: flags & 2 != 0,
                        color: place(7)? as u32,
                    };
                    (item, 36)
                }
                2 => (PageItem::Rectangle { x, y, w: exact(4)?, h: exact(5)?, color: place(6)? as u32 }, 28),
                _ => {
                    let (width, height) = (place(6)? as usize, place(7)? as usize);
                    let length = width.checked_mul(height)?.checked_mul(4)?;
                    let pixels = data.get(at + 32..(at + 32).checked_add(length)?)?;
                    (PageItem::Picture { x, y, w: exact(4)?, h: exact(5)?, pixels, width, height }, 32 + length)
                }
            };
            at += length;
            Some((page, item))
        })
    }
}

fn number(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
