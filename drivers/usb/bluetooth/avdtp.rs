// SPDX-License-Identifier: MIT
//! A2DP source. Select one free audio sink advertising SBC at the mixer's
//! native rate. Never configure a stream before a separate routing decision.
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Discover,
    Capabilities,
    Offered,
    Configure,
    Open,
    Media,
    Start,
    Active,
}

pub const SBC: [u8; 4] = [0x12, 0x15, 35, 35]; // 48 kHz, stereo, 16 blocks, 8 subbands, loudness
pub const FRAMES: usize = 6;
pub const FRAME_BYTES: usize = 82;
pub const MTU: usize = 13 + FRAMES * FRAME_BYTES;
pub struct Sink {
    pub state: State,
    candidates: u64,
    seid: u8,
    label: u8,
}
impl Sink {
    pub fn new() -> Self {
        Self {
            state: State::Discover,
            candidates: 0,
            seid: 0,
            label: 0x10,
        }
    }
    pub fn command(&self, out: &mut [u8; 16]) -> Option<usize> {
        use State::*;
        out[0] = self.label;
        out[2] = self.seid;
        let (id, n) = match self.state {
            Discover => (1, 2),
            Capabilities => (2, 3),
            Configure => {
                // INT SEID 1, Media Transport and Media Codec categories.
                out[3..10].copy_from_slice(&[4, 1, 0, 7, 6, 0, 0]);
                out[10..14].copy_from_slice(&SBC);
                (3, 14)
            }
            Open => (6, 3),
            Start => (7, 3),
            _ => return None,
        };
        out[1] = id;
        Some(n)
    }
    fn candidate(&mut self) -> Option<State> {
        let i = self.candidates.trailing_zeros();
        if i >= 63 {
            return None;
        }
        self.seid = (i << 2) as u8;
        self.candidates &= self.candidates - 1;
        Some(State::Capabilities)
    }
    pub fn receive(&mut self, data: &[u8]) -> Option<()> {
        use State::*;
        let mut cmd = [0; 16];
        self.command(&mut cmd)?;
        // Single-packet response with matching transaction and signal ID.
        if data.len() < 2 || data[0] != self.label | 2 || data[1] != cmd[1] {
            return None;
        }
        let body = &data[2..];
        self.state = match self.state {
            Discover if body.len() % 2 == 0 => {
                for sep in body.chunks_exact(2) {
                    let i = sep[0] >> 2;
                    if (1..=62).contains(&i) && sep[0] & 3 == 0 && sep[1] == 8 {
                        self.candidates |= 1u64 << i;
                    }
                }
                self.candidate()?
            }
            Capabilities if compatible(body)? => Offered,
            Capabilities => self.candidate()?,
            Configure if body.is_empty() => Open,
            Open if body.is_empty() => Media,
            Start if body.is_empty() => Active,
            _ => return None,
        };
        self.label = self.label.wrapping_add(0x10);
        Some(())
    }
}
fn compatible(mut bytes: &[u8]) -> Option<bool> {
    let mut transport = false;
    let mut codec = false;
    while !bytes.is_empty() {
        let n = *bytes.get(1)? as usize;
        let payload = bytes.get(2..2 + n)?;
        match (bytes[0], payload) {
            (1, []) => transport = true,
            (7, [0, 0, f, params, min, max]) => {
                codec = f & SBC[0] == SBC[0]
                    && params & SBC[1] == SBC[1]
                    && (2..=SBC[2]).contains(min)
                    && *max >= SBC[3];
            }
            _ => {}
        }
        bytes = &bytes[2 + n..];
    }
    Some(transport && codec)
}
