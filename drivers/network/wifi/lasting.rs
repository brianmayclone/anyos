// SPDX-License-Identifier: MIT
//! A built-in Wi-Fi driver at every start, once a one-boot trial has connected.
//! Every attempt is noted before it begins. One that does not prove itself is
//! the last one, whether it was refused, ended early or took the computer along.
use super::trial::Adapter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready = 1,
    /// An attempt runs, or it ended without proving itself.
    Trying = 2,
    /// Off: the last attempt did not prove itself.
    Failed = 3,
}

pub fn record(card: Adapter, state: State) -> [u8; 16] {
    let mut bytes = card.record();
    bytes[2] = b'A';
    bytes[3] = b'0' + state as u8;
    bytes
}

/// What is noted for this adapter
pub fn state(bytes: &[u8], card: Adapter) -> Option<State> {
    [State::Ready, State::Trying, State::Failed].into_iter().find(|state| bytes == record(card, *state))
}

/// Decides about this start. `save` has to reach the disk before it returns
/// true. Without the note a crash would repeat at every start. A start without
/// added drivers changes nothing.
pub fn begin(
    bytes: &[u8],
    allowed: bool,
    mut devices: impl Iterator<Item = Adapter>,
    mut save: impl FnMut(&[u8]) -> bool,
) -> Option<Adapter> {
    if !allowed || bytes.is_empty() {
        return None;
    }
    let (card, state) = devices.find_map(|card| Some((card, state(bytes, card)?)))?;
    match state {
        State::Ready => save(&record(card, State::Trying)).then_some(card),
        State::Trying => {
            save(&record(card, State::Failed));
            None
        }
        State::Failed => None,
    }
}

/// How long the radio has to run before a start counts as successful, and how
/// long it may be away before the driver counts as failed after all
const PROOF: u32 = 60_000;

/// Follows the driver through one start.
pub struct Watch {
    proved: bool,
    /// Since when the radio has been in the present state
    since: Option<(bool, u32)>,
    looked: u32,
}
/// Nobody looks while the computer sleeps, and that time does not count.
const ASLEEP: u32 = 10_000;

impl Watch {
    pub const fn new() -> Self {
        Self { proved: false, since: None, looked: 0 }
    }
    /// `now` in milliseconds, which may wrap. The state to note, if there is
    /// something new. An orderly shutdown need not wait.
    pub fn look(&mut self, runs: bool, now: u32, leaving: bool) -> Option<State> {
        let awake = now.wrapping_sub(core::mem::replace(&mut self.looked, now)) < ASLEEP;
        let since = match self.since {
            Some((before, since)) if before == runs && awake => since,
            _ => now,
        };
        self.since = Some((runs, since));
        let long = now.wrapping_sub(since) >= PROOF;
        if runs != self.proved && (long || runs && leaving) {
            self.proved = runs;
            return Some(if runs { State::Ready } else { State::Failed });
        }
        None
    }
}

/// The record to write for that. `None` if the user has decided otherwise in
/// the meantime.
pub fn note(bytes: &[u8], card: Adapter, new: State) -> Option<[u8; 16]> {
    let old = state(bytes, card)?;
    (old != new && old != State::Failed).then(|| record(card, new))
}
