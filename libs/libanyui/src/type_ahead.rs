//! Typing in an open menu or list selects the entry that starts with the text.
use alloc::string::String;

/// A longer pause starts a new word.
const PAUSE_MS: u32 = 1000;

#[derive(Default)]
pub(crate) struct TypeAhead {
    typed: String,
    at: u32,
}

impl TypeAhead {
    /// Whether a space belongs to the word, as in "New York".
    pub fn active(&self, now: u32) -> bool {
        !self.typed.is_empty() && now.wrapping_sub(self.at) < PAUSE_MS
    }

    /// The entry to select after `c`. `rows` are the entries that can be
    /// chosen. The same letter again goes on to the next entry with it.
    pub fn find<'a, R>(&mut self, c: char, now: u32, current: u32, rows: R) -> Option<u32>
    where
        R: Iterator<Item = (u32, &'a str)> + Clone,
    {
        if !self.active(now) {
            self.typed.clear();
        }
        self.at = now;
        self.typed.extend(c.to_lowercase());
        let first = self.typed.chars().next()?;
        let repeated = self.typed.chars().all(|c| c == first);
        let find = |text: &str, from: u32| {
            let matches = |row: &(u32, &str)| {
                let mut label = row.1.chars().flat_map(char::to_lowercase);
                text.chars().all(|c| label.next() == Some(c))
            };
            rows.clone().filter(matches).find(|row| row.0 >= from)
                .or_else(|| rows.clone().find(matches))
                .map(|row| row.0)
        };
        let single = self.typed.chars().count() == 1;
        find(&self.typed, if single { current + 1 } else { current })
            .or_else(|| repeated.then(|| find(first.encode_utf8(&mut [0; 4]), current + 1))?)
    }
}
