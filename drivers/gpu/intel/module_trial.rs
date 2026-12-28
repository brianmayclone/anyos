// SPDX-License-Identifier: MIT
//! A local request for one boot with the supplied i915 module.
//! Separate from the built-in blitter and from Remote Driver Assistance.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub at: [u8; 3],
    pub revision: u8,
    pub ids: [u16; 4],
}

// The module probes all matching functions. Never pick the first of several
// Intel display functions, including ones whose subsystem IDs are unknown.
pub fn candidate(mut displays: impl Iterator<Item = Option<Card>>) -> Option<Card> {
    let card = displays.next()??;
    (displays.next().is_none()
        && card.ids[..2] == [0x8086, 0x9b41]
        && card.at[1] < 32
        && card.at[2] == 0)
        .then_some(card)
}

pub fn allowed(params: &str, visiting: bool) -> bool {
    !visiting
        && !params
            .split_whitespace()
            .any(|arg| arg.starts_with("gpu=") || matches!(arg, "setup" | "nogui" | "nodrivers"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub card: Card,
    pub number: u64,
    pub module: [u8; 32],
}

impl Request {
    pub fn record(self) -> [u8; 56] {
        let mut bytes = [0; 56];
        bytes[..4].copy_from_slice(b"I9T1");
        bytes[4..7].copy_from_slice(&self.card.at);
        bytes[7] = self.card.revision;
        for (pair, id) in bytes[8..16].chunks_exact_mut(2).zip(self.card.ids) {
            pair.copy_from_slice(&id.to_le_bytes());
        }
        bytes[16..24].copy_from_slice(&self.number.to_le_bytes());
        bytes[24..].copy_from_slice(&self.module);
        bytes
    }

    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 56 || &bytes[..4] != b"I9T1" {
            return None;
        }
        let card = Card {
            at: bytes[4..7].try_into().ok()?,
            revision: bytes[7],
            ids: core::array::from_fn(|i| u16::from_le_bytes([bytes[8 + 2 * i], bytes[9 + 2 * i]])),
        };
        let number = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
        if number == 0 {
            return None;
        }
        Some(Self {
            card: candidate(core::iter::once(Some(card)))?,
            number,
            module: bytes[24..].try_into().ok()?,
        })
    }

    pub fn can_cancel(self, at: [u8; 3], number: u64) -> bool {
        self.card.at == at && self.number == number
    }
}

// Consume even malformed or superseded selections on a persistent system.
// Only the exact bytes checked here may subsequently be passed to the loader.
pub fn take<T>(
    bytes: &[u8],
    clear: impl FnOnce() -> bool,
    allowed: bool,
    current: impl FnOnce() -> Option<Card>,
    module: impl FnOnce() -> Option<(T, [u8; 32])>,
) -> Option<(Card, T)> {
    if bytes.is_empty() || !clear() || !allowed {
        return None;
    }
    let request = Request::parse(bytes)?;
    if current()? != request.card {
        return None;
    }
    let (image, digest) = module()?;
    (digest == request.module).then_some((request.card, image))
}
