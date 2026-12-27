//! The connection of two that were paired before. It starts anew after every
//! interruption and restart, and only the known key gets in.

use alloc::vec::Vec;

use libnoise::{
    stream::{Stream, Wrong},
    Key,
};

const GREETING: &[u8] = b"anyOS assistance 1";
/// Longest message. A driver has to fit.
pub const MOST: usize = 4 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lost {
    /// Another version of the protocol.
    Version,
    /// Changed on the way, or longer than allowed.
    Broken,
    /// Somebody else.
    Stranger,
}

impl From<Wrong> for Lost {
    fn from(wrong: Wrong) -> Self {
        match wrong {
            Wrong::Stranger => Self::Version,
            Wrong::Broken => Self::Broken,
        }
    }
}

pub struct Link {
    stream: Stream,
    theirs: Key,
    known: bool,
    over: Option<Lost>,
    input: Vec<u8>,
}

impl Link {
    /// `calls` is true on the tester's side. `once` has to be new, strong
    /// random numbers for every connection.
    pub fn new(calls: bool, own: Key, once: Key, theirs: Key) -> Self {
        Self { stream: Stream::new(calls, own, once, GREETING), theirs, known: false, over: None, input: Vec::new() }
    }

    /// Whether the other side has proved who it is. Nothing can be sent before.
    pub fn ready(&self) -> bool {
        self.known && self.over.is_none()
    }

    /// Bytes for the relay.
    pub fn take(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.stream.out)
    }

    pub fn send(&mut self, message: &[u8]) -> Result<(), Lost> {
        if let Some(lost) = self.over {
            return Err(lost);
        }
        if !self.known || message.len() > MOST {
            return Err(Lost::Broken);
        }
        self.stream.send(&(message.len() as u32).to_le_bytes())?;
        Ok(self.stream.send(message)?)
    }

    /// Bytes from the relay. Complete messages come out.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, Lost> {
        if let Some(lost) = self.over {
            return Err(lost);
        }
        let out = self.work(bytes);
        if let Err(lost) = out {
            self.over = Some(lost);
            self.input = Vec::new();
        }
        out
    }

    fn work(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, Lost> {
        let plain = self.stream.receive(bytes)?;
        // The key is known before the first plain byte.
        if !self.known {
            match self.stream.theirs() {
                None => return Ok(Vec::new()),
                Some(key) if *key != self.theirs => return Err(Lost::Stranger),
                Some(_) => self.known = true,
            }
        }
        self.input.extend(plain);
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(head) = self.input[at..].first_chunk::<4>() {
            let n = u32::from_le_bytes(*head) as usize;
            if n > MOST {
                return Err(Lost::Broken);
            }
            let Some(message) = self.input.get(at + 4..at + 4 + n) else { break };
            out.push(message.to_vec());
            at += 4 + n;
        }
        self.input.drain(..at);
        Ok(out)
    }
}
