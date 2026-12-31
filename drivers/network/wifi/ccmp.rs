// SPDX-License-Identifier: MIT
//! WPA2 CCMP-128 infrastructure MPDUs. The station owns a port for one
//! association. Radio workers supply ordered RX frames without FCS or padding.
//! Group frames may use TKIP. No fragmentation, A-MSDU or four-address frames.
use super::{
    mfp::Shield,
    tkip::{self, Verdict},
};
use ccm::{
    consts::{U13, U8},
    AeadInOut, Ccm, KeyInit,
};
use wpa_core::{Cipher, InstallKey, KeyType};
use zeroize::Zeroize;

type Ccmp = Ccm<aes::Aes128, U8, U13>;
const MAX_PN: u64 = (1 << 48) - 1;
const SNAP: [u8; 6] = [0xaa, 0xaa, 3, 0, 0, 0];

struct Slot {
    cipher: Ccmp,
    rx: [u64; 17], // sixteen QoS traffic identifiers plus non-QoS
}

enum Group {
    Ccmp(Slot),
    Tkip(tkip::Slot),
}

/// What an authenticated frame carried
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// Ethernet frame of this length in the output buffer
    Data(usize),
    /// The same for a message of the key exchange
    Keys(usize),
    /// A group frame with a forged Michael code
    Forged,
}

pub(crate) struct Port {
    station: [u8; 6],
    peer: [u8; 6],
    pair: Option<Slot>,
    group: [Option<Group>; 4],
    pn: u64,
    /// Last packet number of protected management frames to this station
    management: u64,
    pub(crate) shield: Shield,
}

fn nonce(sender: &[u8; 6], tid: u8, pn: u64) -> [u8; 13] {
    let mut bytes = [0; 13];
    bytes[0] = tid;
    bytes[1..7].copy_from_slice(sender);
    bytes[7..].copy_from_slice(&pn.to_be_bytes()[2..]);
    bytes
}

// IEEE 802.11 CCMP additional authenticated data for 3-address data frames.
// Mutable retry, power, more-data, sequence and QoS fields are masked.
fn aad(header: &[u8], tid: u8) -> [u8; 24] {
    let mut data = [0; 24];
    data[0] = header[0] & 0x8f;
    data[1] = header[1] & 0xc7;
    data[2..20].copy_from_slice(&header[4..22]);
    data[22] = tid;
    data
}

/// Marks management frames in the nonce, in place of a traffic class
const MANAGEMENT: u8 = 0x10;

// Unlike in data frames, the whole frame type counts.
fn management_aad(header: &[u8]) -> [u8; 22] {
    let mut data = [0; 22];
    data[0] = header[0];
    data[1] = header[1] & 0xc7;
    data[2..20].copy_from_slice(&header[4..22]);
    data
}

impl Port {
    pub(crate) fn new(station: [u8; 6], peer: [u8; 6]) -> Self {
        Self {
            station,
            peer,
            pair: None,
            group: [None, None, None, None],
            pn: 0,
            management: 0,
            shield: Shield::default(),
        }
    }

    pub(crate) fn station(&self) -> [u8; 6] {
        self.station
    }

    pub(crate) fn install(&mut self, key: &InstallKey) -> bool {
        let rsc = u64::from_le_bytes(key.rsc);
        if rsc > MAX_PN {
            return false;
        }
        let ccmp = || {
            let cipher = Ccmp::new_from_slice(key.bytes()).ok()?;
            Some(Slot { cipher, rx: [rsc; 17] })
        };
        match (key.kind, key.cipher) {
            // Require a fresh association instead of resetting replay state.
            (KeyType::Pairwise, Cipher::Ccmp128) if key.index == 0 && self.pair.is_none() => {
                self.pair = ccmp();
                self.pair.is_some()
            }
            // An access point takes turns between two indices. The key
            // exchange never hands out a group key for a second time.
            (KeyType::Group, cipher) if key.index < 4 => {
                let slot = match cipher {
                    Cipher::Ccmp128 => ccmp().map(Group::Ccmp),
                    Cipher::Tkip => tkip::Slot::new(key.bytes(), rsc).map(Group::Tkip),
                };
                let good = slot.is_some();
                self.group[usize::from(key.index)] = slot;
                good
            }
            _ => false,
        }
    }

