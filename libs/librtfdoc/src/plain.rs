// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Text files as documents. Each line is a paragraph.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::{Block, Document, Para, Paragraph, LineHeight, Object, LINE_BREAK};
use librtf::plain::{Encoding, Plain};

/// How the file was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub encoding: Encoding,
    pub windows_lines: bool,
}

/// Nothing if the file is no text.
pub fn read(bytes: &[u8]) -> Option<(Document, Origin)> {
    let plain = librtf::plain::read(bytes)?;
    let mut document = Document::new();
    // Lines of a text have no gaps between them.
    if let Some(usual) = document.styles.usual.and_then(|id| document.styles.list.get_mut(id.0 as usize)) {
        usual.para = Para { after: Some(0), line: Some(LineHeight::Factor(240)), ..Default::default() };
    }
    document.body = plain.text.split('\n').map(|line| Block::Paragraph(Rc::new(Paragraph::new(line)))).collect();
    Some((document, Origin { encoding: plain.encoding, windows_lines: plain.windows_lines }))
}

/// Without an origin the file is UTF-8 with `\n`. Only text is written.
pub fn write(document: &Document, origin: Option<&Origin>) -> Vec<u8> {
    let origin = origin.copied().unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    collect(document, &document.body, &mut lines, 0);
    let text = lines.join("\n");
    librtf::plain::write(&Plain { text, encoding: origin.encoding, windows_lines: origin.windows_lines })
}

fn collect(document: &Document, blocks: &[Block], lines: &mut Vec<String>, depth: usize) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => lines.push(line(paragraph)),
            Block::Table(table) if depth < libdocument::DEEPEST_TABLE => {
                for row in &table.rows {
                    let cells: Vec<String> = row.cells.iter().map(|cell| {
                        let mut inner = Vec::new();
                        collect(document, &cell.blocks, &mut inner, depth + 1);
                        inner.join(" ")
                    }).collect();
                    lines.push(cells.join("\t"));
                }
            }
            _ => {}
        }
    }
}

fn line(paragraph: &Paragraph) -> String {
    let mut objects = paragraph.objects().iter();
    let mut out = String::new();
    for letter in paragraph.text().chars() {
        match letter {
            LINE_BREAK => out.push('\n'),
            libdocument::OBJECT => {
                if let Some(Object::Field(field)) = objects.next() {
                    out += &field.shown;
                }
            }
            _ => out.push(letter),
        }
    }
    out
}

/// Whether anything but the text would be lost.
pub fn is_plain(document: &Document) -> bool {
    document.stories.is_empty() && document.body.iter().all(|block| match block {
        Block::Paragraph(p) => {
            let bare = p.spans().iter().all(|s| s.own.is_empty() && s.style.is_none() && s.link.is_none());
            let usual = p.style.is_none() || p.style == document.styles.usual;
            bare && usual && p.own.is_empty() && p.objects().is_empty()
        }
        _ => false,
    })
}
