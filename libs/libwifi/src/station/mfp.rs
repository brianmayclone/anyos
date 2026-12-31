// SPDX-License-Identifier: MIT
//! Protected management frames in software (IEEE 802.11-2020, 11.13, 12.5.3
//! and 12.5.4): BIP-CMAC-128 for group frames, and SA Query, with which both
//! sides find out whether a plain "goodbye" was meant seriously.
use aes::{
    cipher::{BlockCipherEncrypt, KeyInit},
    Aes128,
};
use wpa_core::Igtk;
use zeroize::Zeroizing;

pub(crate) const DISASSOCIATION: u8 = 0xa0;
pub(crate) const DEAUTHENTICATION: u8 = 0xc0;
pub(crate) const ACTION: u8 = 0xd0;
const SA_QUERY: u8 = 8;
/// Element, length, key number, packet number, code
const MMIE: usize = 18;

struct Slot {
    key: Zeroizing<[u8; 16]>,
    rx: u64,
}

/// Keys of management frames to everyone, numbers four and five
#[derive(Default)]
pub(crate) struct Shield([Option<Slot>; 2]);

fn number(ipn: &[u8]) -> u64 {
    ipn.iter().rev().fold(0, |n, byte| n << 8 | u64::from(*byte))
}

/// AES-CMAC (RFC 4493)
fn cmac(key: &[u8; 16], parts: [&[u8]; 3]) -> [u8; 16] {
    let cipher = Aes128::new(key.into());
    let mut block = [0u8; 16];
    let encrypt = |block: &mut [u8; 16]| cipher.encrypt_block(block.into());
    let twice = |v: [u8; 16]| {
        let n = u128::from_be_bytes(v);
        (n << 1 ^ if n >> 127 != 0 { 0x87 } else { 0 }).to_be_bytes()
    };
    let mut last = [0u8; 16];
    encrypt(&mut last);
    let whole = twice(last);
    let total: usize = parts.iter().map(|p| p.len()).sum();
    for (i, byte) in parts.into_iter().flatten().enumerate() {
        if i > 0 && i % 16 == 0 {
            encrypt(&mut block);
        }
        block[i % 16] ^= byte;
    }
    let mask = if total > 0 && total % 16 == 0 {
        whole
    } else {
        block[total % 16] ^= 0x80;
        twice(whole)
    };
    block.iter_mut().zip(mask).for_each(|(b, m)| *b ^= m);
    encrypt(&mut block);
    block
}

impl Shield {
    pub(crate) fn install(&mut self, key: &Igtk) -> bool {
        let Some(slot) = usize::from(key.key_id).checked_sub(4).and_then(|i| self.0.get_mut(i)) else {
            return false;
        };
        *slot = Some(Slot { key: Zeroizing::new(*key.bytes()), rx: number(&key.ipn) });
        true
    }

    /// Whether this management frame to everyone is genuine and new
    pub(crate) fn genuine(&mut self, frame: &[u8]) -> bool {
        let Some(at) = frame.len().checked_sub(MMIE).filter(|at| *at >= 24) else { return false };
        let (text, element) = frame.split_at(at);
        if element[..2] != [76, 16] {
            return false;
        }
        let id = usize::from(u16::from_le_bytes([element[2], element[3]]));
        let slot = id.checked_sub(4).and_then(|i| self.0.get_mut(i)).and_then(Option::as_mut);
        let Some(slot) = slot else { return false };
        let ipn = number(&element[4..10]);
        if ipn <= slot.rx {
            return false;
        }
        // The bits for repetition, sleep and more data may change on the way.
        let mut head = [0; 20];
        head[..2].copy_from_slice(&[text[0], text[1] & 0xc7]);
        head[2..].copy_from_slice(&text[4..22]);
        let mut tail = [0; MMIE];
        tail[..10].copy_from_slice(&element[..10]);
        let code = cmac(&slot.key, [&head, &text[24..], &tail]);
        let good = code.iter().zip(&element[10..]).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
        if good {
            slot.rx = ipn;
        }
        good
    }
}

/// SA Query of the station. Without an answer the session is gone at the
/// access point, for instance after its restart.
pub(crate) struct Query {
    id: u16,
    since: u64,
    asked: u64,
}

const REPEAT_MS: u64 = 200;
const LIMIT_MS: u64 = 1000;

pub(crate) enum Next {
    Wait,
    Ask([u8; 4]),
    Lost,
}

impl Query {
    pub(crate) fn new(id: u16, now: u64) -> (Self, [u8; 4]) {
        (Self { id, since: now, asked: now }, message(0, id.to_le_bytes()))
    }
    pub(crate) fn tick(&mut self, now: u64) -> Next {
        if now.saturating_sub(self.since) >= LIMIT_MS {
            Next::Lost
        } else if now.saturating_sub(self.asked) >= REPEAT_MS {
            self.asked = now;
            Next::Ask(message(0, self.id.to_le_bytes()))
        } else {
            Next::Wait
        }
    }
    pub(crate) fn answered(&self, id: [u8; 2]) -> bool {
        self.id.to_le_bytes() == id
    }
}

fn message(kind: u8, [a, b]: [u8; 2]) -> [u8; 4] {
    [SA_QUERY, kind, a, b]
}

pub(crate) enum Request {
    /// The access point asks: this is the reply.
    Reply([u8; 4]),
    Answer([u8; 2]),
}

/// Body of an action frame
pub(crate) fn sa_query(body: &[u8]) -> Option<Request> {
    match *body {
        [SA_QUERY, 0, a, b, ..] => Some(Request::Reply(message(1, [a, b]))),
        [SA_QUERY, 1, a, b, ..] => Some(Request::Answer([a, b])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 4493, section 4
    #[test]
    fn cmac_examples() {
        let key = 0x2b7e151628aed2a6abf7158809cf4f3c_u128.to_be_bytes();
        let text: [u128; 4] = [
            0x6bc1bee22e409f96e93d7e117393172a,
            0xae2d8a571e03ac9c9eb76fac45af8e51,
            0x30c81c46a35ce411e5fbc1191a0a52ef,
            0xf69f2445df4f9b17ad2b417be66c3710,
        ];
        let text: alloc::vec::Vec<u8> = text.into_iter().flat_map(u128::to_be_bytes).collect();
        for (n, code) in [
            (0, 0xbb1d6929e95937287fa37d129b756746),
            (16, 0x070a16b46b4d4144f79bdd9dd04a287c),
            (40, 0xdfa66747de9ae63030ca32611497c827),
            (64, 0x51f0bebf7e3b9d92fc49741779363cfe_u128),
        ] {
            let (a, b) = text[..n].split_at(n / 3);
            assert_eq!(cmac(&key, [a, b, &[]]), code.to_be_bytes(), "{n}");
        }
    }
}
