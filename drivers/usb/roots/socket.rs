//! What happens at one socket of a controller

/// A broken device must not keep the computer busy.
const TRIES: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Socket {
    attached: bool,
    tries: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub remove: bool,
    pub attach: bool,
}

impl Socket {
    /// `changed` also tells of a device that was swapped between two looks.
    pub fn see(&mut self, connected: bool, changed: bool) -> Step {
        let remove = self.attached && (!connected || changed);
        if remove {
            self.attached = false;
        }
        if !connected || changed {
            self.tries = 0;
        }
        let attach = connected && !self.attached && self.tries < TRIES;
        self.tries += u8::from(attach);
        Step { remove, attach }
    }
    pub fn attached(&mut self) {
        self.attached = true;
    }
}
