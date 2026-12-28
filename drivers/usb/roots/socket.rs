//! What happens at one socket of a controller

/// A broken device must not keep the computer busy.
const TRIES: u8 = 3;
/// A socket that did not get ready three times is asked less often.
const PAUSE_MS: u32 = 5000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Socket {
    attached: bool,
    tries: u8,
    unready: u8,
    last_ms: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub remove: bool,
    pub attach: bool,
}

impl Socket {
    /// `changed` also tells of a device that was swapped between two looks.
    pub fn see(&mut self, connected: bool, changed: bool, now_ms: u32) -> Step {
        let remove = self.attached && (!connected || changed);
        if remove {
            self.attached = false;
        }
        if !connected || changed {
            self.tries = 0;
            self.unready = 0;
        }
        let rested = self.unready < TRIES || now_ms.wrapping_sub(self.last_ms) >= PAUSE_MS;
        let attach = connected && !self.attached && self.tries < TRIES && rested;
        if attach {
            self.tries += 1;
            self.last_ms = now_ms;
        }
        Step { remove, attach }
    }
    /// The reset of the socket failed, so nobody has spoken to the device yet. That
    /// is no attempt, as some devices only get ready after a while.
    pub fn not_ready(&mut self) {
        self.tries = self.tries.saturating_sub(1);
        self.unready = self.unready.saturating_add(1);
    }
    /// The first attempts ask the device before it gets its address, as Windows
    /// does. The last one does without, for devices that only know that way.
    pub fn greets(&self) -> bool {
        self.tries < TRIES
    }
    pub fn attached(&mut self) {
        self.attached = true;
    }
}
