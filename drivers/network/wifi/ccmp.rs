// SPDX-License-Identifier: MIT
//! WPA2 CCMP-128 infrastructure MPDUs. The station owns a port for one
//! association. Radio workers supply ordered RX frames without FCS or padding.
//! No fragmentation, A-MSDU, four-address frames, TKIP or PMF offload.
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

pub(crate) struct Port {
    station: [u8; 6],
    peer: [u8; 6],
    pair: Option<Slot>,
    group: [Option<Slot>; 4],
    pn: u64,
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

impl Port {
    pub(crate) fn new(station: [u8; 6], peer: [u8; 6]) -> Self {
        Self {
            station,
            peer,
            pair: None,
            group: [None, None, None, None],
            pn: 0,
        }
    }

    pub(crate) fn install(&mut self, key: &InstallKey) -> bool {
        if key.cipher != Cipher::Ccmp128 {
            return false;
        }
        let rsc = u64::from_le_bytes(key.rsc);
        if rsc > MAX_PN {
            return false;
        }
        let dst = match key.kind {
            KeyType::Pairwise if key.index == 0 => &mut self.pair,
            KeyType::Group if key.index < 4 => &mut self.group[key.index as usize],
            _ => return false,
        };
        // Require a fresh association instead of resetting replay state
        // on an occupied slot. GTK rotation to a different index is allowed.
        if dst.is_some() {
            return false;
        }
        let Ok(cipher) = Ccmp::new_from_slice(key.bytes()) else {
            return false;
        };
        *dst = Some(Slot {
            cipher,
            rx: [rsc; 17],
        });
        true
    }

    pub(crate) fn transmit(&mut self, eth: &[u8], sequence: u16, out: &mut [u8]) -> Option<usize> {
        if !(14..=1514).contains(&eth.len())
            || eth[6..12] != self.station
            || u16::from_be_bytes([eth[12], eth[13]]) < 1536
            || eth[12..14] == [0x88, 0x8e]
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

    pub(crate) fn receive(&mut self, frame: &mut [u8], out: &mut [u8]) -> Option<usize> {
        let header = match frame.first()? {
            8 => 24,
            0x88 => 26,
            _ => return None,
        };
        if !(header + 24..=header + 1524).contains(&frame.len())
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
        if c[2] != 0 || c[3] & 63 != 0x20 {
            return None;
        }
        let pn = u64::from_le_bytes([c[0], c[1], c[4], c[5], c[6], c[7], 0, 0]);
        let slot = if frame[4] & 1 != 0 {
            self.group[(c[3] >> 6) as usize].as_mut()?
        } else {
            if frame[4..10] != self.station || c[3] != 0x20 {
                return None;
            }
            self.pair.as_mut()?
        };
        if pn <= slot.rx[queue] {
            return None;
        }
        let n = frame.len() - header - 10;
        let eth = out.get_mut(..n)?;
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
        let valid = body[..6] == SNAP
            && u16::from_be_bytes([body[6], body[7]]) >= 1536
            && body[6..8] != [0x88, 0x8e];
        if valid {
            eth[..6].copy_from_slice(&prefix[4..10]);
            eth[6..12].copy_from_slice(&prefix[16..22]);
            eth[12..].copy_from_slice(&body[6..]);
        }
        body.zeroize();
        valid.then_some(n)
    }
}
