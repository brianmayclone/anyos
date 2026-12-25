//! Answers to what somebody types.

use crate::format::{files_of, Index, Source, Words};
use crate::{kind::Kind, text};
use alloc::{string::String, vec::Vec};

/// Words looked at for the beginning of one word
const MOST_WORDS: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    /// Found by what is in the file, not by its name
    pub by_content: bool,
}

fn small(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// `needle` is in small letters.
fn position(name: &str, needle: &str) -> Option<usize> {
    if name.is_ascii() {
        return name.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()));
    }
    small(name).find(needle)
}

impl<S: Source> Index<S> {
    /// Best hits first: names that start with the text, names with all its
    /// words, then files with these words. Newer files come first.
    pub fn search(&self, query: &str, most: usize) -> Vec<Hit> {
        let query = small(query.trim());
        let parts: Vec<&str> = query.split_whitespace().collect();
        if parts.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u8, u32, u32)> = Vec::new();
        for (i, record) in self.records.iter().enumerate() {
            let name = self.path(i).rsplit('/').next().unwrap_or("");
            let Some(first) = position(name, parts[0]) else { continue };
            if parts[1..].iter().all(|part| position(name, part).is_some()) {
                found.push((u8::from(first != 0), !record.time, i as u32));
            }
        }
        found.sort_unstable();
        found.truncate(most);
        let by_name = found.len();
        for file in self.with_words(&query) {
            if !found[..by_name].iter().any(|f| f.2 == file) {
                if let Some(record) = self.records.get(file as usize) {
                    found.push((2, !record.time, file));
                }
            }
        }
        found[by_name..].sort_unstable();
        // Both kinds of hits get their share.
        found.truncate(by_name + most);
        found
            .into_iter()
            .map(|(rank, _, file)| {
                let record = &self.records[file as usize];
                Hit {
                    path: String::from(self.path(file as usize)),
                    kind: Kind::from_number(record.kind),
                    size: record.size,
                    by_content: rank == 2,
                }
            })
            .collect()
    }

    /// Files that have a word with each of these beginnings.
    fn with_words(&self, query: &str) -> Vec<u32> {
        let mut beginnings = Vec::new();
        text::words(query, |word| beginnings.push(String::from(word)));
        // The longest one leaves the fewest files.
        beginnings.sort_unstable_by_key(|w| core::cmp::Reverse(w.len()));
        // Two letters are in nearly every file.
        if beginnings.first().is_none_or(|w| w.chars().count() < 3) {
            return Vec::new();
        }
        let mut result: Option<Vec<u32>> = None;
        for word in &beginnings {
            let files = self.starting_with(word);
            let both = match result {
                None => files,
                Some(before) => before.into_iter().filter(|f| files.binary_search(f).is_ok()).collect(),
            };
            if both.is_empty() {
                return both;
            }
            result = Some(both);
        }
        result.unwrap_or_default()
    }

    fn starting_with(&self, start: &str) -> Vec<u32> {
        let first = self.heads.partition_point(|h| h.0.as_str() <= start).saturating_sub(1);
        let mut files = Vec::new();
        let mut seen = 0;
        'blocks: for i in first..self.heads.len() {
            let Some(data) = self.block(i) else { break };
            for (word, list) in Words::new(&data) {
                if word.starts_with(start) {
                    files.extend(files_of(list));
                    seen += 1;
                    if seen >= MOST_WORDS {
                        break 'blocks;
                    }
                } else if word > start {
                    break 'blocks;
                }
            }
        }
        files.sort_unstable();
        files.dedup();
        files
    }
}
