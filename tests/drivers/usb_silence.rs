// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/usb_silence.rs
//!
//! A controller that does not let go of a transfer must not reach the buffer
//! after it went back to its owner.
#[path = "../../drivers/usb/silence.rs"]
mod silence;
use silence::{retire, silence, Silence};
use std::cell::RefCell;

#[derive(Default)]
struct Controller {
    obeys_stop: bool,
    obeys_reset: bool,
    /// Frames until it stops counting
    frames: Option<u32>,
    /// Puts the transfer back so many times
    stubborn: u32,

    off: bool,
    linked: bool,
    buffer: u32,
}
impl Controller {
    /// One frame. A transfer that is still in the list writes.
    fn frame(&mut self) -> bool {
        if self.off {
            return false;
        }
        self.buffer += u32::from(self.linked);
        if self.stubborn > 0 {
            self.stubborn -= 1;
            self.linked = true;
        }
        match &mut self.frames {
            Some(0) => false,
            Some(n) => {
                *n -= 1;
                true
            }
            None => true,
        }
    }
    fn unlink(&mut self) -> bool {
        !std::mem::replace(&mut self.linked, false)
    }
}

/// What the drivers do. Returns how it ended and what is written afterwards.
fn give_up(c: Controller) -> (Option<Silence>, u32) {
    let c = RefCell::new(Controller { linked: true, ..c });
    let end = if retire(|| c.borrow_mut().unlink(), || c.borrow_mut().frame()) {
        None
    } else {
        Some(silence(
            || {
                let mut c = c.borrow_mut();
                c.off |= c.obeys_stop;
                c.obeys_stop
            },
            || {
                let mut c = c.borrow_mut();
                c.off |= c.obeys_reset;
                c.obeys_reset
            },
            || c.borrow_mut().off = true,
        ))
    };
    // The buffer has a new owner now.
    let mut c = c.into_inner();
    c.buffer = 0;
    c.stubborn = 0;
    for _ in 0..10 {
        c.frame();
    }
    (end, c.buffer)
}

#[test]
fn a_healthy_controller_goes_on() {
    assert_eq!(give_up(Controller::default()), (None, 0));
    // It was working on the transfer and has put it back.
    for stubborn in 1..=4 {
        assert_eq!(give_up(Controller { stubborn, ..Default::default() }), (None, 0), "{stubborn}");
    }
}

#[test]
fn one_that_does_not_let_go_is_switched_off() {
    for frames in [Some(0), Some(1), None] {
        let stuck = || Controller { frames, stubborn: 1000, ..Default::default() };
        let end = |c| give_up(c);
        assert_eq!(end(Controller { obeys_stop: true, ..stuck() }), (Some(Silence::Stopped), 0));
        assert_eq!(end(Controller { obeys_reset: true, ..stuck() }), (Some(Silence::Reset), 0));
        assert_eq!(end(stuck()), (Some(Silence::CutOff), 0));
    }
}
