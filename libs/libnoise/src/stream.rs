//! A stream of bytes with all of the protocol inside: a greeting everybody
//! may read, the handshake, and then sealed pieces, each with its length.

use alloc::vec::Vec;

use crate::{Broken, Channel, Handshake, Key, TAG};

/// Bytes of a sealed piece. Small ones do not wait long for their end.
const PIECE: usize = 16 * 1024;
/// Nothing in the handshake is longer.
const OPENING: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrong {
    /// The other side speaks something else, or another version of it.
    Stranger,
    /// Something in between was changed.
    Broken,
}

impl From<Broken> for Wrong {
    fn from(_: Broken) -> Self {
        Self::Broken
    }
}

enum Stage {
    Greeting(Handshake),
    Opening(Handshake),
    Open(Channel),
    /// Nothing counts after something was wrong.
    Over(Wrong),
}

pub struct Stream {
    greeting: Vec<u8>,
    stage: Stage,
    input: Vec<u8>,
    /// Plain bytes that wait for the handshake.
    early: Vec<u8>,
    /// Bytes for the network.
    pub out: Vec<u8>,
}

fn piece(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u16).to_le_bytes());
    out.extend(bytes);
}

impl Stream {
    /// `greeting` names the protocol and its version and has to be the same
    /// on both sides. For the keys see `Handshake`.
    pub fn new(calls: bool, own: Key, once: Key, greeting: &[u8]) -> Self {
        let stage = Stage::Greeting(Handshake::new(calls, own, once, greeting));
        Self { greeting: Vec::from(greeting), stage, input: Vec::new(), early: Vec::new(), out: Vec::from(greeting) }
    }

    /// The proven key of the other side, once everything is agreed.
    pub fn theirs(&self) -> Option<&Key> {
        match &self.stage {
            Stage::Open(c) => Some(c.theirs()),
            _ => None,
        }
    }

    /// Bytes for the other side. They go out once it is known.
    pub fn send(&mut self, plain: &[u8]) -> Result<(), Wrong> {
        match &mut self.stage {
            Stage::Over(why) => return Err(*why),
            Stage::Open(c) => {
                for part in plain.chunks(PIECE) {
                    piece(&mut self.out, &c.seal(part)?);
                }
            }
            _ => self.early.extend(plain),
        }
        Ok(())
    }

    /// Bytes from the network. The plain ones come out.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<u8>, Wrong> {
        if let Stage::Over(why) = self.stage {
            return Err(why);
        }
        self.input.extend(bytes);
        let out = self.work();
        if let Err(why) = out {
            self.stage = Stage::Over(why);
            self.input = Vec::new();
        }
        out
    }

    fn work(&mut self) -> Result<Vec<u8>, Wrong> {
        let mut plain = Vec::new();
        let mut at = 0;
        if let Stage::Greeting(_) = self.stage {
            let n = self.input.len().min(self.greeting.len());
            // A stranger is noticed at its first wrong byte.
            if self.input[..n] != self.greeting[..n] {
                return Err(Wrong::Stranger);
            }
            if n < self.greeting.len() {
                return Ok(plain);
            }
            at = n;
            let Stage::Greeting(mut hand) = core::mem::replace(&mut self.stage, Stage::Over(Wrong::Broken)) else { return Err(Wrong::Broken) };
            if hand.writes() {
                piece(&mut self.out, &hand.write(&[])?);
            }
            self.stage = Stage::Opening(hand);
        }
        while let Some(head) = self.input[at..].first_chunk::<2>() {
            let n = u16::from_le_bytes(*head) as usize;
            let most = if matches!(self.stage, Stage::Open(_)) { PIECE + TAG } else { OPENING };
            // Before anything is kept for it.
            if n > most {
                return Err(Wrong::Broken);
            }
            let Some(body) = self.input.get(at + 2..at + 2 + n) else { break };
            match &mut self.stage {
                Stage::Open(c) => plain.extend(c.open(body)?),
                Stage::Opening(hand) => {
                    hand.read(body)?;
                    if hand.writes() {
                        piece(&mut self.out, &hand.write(&[])?);
                    }
                }
                _ => return Err(Wrong::Broken),
            }
            at += 2 + n;
            if matches!(&self.stage, Stage::Opening(hand) if hand.done()) {
                let Stage::Opening(hand) = core::mem::replace(&mut self.stage, Stage::Over(Wrong::Broken)) else { return Err(Wrong::Broken) };
                self.stage = Stage::Open(hand.finish()?);
                let early = core::mem::take(&mut self.early);
                self.send(&early)?;
            }
        }
        self.input.drain(..at);
        Ok(plain)
    }
}
