//! Where the reader was on the pages of a tab.
//!
//! A new page starts at its top. Going back, going forward and reloading
//! return to the place that was left (HTML, 7.4.6.2), as soon as the page has
//! grown that far.

use alloc::vec::Vec;

/// A page that stays shorter than before is not waited for any longer.
const PATIENCE_MS: u32 = 8_000;

#[derive(Default)]
pub struct Places {
    /// For every entry of the history. `None`: the page takes care itself.
    entries: Vec<Option<i32>>,
    /// The entry on the screen.
    shown: Option<usize>,
    revisited: bool,
    wanted: Option<Wanted>,
}

struct Wanted {
    top: i32,
    /// The view stands here until the page is long enough.
    from: i32,
    since: u32,
}

impl Places {
    /// The page on the screen is left at `top`.
    pub fn leave(&mut self, top: Option<i32>) {
        let Some(entry) = self.shown else { return };
        // Whoever leaves before the page was long enough wants the old place.
        let top = self.wanted.take().map_or(top, |wanted| Some(wanted.top));
        if self.entries.len() <= entry {
            self.entries.resize(entry + 1, Some(0));
        }
        self.entries[entry] = top;
    }

    /// Keep later scroll positions aligned when a replacement changes
    /// whether the current page can appear in history.
    pub fn removed(&mut self, entry: usize) {
        if entry < self.entries.len() {
            self.entries.remove(entry);
        }
    }

    pub fn inserted(&mut self, entry: usize) {
        if entry < self.entries.len() {
            self.entries.insert(entry, Some(0));
        }
    }

    /// The history got a new entry; those behind it are gone.
    pub fn added(&mut self, entry: usize) {
        self.entries.truncate(entry);
    }

    /// `entry` is on the screen now, with the view at `from`.
    pub fn show(&mut self, entry: Option<usize>, revisited: bool, from: i32, now: u32) {
        self.shown = entry;
        self.revisited = revisited;
        self.wanted = entry
            .filter(|_| revisited)
            .and_then(|entry| self.entries.get(entry).copied().flatten())
            .filter(|top| *top != from)
            .map(|top| Wanted { top, from, since: now });
    }

    /// Whether the page was opened again. Its fragment does not count then.
    pub fn revisited(&self) -> bool {
        self.revisited
    }

    pub fn waiting(&self) -> bool {
        self.wanted.is_some()
    }

    /// Where the view has to go now. `limit` is the lowest place it can take.
    pub fn step(&mut self, top: i32, limit: i32, now: u32) -> Option<i32> {
        let wanted = self.wanted.as_ref()?;
        if top != wanted.from {
            // The reader or the page has gone somewhere else meanwhile.
            self.wanted = None;
            return None;
        }
        if wanted.top > limit && now.wrapping_sub(wanted.since) < PATIENCE_MS {
            return None;
        }
        self.wanted.take().map(|wanted| wanted.top.min(limit).max(0))
    }
}
