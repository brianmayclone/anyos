//! BR/EDR Secure Simple Pairing via the controller. One user-selected
//! peer and one outstanding HCI command. Only the owner can save a verified bond.
use super::{BdAddr, InquiryMode};
pub mod acl;
pub mod avdtp;
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Phase {
    Connecting = 1,
    Compare,
    JustWorks,
    Passkey,
    Encrypting,
    Encrypted,
    Failed,
    Closing,
}

pub struct Session {
    pub(super) inquiry_mode: InquiryMode,
    pub input_kind: u8,
    pub link: Option<acl::Link>,
    owner: u32,
    peer: BdAddr,
    phase: Phase,
    handle: Option<u16>,
    since: u32,
    queued: [u8; 25],
    pub bonding: bool,
    stored: bool,
    trusted: bool,
    material: [u8; 16],
    len: usize,
    sent: u16,
    remote_io: Option<u8>,
    number: u32,
    approved: bool,
    paired: bool,
    key: bool,
    authenticated: bool,
    allow_unverified: bool,
}
impl Session {
    pub fn new(owner: u32, peer: BdAddr, now: u32, allow_unverified: bool) -> Self {
        let mut s = Self {
            inquiry_mode: InquiryMode::Standard,
            input_kind: 0,
            link: None,
            owner,
            peer,
            phase: Phase::Connecting,
            handle: None,
            since: now,
            queued: [0; 25],
            bonding: false,
            stored: false,
            trusted: false,
            material: [0; 16],
            len: 0,
            sent: 0,
            remote_io: None,
            number: 0,
            approved: false,
            paired: false,
            key: false,
            authenticated: false,
            allow_unverified,
        };
        s.queue(0x0c56, &[1]); // Write Simple Pairing Mode
        s
    }
    pub fn owner(&self) -> u32 {
        self.owner
    }
    pub fn restore(&mut self, kind: u8, trusted: bool, key: &[u8]) -> bool {
        if self.phase != Phase::Connecting
            || key.len() != 16
            || key == [0; 16]
            || !(1..=4).contains(&kind)
            || (kind & 1 != 0 && !trusted)
        {
            return false;
        }
        self.input_kind = kind;
        self.material.copy_from_slice(key);
        self.stored = true;
        self.trusted = trusted;
        self.bonding = true;
        true
    }
    pub fn export(&self, owner: u32, local: BdAddr, out: &mut [u8]) -> bool {
        if owner != self.owner
            || !self.bonding
            || self.phase != Phase::Encrypted
            || !self.authenticated
            || !self.approved
            || !self.key
            || self.material == [0; 16]
            || out.len() != 30
            || !(1..=4).contains(&self.input_kind)
        {
            return false;
        }
        out[..6].copy_from_slice(&local.0);
        out[6..12].copy_from_slice(&self.peer.0);
        out[12] = self.input_kind;
        out[13] = self.trusted as u8;
        out[14..].copy_from_slice(&self.material);
        true
    }
    fn queue(&mut self, opcode: u16, data: &[u8]) {
        self.queued[..2].copy_from_slice(&opcode.to_le_bytes());
        self.queued[2] = data.len() as u8;
        self.queued[3..3 + data.len()].copy_from_slice(data);
        self.len = 3 + data.len();
    }
    fn reply(&mut self, op: u16, tail: &[u8]) {
        let mut args = [0; 13];
        args[..6].copy_from_slice(&self.peer.0);
        args[6..6 + tail.len()].copy_from_slice(tail);
        self.queue(op, &args[..6 + tail.len()]);
    }
    pub fn command(&mut self) -> Option<&[u8]> {
        if self.sent != 0 || self.len == 0 {
            return None;
        }
        self.sent = u16::from_le_bytes([self.queued[0], self.queued[1]]);
        let n = core::mem::take(&mut self.len);
        Some(&self.queued[..n])
    }
    pub fn snapshot(&self, owner: u32) -> Option<[u8; 12]> {
        if self.owner != owner {
            return None;
        }
        let mut msg = [0u8; 12];
        msg[0] = match self.link.as_ref().and_then(acl::Link::audio_state) {
            Some(avdtp::State::Offered) => 10,
            Some(avdtp::State::Active) => 11,
            Some(_) => 12,
            None if self.link.as_ref().is_some_and(acl::Link::ready) => 9,
            None => self.phase as u8,
        };
        msg[7] = self.input_kind;
        msg[1..7].copy_from_slice(&self.peer.0);
        msg[8..].copy_from_slice(&self.number.to_le_bytes());
        Some(msg)
    }
    pub fn failed(&self) -> bool {
        self.phase == Phase::Failed
    }
    pub fn expired(&self, now: u32, hz: u32) -> bool {
        if self.link.as_ref().is_some_and(|l| l.expired(now, hz)) {
            return true;
        }
        let secs = match self.phase {
            Phase::Failed | Phase::Encrypted => return false,
            Phase::Closing => 4,
            _ => 30,
        };
        now.wrapping_sub(self.since) >= secs * hz
    }
    pub fn decide(&mut self, accept: bool, now: u32) -> bool {
        if accept && self.phase == Phase::Encrypted {
            return self.link.as_mut().is_some_and(|l| l.start_audio(now));
        }
        if !matches!(self.phase, Phase::Compare | Phase::JustWorks) || self.approved {
            return false;
        }
        self.since = now;
        if accept {
            self.approved = true;
            self.phase = Phase::Encrypting;
            self.reply(0x042c, &[]);
        } else {
            self.phase = Phase::Closing;
            self.reply(0x042d, &[]);
        }
        true
    }
    pub fn close(&mut self, now: u32) {
        self.since = now;
        self.link = None;
        self.phase = Phase::Closing;
        if let Some(h) = self.handle {
            let [l, r] = h.to_le_bytes();
            self.queue(0x0406, &[l, r, 0x13]);
        } else {
            self.phase = Phase::Failed
        }
    }
    fn encrypt(&mut self) {
        if self.authenticated
            && self.paired
            && self.key
            && self.approved
            && self.phase != Phase::Closing
        {
            if let Some(h) = self.handle {
                self.phase = Phase::Encrypting;
                let [l, r] = h.to_le_bytes();
                self.queue(0x0413, &[l, r, 1]);
            }
        }
    }
    pub fn response(&mut self, op: u16, complete: bool, p: &[u8], now: u32) {
        if op == 0 || op != self.sent {
            return;
        }
        self.sent = 0;
        if complete != (!matches!(op, 0x0405 | 0x0411 | 0x0413 | 0x0406))
            || p.get(if complete { 3 } else { 0 }) != Some(&0)
            || (matches!(op, 0x040b | 0x040c | 0x042b | 0x042c | 0x042d)
                && p.get(4..) != Some(&self.peer.0[..]))
        {
            if op == 0x0406 {
                // A failed Disconnect must never queue itself indefinitely.
                self.phase = Phase::Failed;
            } else {
                self.close(now);
            }
            return;
        }
        match op {
            // Default event mask plus the SSP events through keypress notifications.
            0x0c56 => {
                let mut mask = [0xff, 0xff, 0xff, 0xff, 0xfd, 0x1f, 0xff, 0x3d];
                let discovery = self.inquiry_mode.mask_command();
                mask[4] |= discovery[7];
                mask[5] |= discovery[8];
                self.queue(0x0c01, &mask);
            }
            // DM/DH packet types, R2 page scan, no cached clock offset.
            0x0c01 => self.reply(0x0405, &[0x18, 0xcc, 2, 0, 0, 0, 1]),
            0x1408 if self.phase == Phase::Encrypting => {
                if p.len() != 7
                    || p[6] != 16
                    || Some(u16::from_le_bytes([p[4], p[5]])) != self.handle
                {
                    self.close(now);
                    return;
                }
                if self.input_kind == acl::AUDIO {
                    self.queue(0x1005, &[]); // Read Buffer Size
                } else {
                    self.phase = Phase::Encrypted;
                    self.link = Some(acl::Link::new(self.handle.unwrap(), self.input_kind, now));
                }
            }
            0x1005 if self.phase == Phase::Encrypting && self.input_kind == acl::AUDIO => {
                if p.len() != 11
                    || (u16::from_le_bytes([p[4], p[5]]) as usize) < avdtp::MTU + 4
                    || p[7..9] == [0, 0]
                {
                    self.close(now);
                    return;
                }
                self.phase = Phase::Encrypted;
                self.link = Some(acl::Link::new(self.handle.unwrap(), self.input_kind, now));
            }
            0x040b if self.stored && self.phase == Phase::Connecting => {
                self.queued.fill(0);
                self.paired = true;
                self.approved = true;
                self.key = true;
                self.encrypt();
            }
            0x042d => self.close(now),
            _ => {}
        }
    }
    pub fn event(&mut self, evt: u8, p: &[u8], now: u32) {
        if self.failed() {
            return;
        }
        let peer = self.peer.0;
        let handle = p.get(1..3).map(|h| u16::from_le_bytes([h[0], h[1]]));
        if evt == 3
            && p.len() == 11
            && p[3..9] == peer
            && self.handle.is_none()
            && self.phase == Phase::Connecting
        {
            if p[0] != 0 || p[9] != 1 || handle.unwrap() > 0xeff {
                self.phase = Phase::Failed;
                return;
            }
            self.handle = handle;
            self.queue(0x0411, &p[1..3]);
            return;
        }
        if self.handle.is_none() {
            return;
        }
        if evt == 5 && handle == self.handle && p.len() == 4 && p[0] == 0 {
            self.phase = Phase::Failed;
            self.handle = None;
            self.len = 0;
            return;
        }
        if self.phase == Phase::Closing {
            return;
        }
        if evt == 8 && handle == self.handle && p.len() == 4 {
            if p[0] == 0
                && matches!(p[3], 1 | 2)
                && self.authenticated
                && self.approved
                && self.key
                && self.paired
            {
                if self.input_kind != 0 && self.phase != Phase::Encrypted {
                    self.phase = Phase::Encrypting;
                    self.queue(0x1408, &p[1..3]);
                } else {
                    self.phase = Phase::Encrypted;
                }
                self.number = 0;
            } else {
                self.close(now)
            }
            return;
        }
        if self.phase == Phase::Encrypted {
            if evt == 0x13 && !p.is_empty() && p.len() == 1 + 4 * p[0] as usize {
                for pair in p[1..].chunks_exact(4) {
                    if pair[2..] != [0, 0] {
                        if let Some(link) = self.link.as_mut() {
                            link.completed(u16::from_le_bytes([pair[0], pair[1]]))
                        }
                    }
                }
            }
            return;
        }
        if evt == 6 && handle == self.handle && p.len() == 3 {
            if p[0] != 0 {
                self.close(now);
                return;
            }
            self.authenticated = true;
            self.encrypt();
            return;
        }
        if evt == 0x36 && p.len() == 7 && p[1..] == peer {
            if p[0] != 0 {
                self.close(now);
                return;
            }
            self.paired = true;
            self.encrypt();
            return;
        }
        if !p.starts_with(&peer) {
            return;
        }
        match evt {
            0x17 if p.len() == 6 && self.stored && self.phase == Phase::Connecting && !self.key => {
                let mut args = [0; 22];
                args[..6].copy_from_slice(&peer);
                args[6..].copy_from_slice(&self.material);
                self.queue(0x040b, &args);
                wipe(&mut args);
            }
            // Stale credentials must fail closed instead of silently re-pairing.
            0x17 | 0x18 | 0x31..=0x36 | 0x3b if self.stored => self.close(now),
            0x17 if p.len() == 6 => self.reply(0x040c, &[]),
            0x31 if p.len() == 6 => self.reply(0x042b, &[1, 0, if self.bonding { 5 } else { 1 }]), // DisplayYesNo, no OOB, MITM requested
            0x32 if p.len() == 9 && p[6] <= 3 && self.remote_io.is_none() => {
                self.remote_io = Some(p[6])
            }
            0x33 | 0x3b if p.len() == 10 && self.phase == Phase::Connecting => {
                self.number = u32::from_le_bytes(p[6..].try_into().unwrap());
                if self.number > 999999 {
                    self.close(now);
                    return;
                }
                self.phase = match (evt, self.remote_io) {
                    (0x33, Some(1)) => Phase::Compare,
                    (0x33, Some(0 | 3)) if self.allow_unverified => Phase::JustWorks,
                    (0x3b, Some(2)) => {
                        self.approved = true;
                        Phase::Passkey
                    }
                    _ => {
                        self.close(now);
                        return;
                    }
                };
                self.since = now;
            }
            0x18 if p.len() == 23 => {
                // Keep SSP combination keys only for an explicitly bondable session.
                self.key = matches!(p[22], 5 | 8)
                    || (self.allow_unverified
                        && self.remote_io.is_some_and(|io| matches!(io, 0 | 3))
                        && matches!(p[22], 4 | 7));
                if !self.key {
                    self.close(now);
                    return;
                }
                if self.bonding {
                    self.material.copy_from_slice(&p[6..22]);
                    self.trusted = matches!(p[22], 5 | 8);
                }
                self.encrypt();
            }
            0x16 | 0x34 | 0x35 => self.close(now), // no legacy PIN, OOB or host passkey entry
            _ => {}
        }
    }
}

fn wipe(data: &mut [u8]) {
    for b in data {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        wipe(&mut self.material);
        wipe(&mut self.queued);
    }
}
