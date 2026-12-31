//! Small databases for the tests of the planner.
use super::Streams;
use alloc::{string::String, vec, vec::Vec};

/// Tables are given as columns of texts. Numbers follow a "#", those with four
/// bytes a "##".
pub(super) fn database(tables: &[(&str, &[&[&str]])]) -> Streams {
    let mut db = Streams::new();
    let (mut pool, mut data, mut ids) = (vec![0; 4], Vec::new(), Vec::new());
    for (name, columns) in tables {
        let mut out = Vec::new();
        for text in columns.iter().flat_map(|c| c.iter()) {
            if let Some(n) = text.strip_prefix("##") {
                out.extend_from_slice(&(n.parse::<u32>().unwrap() ^ 0x80000000).to_le_bytes());
                continue;
            }
            let word = if let Some(n) = text.strip_prefix('#') {
                n.parse::<u16>().unwrap() ^ 0x8000
            } else if text.is_empty() {
                0
            } else {
                if !ids.contains(text) {
                    pool.extend_from_slice(&(text.len() as u16).to_le_bytes());
                    pool.extend_from_slice(&1u16.to_le_bytes());
                    data.extend_from_slice(text.as_bytes());
                    ids.push(*text);
                }
                ids.iter().position(|t| t == text).unwrap() as u16 + 1
            };
            out.extend_from_slice(&word.to_le_bytes());
        }
        db.insert(String::from("!") + name, out);
    }
    db.insert("!_StringPool".into(), pool);
    db.insert("!_StringData".into(), data);
    db
}
