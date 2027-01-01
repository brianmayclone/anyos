//! Comments of cells. Old ones are notes with an author, new ones have both forms in the file.
use super::{colour::Palette, strings, text, NAMES};
use alloc::{string::String, vec::Vec};
use libopc::{xml::{Event, Reader}, Error, Package};
use libsheet::At;

pub fn read(package: &Package, part: &str, palette: &Palette) -> Result<Vec<(At, (String, String))>, Error> {
    let text = text(package, part)?;
    let mut reader = Reader::new(&text, NAMES);
    let (mut authors, mut notes) = (Vec::new(), Vec::new());
    let mut current = None;
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("x", "author") => authors.push(reader.text()?),
            ("x", "comment") => {
                let author = super::tag::number(&tag, "authorId").and_then(|n: usize| authors.get(n)).cloned().unwrap_or_default();
                current = tag.attr("", "ref").and_then(At::parse).map(|at| (at, author));
            }
            ("x", "text") => {
                let text = strings::item(&mut reader, palette)?.text;
                if let Some((at, author)) = current.take() {
                    notes.push((at, (author, String::from(&*text))));
                }
            }
            _ => {}
        }
    }
    Ok(notes)
}
