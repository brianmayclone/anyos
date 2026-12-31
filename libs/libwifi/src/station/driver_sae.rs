// SPDX-License-Identifier: MIT
//! SAE with a driver that sends and repeats the frames itself but asks for
//! their contents, as Windows drivers do.
use super::{Error, Prepared, SaeExchange, Target};
use alloc::vec::Vec;
use wpa_core::{AuthFrameRx, NonceSource, SaeRejectReason, SaeStatus, SaeTimeout, SaeUpdates};

const SCALAR: usize = 32;
const ELEMENT: usize = 64;
/// The proof of the other side did not match, IEEE 802.11 table 9-50
const CHALLENGE_FAILURE: u16 = 15;

/// What the driver has to do next
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Go on waiting. The frame did not belong here.
    Wait,
    Commit(Commit),
    Confirm { number: u16, confirm: Vec<u8> },
    Accepted,
    /// The access point refused, because of the password or something else.
    Rejected { password: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub group: u16,
    /// Demanded by a busy access point
    pub token: Vec<u8>,
    pub scalar: Vec<u8>,
    pub element: Vec<u8>,
}
impl Commit {
    /// Body with the fields of the looping method
    fn parse(body: &[u8]) -> Option<Self> {
        let (group, rest) = body.split_at_checked(2)?;
        let (token, rest) = rest.split_at_checked(rest.len().checked_sub(SCALAR + ELEMENT)?)?;
        let (scalar, element) = rest.split_at(SCALAR);
        Some(Self {
            group: u16::from_le_bytes([group[0], group[1]]),
            token: token.to_vec(),
            scalar: scalar.to_vec(),
            element: element.to_vec(),
        })
    }
}

pub struct DriverSae {
    exchange: SaeExchange,
    timer: Option<SaeTimeout>,
    commit: Commit,
}

impl DriverSae {
    /// These drivers know only the looping method.
    pub fn start(
        mut target: Target<'_>,
        password: &[u8],
        source: &mut impl NonceSource,
    ) -> Result<Self, Error> {
        target.radio.sae_loop_only = true;
        let (exchange, first) = target.sae(password, source)?;
        let commit = first.frames().first().and_then(|frame| Commit::parse(frame.body()));
        Ok(Self { exchange, timer: first.timeout, commit: commit.ok_or(Error::Authentication)? })
    }

    /// The current commit, as often as the driver asks for it
    pub fn commit(&self) -> Commit {
        self.commit.clone()
    }

    /// An authentication frame, with or without its 802.11 header
    pub fn receive(&mut self, frame: &[u8]) -> Step {
        let body = match frame {
            [3, 0, ..] => frame,
            [0xb0, ..] => frame.get(24..).filter(|b| b.starts_with(&[3, 0])).unwrap_or(&[]),
            _ => &[],
        };
        let [_, _, s0, s1, c0, c1, body @ ..] = body else { return Step::Wait };
        let frame = AuthFrameRx {
            seq: u16::from_le_bytes([*s0, *s1]),
            status_code: u16::from_le_bytes([*c0, *c1]),
            body,
        };
        let updates = self.exchange.sae.handle_frame(self.exchange.peer, frame);
        self.step(updates)
    }

    /// The driver repeats its confirm, which needs a new number.
    pub fn repeat_confirm(&mut self) -> Step {
        let Some(timer) = self.timer else { return Step::Wait };
        let updates = self.exchange.sae.handle_timeout(timer);
        self.step(updates)
    }

    fn step(&mut self, updates: SaeUpdates) -> Step {
        self.timer = updates.timeout;
        match updates.status {
            SaeStatus::Accepted => return Step::Accepted,
            SaeStatus::Rejected(why) => {
                let password = why == SaeRejectReason::PeerRejected(CHALLENGE_FAILURE);
                return Step::Rejected { password };
            }
            SaeStatus::Authenticating => {}
        }
        // Repeated commits travel ahead of the confirm. The driver has them.
        let Some(frame) = updates.frames().last() else { return Step::Wait };
        match (frame.seq, frame.body()) {
            (1, body) => match Commit::parse(body) {
                Some(commit) => {
                    self.commit = commit.clone();
                    Step::Commit(commit)
                }
                None => Step::Rejected { password: false },
            },
            (_, [n0, n1, confirm @ ..]) => Step::Confirm {
                number: u16::from_le_bytes([*n0, *n1]),
                confirm: confirm.to_vec(),
            },
            _ => Step::Wait,
        }
    }

    pub fn finish(self) -> Result<Prepared, Error> {
        self.exchange.finish()
    }
}