    pub(crate) fn transmit(&mut self, eth: &[u8], sequence: u16, out: &mut [u8]) -> Option<usize> {
        if eth.get(12..14)? == [0x88, 0x8e] {
            return None;
        }
        self.seal(eth, sequence, out)
    }

    /// Like `transmit`, also for messages of the key exchange
    pub(crate) fn seal(&mut self, eth: &[u8], sequence: u16, out: &mut [u8]) -> Option<usize> {
        if !(14..=1514).contains(&eth.len())
            || eth[6..12] != self.station
            || u16::from_be_bytes([eth[12], eth[13]]) < 1536
            || self.pn >= MAX_PN
            || sequence > 4095
        {
            return None;
        }
        let pair = self.pair.as_ref()?;
        let n = eth.len() + 34;
        let frame = out.get_mut(..n)?;
        self.pn += 1;
        let p = self.pn.to_le_bytes();
        frame[..4].copy_from_slice(&[8, 0x41, 0, 0]);
        frame[4..10].copy_from_slice(&self.peer);
        frame[10..16].copy_from_slice(&self.station);
        frame[16..22].copy_from_slice(&eth[..6]);
        frame[22..24].copy_from_slice(&(sequence << 4).to_le_bytes());
        frame[24..32].copy_from_slice(&[p[0], p[1], 0, 0x20, p[2], p[3], p[4], p[5]]);
        frame[32..38].copy_from_slice(&SNAP);
        frame[38..n - 8].copy_from_slice(&eth[12..]);
        let ad = aad(frame, 0);
        let iv = nonce(&self.station, 0, self.pn);
        let Ok(tag) = pair.cipher.encrypt_inout_detached(
            (&iv).into(),
            &ad[..22],
            (&mut frame[32..n - 8]).into(),
        ) else {
            frame.zeroize();
            return None;
        };
        frame[n - 8..].copy_from_slice(&tag);
        Some(n)
    }

    /// Management frame to the access point: header, then its body
    pub(crate) fn seal_management(&mut self, header: &[u8], body: &[u8]) -> Option<alloc::vec::Vec<u8>> {
        let pair = self.pair.as_ref()?;
        if header.len() != 24 || self.pn >= MAX_PN {
            return None;
        }
        self.pn += 1;
        let p = self.pn.to_le_bytes();
        let mut frame = alloc::vec::Vec::with_capacity(40 + body.len());
        frame.extend_from_slice(header);
        frame[1] |= 0x40;
        frame.extend_from_slice(&[p[0], p[1], 0, 0x20, p[2], p[3], p[4], p[5]]);
        frame.extend_from_slice(body);
        let ad = management_aad(&frame);
        let iv = nonce(&self.station, MANAGEMENT, self.pn);
        let tag = pair
            .cipher
            .encrypt_inout_detached((&iv).into(), &ad, (&mut frame[32..]).into())
            .ok()?;
        frame.extend_from_slice(&tag);
        Some(frame)
    }

