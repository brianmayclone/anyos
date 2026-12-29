// SPDX-License-Identifier: MIT
//! The supplied i915 module at every start, once a one-boot trial has shown the
//! desktop. Every attempt is noted before it begins. A start that never gets as
//! far as a sign-in at the screen is therefore the last one.

use super::trial::{Card, Request};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready = 0,
    /// An attempt runs, or it ended without proving itself.
    Trying = 1,
    /// Off: the last attempt did not prove itself.
    Failed = 2,
    /// Off: another card, or another module, as after an update of anyOS.
    Changed = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lasting {
    pub request: Request,
    pub state: State,
}

const BYTES: usize = 60;

impl Lasting {
    pub fn record(self) -> [u8; BYTES] {
        let mut bytes = [0; BYTES];
        bytes[..4].copy_from_slice(b"I9A1");
        bytes[4..].copy_from_slice(&self.request.record());
        // The mark of the request inside carries the state.
        bytes[7] = self.state as u8;
        bytes
    }

    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != BYTES || &bytes[..4] != b"I9A1" {
            return None;
        }
        let state = match bytes[7] {
            0 => State::Ready,
            1 => State::Trying,
            2 => State::Failed,
            3 => State::Changed,
            _ => return None,
        };
        let mut request = [0; BYTES - 4];
        request.copy_from_slice(&bytes[4..]);
        request[3] = b'1';
        Request::parse(&request).map(|request| Self { request, state })
    }
}

/// Decides about this start. `save` has to reach the disk before it returns
/// true. Without the note a crash would repeat at every start.
///
/// A start with another choice in the menu, or a visit, changes nothing. It
/// does not excuse an attempt before it either.
pub fn begin<T>(
    bytes: &[u8],
    allowed: bool,
    current: impl FnOnce() -> Option<Card>,
    module: impl FnOnce() -> Option<(T, [u8; 32])>,
    mut save: impl FnMut(&[u8]) -> bool,
) -> Option<(Request, T)> {
    if !allowed {
        return None;
    }
    let Lasting { request, state } = Lasting::parse(bytes)?;
    let mut note = |state| save(&Lasting { request, state }.record());
    match state {
        State::Ready => {}
        State::Trying => {
            note(State::Failed);
            return None;
        }
        State::Failed | State::Changed => return None,
    }
    let found = (current() == Some(request.card)).then(module).flatten();
    let Some((image, _)) = found.filter(|(_, digest)| *digest == request.module) else {
        note(State::Changed);
        return None;
    };
    note(State::Trying).then_some((request, image))
}

/// The record to write once this attempt has proved itself. None if it was
/// switched off or requested anew in the meantime.
pub fn proved(bytes: &[u8], number: u64) -> Option<[u8; BYTES]> {
    let kept = Lasting::parse(bytes)?;
    (kept.state == State::Trying && kept.request.number == number).then(|| {
        Lasting {
            state: State::Ready,
            ..kept
        }
        .record()
    })
}

/// A dark screen must not count as working. Somebody has to have signed in at
/// this screen, and the card still has to show the desktop.
/// `since`: milliseconds since that sign-in. An orderly shutdown need not wait.
pub fn sound(since: Option<u32>, shows: bool, leaving: bool) -> bool {
    shows && since.is_some_and(|ms| leaving || ms >= 60_000)
}
