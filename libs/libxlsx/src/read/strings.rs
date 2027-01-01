//! Texts that cells share, and texts inside cells.
use super::{colour::Palette, styles, text, NAMES};
use alloc::{borrow::Cow, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader}, Error, Package};
use libsheet::style::Font;

#[derive(Clone)]
pub struct Shared {
    pub text: Arc<str>,
    /// From which byte on which font counts, if parts of it have their own
    pub runs: Vec<(u32, Font)>,
}

pub fn read(package: &Package, part: Option<&str>, palette: &Palette) -> Result<Vec<Shared>, Error> {
    let mut all = Vec::new();
    let Some(part) = part else { return Ok(all) };
    let xml = text(package, part)?;
    let mut reader = Reader::new(&xml, NAMES);
    while let Some(event) = reader.more()? {
        if matches!(&event, Event::Start(tag) if tag.key() == ("x", "si")) {
            all.push(item(&mut reader, palette)?);
        }
    }
    Ok(all)
}

/// The content of `si`, `is` or the `text` of a comment, which was just started.
pub fn item(reader: &mut Reader, palette: &Palette) -> Result<Shared, Error> {
    let outside = reader.depth() - 1;
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut font = None;
    while reader.depth() > outside {
        match reader.next()? {
            Event::Start(tag) => match tag.key() {
                ("x", "r") => font = None,
                ("x", "t") => {
                    let part = reader.text()?;
                    let start = text.len() as u32;
                    text.push_str(&unescape(&part));
                    if let Some(font) = font.take() {
                        runs.push((start, font));
                    } else if !runs.is_empty() {
                        // Back to the font of the cell, which is not known here
                        runs.push((start, Font::default()));
                    }
                }
                // How Japanese is read aloud is no part of the text.
                ("x", "rPh") => reader.skip()?,
                ("x", "rPr") => font = Some(styles::run(reader, palette)?),
                _ => {}
            },
            Event::Eof => return Err(Error::Damaged),
            _ => {}
        }
    }
    Ok(Shared { text: Arc::from(&*text), runs })
}

/// `_x000D_` stands for a letter that XML cannot hold.
pub fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains("_x") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let code = rest.get(at + 2..at + 6).filter(|code| rest.as_bytes().get(at + 6) == Some(&b'_') && code.bytes().all(|b| b.is_ascii_hexdigit()));
        match code.and_then(|code| u32::from_str_radix(code, 16).ok()).and_then(char::from_u32) {
            Some(letter) => {
                out.push(letter);
                rest = &rest[at + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::unescape;

    #[test]
    fn letters_that_xml_cannot_hold() {
        assert_eq!(unescape("a_x000D_b"), "a\rb");
        assert_eq!(unescape("a_x005F_x000D_"), "a_x000D_");
        assert_eq!(unescape("_x12_xyz_x"), "_x12_xyz_x");
        assert_eq!(unescape("_x00ü0_"), "_x00ü0_");
    }
}
