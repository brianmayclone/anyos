//! What is typed while a program ends. Somebody in the middle of a word, maybe
//! a password, does not see at once that the window is gone. The rest of that
//! word must not reach the next window. Typing that begins later does.
//! Without other dependencies, so `tests/typing.rs` runs it on the host.

/// Two keys that are further apart do not belong to the same word.
const PAUSE_MS: u32 = 600;
const CTRL: u32 = 2;
const ALT: u32 = 4;

#[derive(Default)]
pub(crate) struct Typing {
    /// The window that got the last key, if that was a character, and when
    last: Option<(u32, u32)>,
    /// The last key of a word whose window is gone
    cut: Option<u32>,
}

/// Ctrl with a letter is a command. With Alt as well it is AltGr.
fn text(chr: u32, mods: u32) -> bool {
    chr != 0 && mods & (CTRL | ALT) != CTRL
}

impl Typing {
    /// `window` gets a key. Enter and Escape complete what was typed.
    pub fn typed(&mut self, window: u32, chr: u32, mods: u32, now: u32) {
        self.last = (text(chr, mods) && chr >= 32 && chr != 127).then_some((window, now));
    }

    /// The program of `window`, which had the keyboard, has ended.
    pub fn ended(&mut self, window: u32, now: u32) {
        if let Some((_, at)) = self.last.take().filter(|&(w, at)| w == window && now.wrapping_sub(at) < PAUSE_MS) {
            self.cut = Some(at);
        }
    }

    /// Whether a key that is pressed now may go to the window in front.
    pub fn passes(&mut self, chr: u32, mods: u32, now: u32) -> bool {
        let Some(at) = self.cut else { return true };
        if now.wrapping_sub(at) >= PAUSE_MS {
            self.cut = None;
            return true;
        }
        if !text(chr, mods) {
            return true;
        }
        self.cut = Some(now);
        false
    }
}
