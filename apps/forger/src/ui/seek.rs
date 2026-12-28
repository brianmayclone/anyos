//! Finding something in the bag: words that are searched for, and whether only
//! what is there is shown, or only what is missing.

use alloc::string::String;
use alloc::vec::Vec;

/// Bytes of the longest search.
pub const MOST: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    #[default]
    All,
    /// What somebody has, or can make right now.
    Ready,
    Missing,
}

impl Show {
    pub const ALL: [Show; 3] = [Show::All, Show::Ready, Show::Missing];
}

#[derive(Default)]
pub struct Seek {
    pub text: String,
    /// Keys go into the search instead of to the game.
    pub writes: bool,
    pub show: Show,
    /// What is shown, by its number on the page. It stays as it is while
    /// somebody makes things, or the next click would hit something else.
    shown: Vec<usize>,
    of: Option<(u8, Show, String)>,
    since: u32,
}

/// How well the words fit: 0 by the name, 1 with what belongs to it.
fn rank(words: &str, name: &str, more: &str) -> Option<u8> {
    let low = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<String>();
    let (words, name, more) = (low(words), low(name), low(more));
    if words.split_whitespace().all(|w| name.contains(w)) {
        return Some(0);
    }
    words.split_whitespace().all(|w| name.contains(w) || more.contains(w)).then_some(1)
}

impl Seek {
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    /// Time since the list was made, so that long names start at their begin.
    pub fn age(&self, now: u32) -> u32 {
        now.wrapping_sub(self.since)
    }

    /// The bag is shut: the next time it shows everything of the kind chosen.
    pub fn shut(&mut self) {
        if self.of.take().is_some() || self.writes || !self.text.is_empty() {
            self.text.clear();
            self.writes = false;
            self.shown.clear();
        }
    }

    /// Make the list again if something else is wanted. `thing` tells of a
    /// number its name, what belongs to it, and whether it is ready. True if
    /// another list was open before.
    pub fn follow(&mut self, page: u8, count: usize, now: u32, thing: impl Fn(usize) -> (String, String, bool)) -> bool {
        if self.of.as_ref().is_some_and(|(p, show, text)| (*p, *show, text) == (page, self.show, &self.text)) {
            return false;
        }
        let mut found: Vec<(u8, usize)> = Vec::new();
        for i in 0..count {
            let (name, more, ready) = thing(i);
            let wanted = self.show == Show::All || (self.show == Show::Ready) == ready;
            if let Some(rank) = rank(&self.text, &name, &more).filter(|_| wanted) {
                found.push((rank, i));
            }
        }
        found.sort();
        self.shown = found.into_iter().map(|(_, i)| i).collect();
        self.since = now;
        self.of.replace((page, self.show, self.text.clone())).is_some()
    }

    pub fn write(&mut self, c: char) {
        if !c.is_control() && self.text.len() + c.len_utf8() <= MOST {
            self.text.push(c);
        }
    }
}

/// How far a text that is `over` too long has moved to the left: it stands,
/// runs to its end, stands again and begins anew.
pub fn glide(age: u32, over: i32) -> i32 {
    const STAND: u32 = 1500;
    /// Milliseconds for one point.
    const PACE: u32 = 33;
    let over = over.max(0) as u32;
    let at = age % (2 * STAND + over * PACE);
    (at.saturating_sub(STAND) / PACE).min(over) as i32
}