    /// Body of a protected management frame to this station, in place
    pub(crate) fn open_management<'a>(&mut self, frame: &'a mut [u8]) -> Option<&'a [u8]> {
        if frame.len() < 40 || frame[1] & 0xc7 != 0x40 || frame[4..10] != self.station {
            return None;
        }
        let c = &frame[24..32];
        let pn = u64::from_le_bytes([c[0], c[1], c[4], c[5], c[6], c[7], 0, 0]);
        if c[2] != 0 || c[3] != 0x20 || pn <= self.management {
            return None;
        }
        let ad = management_aad(frame);
        let iv = nonce(&self.peer, MANAGEMENT, pn);
        let end = frame.len() - 8;
        let (text, mic) = frame.split_at_mut(end);
        let tag: &[u8; 8] = (&*mic).try_into().ok()?;
        let body = &mut text[32..];
        let pair = self.pair.as_ref()?;
        if pair
            .cipher
            .decrypt_inout_detached((&iv).into(), &ad, (&mut *body).into(), tag.into())
            .is_err()
        {
            body.zeroize();
            return None;
        }
        self.management = pn;
        Some(body)
    }

    pub(crate) fn receive(&mut self, frame: &mut [u8], out: &mut [u8]) -> Option<Content> {
        let header = match frame.first()? {
            8 => 24,
            0x88 => 26,
            _ => return None,
        };
        if !(header + 24..=header + 1528).contains(&frame.len())
            || frame[1] & 0xc7 != 0x42
            || frame[22] & 15 != 0
            || frame[10..16] != self.peer
            || frame[16] & 1 != 0
        {
            return None;
        }
        let (tid, queue) = if header == 26 {
            if frame[24] & 128 != 0 {
                return None;
            }
            (frame[24] & 15, (frame[24] & 15) as usize)
        } else {
            (0, 16)
        };
        let c = &frame[header..header + 8];
        if c[3] & 63 != 0x20 {
            return None;
        }
        let pn = u64::from_le_bytes([c[0], c[1], c[4], c[5], c[6], c[7], 0, 0]);
        let slot = if frame[4] & 1 != 0 {
            match self.group[(c[3] >> 6) as usize].as_mut()? {
                Group::Ccmp(slot) => slot,
                Group::Tkip(slot) => {
                    let (prefix, body) = frame.split_at_mut(header);
                    let ends = [&prefix[4..10], &prefix[16..22]];
                    let n = match slot.open(&self.peer, ends, tid, queue, body) {
                        Verdict::Good(n) => n,
                        Verdict::Ignored => return None,
                        Verdict::Forged => return Some(Content::Forged),
                    };
                    // Keys never travel in a group frame.
                    let result = deliver(ends, &body[8..8 + n], out)
                        .filter(|content| matches!(content, Content::Data(_)));
                    body.zeroize();
                    return result;
                }
            }
        } else {
            if frame[4..10] != self.station || c[3] != 0x20 {
                return None;
            }
            self.pair.as_mut()?
        };
        // Reserved with CCMP, part of the packet number with TKIP
        if c[2] != 0 || pn <= slot.rx[queue] {
            return None;
        }
        let ad = aad(frame, tid);
        let iv = nonce(&self.peer, tid, pn);
        let (prefix, data) = frame.split_at_mut(header + 8);
        let (body, mic) = data.split_at_mut(data.len() - 8);
        let tag: &[u8; 8] = (&*mic).try_into().ok()?;
        if slot
            .cipher
            .decrypt_inout_detached(
                (&iv).into(),
                &ad[..header - 2],
                (&mut *body).into(),
                tag.into(),
            )
            .is_err()
        {
            body.zeroize();
            return None;
        }
        slot.rx[queue] = pn;
        let group = prefix[4] & 1 != 0;
        let result = deliver([&prefix[4..10], &prefix[16..22]], body, out)
            .filter(|content| !group || matches!(content, Content::Data(_)));
        body.zeroize();
        result
    }
}

/// Ethernet frame from the addresses and the payload of an MPDU
fn deliver([to, from]: [&[u8]; 2], body: &[u8], out: &mut [u8]) -> Option<Content> {
    if body.get(..6)? != SNAP || u16::from_be_bytes([*body.get(6)?, *body.get(7)?]) < 1536 {
        return None;
    }
    let n = body.len() + 6;
    let eth = out.get_mut(..n)?;
    eth[..6].copy_from_slice(to);
    eth[6..12].copy_from_slice(from);
    eth[12..].copy_from_slice(&body[6..]);
    Some(if body[6..8] == [0x88, 0x8e] { Content::Keys(n) } else { Content::Data(n) })
}
