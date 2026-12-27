//! From a ticket number to two computers that know each other by key.
//!
//! ```text
//! tester    share                    ->
//!           <-  share, first message of Noise      developer
//!           second message           ->            (is the number right?)
//!           <-  third message with the new place
//! ```
//!
//! The result of CPace goes into the opening of Noise, so its messages only
//! open if both know the number. The tester's side has to show that first.
//! So every guess reaches the developer's computer, which counts them.

use alloc::vec::Vec;

use libnoise::{Handshake, Key};

use crate::{
    cpace::{Run, Share},
    ticket::Ticket,
};

const PARTIES: &[u8] = b"\x06tester\x09developer";
/// Name of a place that only these two know.
pub type Place = [u8; 16];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrong {
    /// The message makes no sense.
    Broken,
    /// The other side has another number, or somebody changed something.
    Number,
}

/// What each side remembers for the rest of the visit.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Paired {
    pub theirs: Key,
    pub place: Place,
}

/// New, strong random numbers for one run, and the own key for this visit.
pub struct Fresh {
    pub own: Key,
    pub once: Key,
    pub scalar: [u8; 64],
}

pub struct Tester {
    run: Option<Run>,
    keys: (Key, Key),
    hand: Option<Handshake>,
}

impl Tester {
    /// `run` is the name of this try, new random numbers made up on this side.
    /// Returns the first message as well.
    pub fn new(ticket: &Ticket, run: &[u8], fresh: Fresh) -> (Self, Vec<u8>) {
        let run = Run::new(ticket.secret(), PARTIES, run, &fresh.scalar);
        let share = run.share.to_vec();
        (Self { run: Some(run), keys: (fresh.own, fresh.once), hand: None }, share)
    }

    pub fn answer(&mut self, message: &[u8]) -> Result<Vec<u8>, Wrong> {
        let (share, first) = message.split_first_chunk::<32>().ok_or(Wrong::Broken)?;
        let run = self.run.take().ok_or(Wrong::Broken)?;
        let agreed = run.finish(share, true).map_err(|_| Wrong::Broken)?;
        let mut hand = Handshake::new(false, self.keys.0, self.keys.1, &agreed);
        hand.read(first).map_err(|_| Wrong::Broken)?;
        let out = hand.write(&[]).map_err(|_| Wrong::Broken)?;
        self.hand = Some(hand);
        Ok(out)
    }

    pub fn finish(mut self, message: &[u8]) -> Result<Paired, Wrong> {
        let mut hand = self.hand.take().ok_or(Wrong::Broken)?;
        let place = hand.read(message).map_err(|_| Wrong::Number)?;
        let place = place.try_into().map_err(|_| Wrong::Broken)?;
        Ok(Paired { theirs: *hand.theirs().ok_or(Wrong::Broken)?, place })
    }
}

pub struct Developer {
    hand: Handshake,
}

impl Developer {
    pub fn new(ticket: &Ticket, run: &[u8], share: &[u8], fresh: Fresh) -> Result<(Self, Vec<u8>), Wrong> {
        let theirs: Share = share.try_into().map_err(|_| Wrong::Broken)?;
        let run = Run::new(ticket.secret(), PARTIES, run, &fresh.scalar);
        let mut out = run.share.to_vec();
        let agreed = run.finish(&theirs, false).map_err(|_| Wrong::Broken)?;
        let mut hand = Handshake::new(true, fresh.own, fresh.once, &agreed);
        out.extend(hand.write(&[]).map_err(|_| Wrong::Broken)?);
        Ok((Self { hand }, out))
    }

    /// `Wrong::Number` is one guess. Count it, see `Attempts`.
    pub fn finish(mut self, message: &[u8], place: Place) -> Result<(Paired, Vec<u8>), Wrong> {
        self.hand.read(message).map_err(|_| Wrong::Number)?;
        let theirs = *self.hand.theirs().ok_or(Wrong::Broken)?;
        let out = self.hand.write(&place).map_err(|_| Wrong::Broken)?;
        Ok((Paired { theirs, place }, out))
    }
}

/// How often a ticket may be tried.
#[derive(Clone, Debug)]
pub struct Attempts {
    begun: u32,
    wrong: u32,
    used: bool,
}

impl Attempts {
    pub const WRONG: u32 = 5;
    /// Runs that nobody finished tell nothing, but keep the computer busy.
    pub const BEGUN: u32 = 50;

    pub fn new() -> Self {
        Self { begun: 0, wrong: 0, used: false }
    }
    /// After a restart of the desk.
    pub fn with(begun: u32, wrong: u32) -> Self {
        Self { begun, wrong, used: false }
    }
    pub fn begun(&self) -> u32 {
        self.begun
    }
    pub fn wrong(&self) -> u32 {
        self.wrong
    }
    pub fn open(&self) -> bool {
        !self.used && self.wrong < Self::WRONG && self.begun < Self::BEGUN
    }
    /// Before an answer. False if the ticket is not valid any more.
    pub fn begin(&mut self) -> bool {
        let open = self.open();
        self.begun += open as u32;
        open
    }
    /// Has to be on the disk before the next message goes out. False if the
    /// ticket ended while this run went on: then nothing goes out.
    pub fn end(&mut self, right: bool) -> bool {
        let good = right && !self.used && self.wrong < Self::WRONG;
        self.used |= good;
        self.wrong += !right as u32;
        good
    }
}

impl Default for Attempts {
    fn default() -> Self {
        Self::new()
    }
}
