//! Keep a controller out of memory that no longer belongs to it.
//!
//! The buffer of a transfer that is given up goes back to its owner. If the
//! controller does not confirm that it has let go of the transfer, it could
//! still write there later, into the memory of someone else.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    Stopped,
    Reset,
    /// It answers nothing, so it was taken off the bus.
    CutOff,
}

/// `stop` and `reset` tell whether the controller confirmed them. `cut_off`
/// takes away its right to use memory at all, which it cannot refuse.
pub fn silence(stop: impl FnOnce() -> bool, reset: impl FnOnce() -> bool, cut_off: impl FnOnce()) -> Silence {
    if stop() {
        Silence::Stopped
    } else if reset() {
        Silence::Reset
    } else {
        cut_off();
        Silence::CutOff
    }
}

/// Take a transfer away from a controller that walks its lists all the time.
/// `unlink` takes it out and tells whether it was out already: a controller
/// that was just working on it can put it back once (UHCI 1.1, 3.4.1).
/// `frame` waits until the controller has begun a new frame, false if it does
/// not. The result is false if the controller may still use the transfer.
pub fn retire(mut unlink: impl FnMut() -> bool, mut frame: impl FnMut() -> bool) -> bool {
    unlink();
    for _ in 0..4 {
        // The first one can have begun before the transfer was taken out.
        if !frame() || !frame() {
            return false;
        }
        if unlink() {
            return true;
        }
    }
    false
}
