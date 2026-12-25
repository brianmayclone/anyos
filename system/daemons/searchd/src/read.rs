//! The words of one file.

use crate::{pace::Pace, store::Store};
use anyos_std::{fs, String, Vec};
use libsearch::{kind::Content, office, text};

/// Of longer texts only the beginning counts.
const MOST_TEXT: usize = 512 << 10;
const MOST_OFFICE: u64 = 16 << 20;
const MOST_WORDS: usize = 8000;
const PIECE: usize = 64 << 10;

/// Too large to read, so that only the name counts
pub fn too_large(content: Content, size: u64) -> bool {
    content == Content::Office && size > MOST_OFFICE
}

pub fn words(path: &str, content: Content, store: &Store, pace: &mut Pace) -> Vec<String> {
    let most = if content == Content::Office { MOST_OFFICE as usize } else { MOST_TEXT };
    let Some(data) = beginning(path, most, pace) else { return Vec::new() };
    let found = match content {
        Content::None => None,
        Content::Text => text::decode(&data).map(|t| text::distinct(&t, MOST_WORDS)),
        Content::Markup => text::decode(&data).map(|t| text::distinct(&text::without_tags(&t, false), MOST_WORDS)),
        Content::Office => {
            store.reading(path);
            let text = office::read(&data, libzip::inflate::inflate_with_limit);
            pace.rest();
            let words = text.map(|t| text::distinct(&t, MOST_WORDS));
            store.finished_reading();
            words
        }
    };
    pace.rest();
    found.unwrap_or_default()
}

fn beginning(path: &str, most: usize, pace: &mut Pace) -> Option<Vec<u8>> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut data = Vec::new();
    while data.len() < most {
        let at = data.len();
        data.resize(at + PIECE.min(most - at), 0);
        let n = fs::read(fd, &mut data[at..]);
        let n = if n == u32::MAX { 0 } else { n as usize };
        data.truncate(at + n);
        if n == 0 {
            break;
        }
        pace.rest();
    }
    fs::close(fd);
    Some(data)
}
