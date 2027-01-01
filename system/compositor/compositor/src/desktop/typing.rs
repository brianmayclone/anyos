//! What is typed while a program ends. Somebody in the middle of a word, maybe
//! a password, does not see at once that the window is gone. The rest of that
//! word must not reach the next window. Typing that begins later does.
//! Without other dependencies, so `tests/typing.rs` runs it on the host.

use alloc::vec::Vec;

/// Two keys that are further apart do not belong to the same word. Longer than
/// the time after which a key that is held repeats.
const PAUSE_MS: u32 = 600;
const CTRL: u32 = 2;
/// Alt and AltGr. Together with Ctrl they write characters.
const ALT: u32 = 4 | 16;
/// More keys are not held at once. Only a lost release gets here.
const MOST_HELD: usize = 16;

struct Held {
    key: u32,
    /// The window that got it, 0 for none
    window: u32,
    at: u32,
}

#[derive(Default)]
pub(crate) struct Typing {
    /// Somebody is signed in. The sign-in screen gets every key.
    session: bool,
    /// The window with a word that is not complete, and the time of its last key
    last: Option<(u32, u32)>,
    /// The last key of a word whose window is gone
    cut: Option<u32>,
    /// Keys with a character that are down
    held: Vec<Held>,
}

/// Ctrl with a letter is a command, not part of a word.
fn command(mods: u32) -> bool {
    mods & CTRL != 0 && mods & ALT == 0
}

impl Typing {
    /// A session begins or ends. Nothing of the one before is left.
    pub fn restart(&mut self, session: bool) {
        *self = Self { session, ..Self::default() };
    }

    /// `window` gets a key. Enter, Escape and commands complete what was typed.
    /// Keys without a character, such as Shift, neither begin nor complete it.
    pub fn typed(&mut self, window: u32, key: u32, chr: u32, mods: u32, now: u32) {
        if !self.session {
            return;
        }
        if chr == 0 {
            if let Some((_, at)) = self.last.as_mut().filter(|(w, at)| *w == window && now.wrapping_sub(*at) < PAUSE_MS) {
                *at = now;
            }
            return;
        }
        self.hold(key, window, now);
        self.last = (!command(mods) && !matches!(chr, 10 | 13 | 27)).then_some((window, now));
    }

    /// The program of `window`, which had the keyboard, has ended.
    pub fn ended(&mut self, window: u32, now: u32) {
        for held in self.held.iter_mut().filter(|h| h.window == window) {
            held.window = 0;
        }
        if let Some((_, at)) = self.last.take().filter(|&(w, at)| w == window && now.wrapping_sub(at) < PAUSE_MS) {
            self.cut = Some(at);
        }
    }

    /// Whether a key that is pressed now may go to the window in front.
    pub fn passes(&mut self, key: u32, chr: u32, mods: u32, now: u32) -> bool {
        if self.cut.is_some_and(|at| now.wrapping_sub(at) >= PAUSE_MS) {
            self.cut = None;
        }
        if chr == 0 {
            if let Some(at) = &mut self.cut {
                *at = now;
            }
            return true;
        }
        let repeats = self.held.iter().any(|h| h.key == key && h.window == 0 && now.wrapping_sub(h.at) < PAUSE_MS);
        if !repeats && (self.cut.is_none() || command(mods)) {
            return true;
        }
        if self.cut.is_some() {
            self.cut = Some(now);
        }
        self.hold(key, 0, now);
        false
    }

    /// Whether the window in front may learn that a key was released.
    pub fn released(&mut self, key: u32) -> bool {
        match self.held.iter().position(|h| h.key == key) {
            Some(at) => self.held.swap_remove(at).window != 0,
            None => true,
        }
    }

    fn hold(&mut self, key: u32, window: u32, at: u32) {
        self.held.retain(|h| h.key != key);
        if self.held.len() == MOST_HELD {
            self.held.remove(0);
        }
        self.held.push(Held { key, window, at });
    }
}
