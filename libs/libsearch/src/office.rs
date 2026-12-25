//! Text of Word, Excel, PowerPoint and OpenDocument files.

use crate::text;
use alloc::{string::String, vec::Vec};

/// Most text taken from one part and from a whole file
const MOST_TEXT: usize = 4 << 20;
const MOST_PARTS: usize = 2000;

fn n16(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn n32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn holds_text(name: &str) -> bool {
    matches!(name, "word/document.xml" | "content.xml" | "xl/sharedStrings.xml")
        || name.starts_with("ppt/slides/slide") && name.ends_with(".xml")
}

/// `unpack` gets deflated data and the most bytes it may return.
pub fn read(file: &[u8], unpack: impl Fn(&[u8], usize) -> Option<Vec<u8>>) -> Option<String> {
    let last = file.len().checked_sub(22)?;
    let end = (last.saturating_sub(65535)..=last).rev().find(|&at| file[at..].starts_with(b"PK\x05\x06"))?;
    let count = n16(file, end + 10)?;
    let mut at = n32(file, end + 16)?;
    let mut out = String::new();
    for _ in 0..count.min(MOST_PARTS) {
        let entry = file.get(at..)?;
        if !entry.starts_with(b"PK\x01\x02") {
            break;
        }
        let (method, packed) = (n16(entry, 10)?, n32(entry, 20)?);
        let (name, extra, note) = (n16(entry, 28)?, n16(entry, 30)?, n16(entry, 32)?);
        let start = n32(entry, 42)?;
        let title = entry.get(46..46 + name)?;
        at += 46 + name + extra + note;
        if !core::str::from_utf8(title).is_ok_and(holds_text) {
            continue;
        }
        let room = MOST_TEXT.saturating_sub(out.len());
        let Some(head) = file.get(start..).filter(|h| h.starts_with(b"PK\x03\x04")) else { continue };
        let from = 30 + n16(head, 26)? + n16(head, 28)?;
        let Some(data) = head.get(from..).and_then(|d| d.get(..packed)) else { continue };
        let part = match method {
            0 => data.get(..data.len().min(room)).map(Vec::from),
            8 => unpack(data, room),
            _ => None,
        };
        if let Some(xml) = part.as_deref().and_then(text::decode) {
            out.push_str(&text::without_tags(&xml, true));
            out.push(' ');
        }
        if out.len() >= MOST_TEXT {
            break;
        }
    }
    Some(out)
}
