//! One outbound HID or AVDTP connection. One ACL credit outstanding.
//! Local CIDs 0x40/41 are control and interrupt or signalling and media.
use super::avdtp::{self, Sink, State};
pub const AUDIO: u8 = 4;
#[derive(Clone, Copy)]
pub enum Input {
    Keys([u8; 8]),
    Mouse(i32, i32, i32, u8),
}
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Opening,
    Configuring,
    Protocol,
    Ready,
}
pub struct Link {
    handle: u16,
    kind: u8,
    audio: Option<Sink>,
    channel: usize,
    stage: Stage,
    local_done: bool,
    peer_done: bool,
    remote: [u16; 2],
    queue: [[u8; 32]; 6],
    count: usize,
    busy: bool,
    since: u32,
}
impl Link {
    pub fn new(handle: u16, kind: u8, now: u32) -> Self {
        let mut link = Self {
            handle,
            kind,
            audio: (kind == AUDIO).then(Sink::new),
            channel: 0,
            stage: Stage::Opening,
            local_done: false,
            peer_done: false,
            remote: [0; 2],
            queue: [[0; 32]; 6],
            count: 0,
            busy: false,
            since: now,
        };
        let _ = link.open();
        link
    }
    pub fn ready(&self) -> bool {
        self.stage == Stage::Ready
    }
    pub fn audio_state(&self) -> Option<State> {
        self.audio.as_ref().map(|a| a.state)
    }
    pub fn start_audio(&mut self, now: u32) -> bool {
        if self.audio_state() != Some(State::Offered) {
            return false;
        }
        self.since = now;
        self.audio.as_mut().unwrap().state = State::Configure;
        self.audio_command().is_some()
    }
    fn audio_command(&mut self) -> Option<()> {
        let mut buf = [0; 16];
        let n = self.audio.as_ref()?.command(&mut buf)?;
        self.enqueue(self.remote[0], &buf[..n])
    }
    pub fn media(&mut self, now: u32) -> Option<(u16, u16)> {
        if self.busy || self.count != 0 || self.audio_state() != Some(State::Active) {
            return None;
        }
        self.busy = true;
        self.since = now;
        Some((self.handle, self.remote[1]))
    }
    pub fn expired(&self, now: u32, hz: u32) -> bool {
        if self.ready() && self.busy && self.audio.is_some() {
            return now.wrapping_sub(self.since) > 2 * hz;
        }
        !self.ready()
            && self.audio_state() != Some(State::Offered)
            && now.wrapping_sub(self.since) > 10 * hz
    }
    fn enqueue(&mut self, cid: u16, bytes: &[u8]) -> Option<()> {
        let slot = self.queue.get_mut(self.count)?;
        slot[..2].copy_from_slice(&(self.handle | 0x2000).to_le_bytes());
        slot[2..4].copy_from_slice(&((bytes.len() + 4) as u16).to_le_bytes());
        slot[4..6].copy_from_slice(&(bytes.len() as u16).to_le_bytes());
        slot[6..8].copy_from_slice(&cid.to_le_bytes());
        slot[8..8 + bytes.len()].copy_from_slice(bytes);
        self.count += 1;
        Some(())
    }
    fn open(&mut self) -> Option<()> {
        self.stage = Stage::Opening;
        self.local_done = false;
        self.peer_done = false;
        let i = self.channel as u8;
        let psm = if self.audio.is_some() { 25 } else { 17 + 2 * i };
        self.enqueue(1, &[2, 1 + 2 * i, 4, 0, psm, 0, 64 + i, 0])
    }
    pub fn next(&mut self) -> Option<[u8; 32]> {
        if self.busy || self.count == 0 {
            return None;
        }
        let pkt = self.queue[0];
        self.queue.rotate_left(1);
        self.count -= 1;
        self.busy = true;
        Some(pkt)
    }
    pub fn completed(&mut self, handle: u16) {
        if handle == self.handle {
            self.busy = false
        }
    }
    fn signal(&mut self, p: &[u8]) -> Option<()> {
        if p.len() < 4 || p[1] == 0 || u16::from_le_bytes([p[2], p[3]]) as usize != p.len() - 4 {
            return None;
        }
        let i = self.channel;
        let local = 64 + i as u8;
        let id = p[1];
        match p[0] {
            3 if self.stage == Stage::Opening
                && id == 1 + 2 * i as u8
                && p.len() == 12
                && p[6..8] == [local, 0] =>
            {
                if p[8..10] == [1, 0] {
                    return Some(());
                }
                let cid = u16::from_le_bytes([p[4], p[5]]);
                if p[8..] != [0; 4] || cid < 64 || self.remote.contains(&cid) {
                    return None;
                }
                self.remote[i] = cid;
                self.stage = Stage::Configuring;
                // Negotiate a 48-byte maximum inbound PDU for boot reports.
                let [lo, hi] = if self.audio.is_some() { 672u16 } else { 48 }.to_le_bytes();
                self.enqueue(1, &[4, id + 1, 8, 0, p[4], p[5], 0, 0, 1, 2, lo, hi])?;
            }
            4 if self.stage == Stage::Configuring
                && p.len() >= 8
                && p[4..8] == [local, 0, 0, 0] =>
            {
                let mut opts = &p[8..];
                while !opts.is_empty() {
                    let len = *opts.get(1)? as usize;
                    let data = opts.get(2..2 + len)?;
                    if opts[0] == 1 {
                        let minimum = if self.audio.is_some() && i == 1 {
                            avdtp::MTU as u16
                        } else {
                            48
                        };
                        if len != 2 || u16::from_le_bytes([data[0], data[1]]) < minimum {
                            return None;
                        }
                    } else if opts[0] & 0x80 == 0 {
                        return None;
                    }
                    opts = &opts[2 + len..];
                }
                let [lo, hi] = self.remote[i].to_le_bytes();
                self.enqueue(1, &[5, id, 6, 0, lo, hi, 0, 0, 0, 0])?;
                self.peer_done = true;
            }
            5 if self.stage == Stage::Configuring
                && id == 2 + 2 * i as u8
                && p.len() >= 10
                && p[4..10] == [local, 0, 0, 0, 0, 0] =>
            {
                self.local_done = true
            }
            10 if p.len() == 6 => {
                // No optional features are implemented.
                return self.enqueue(1, &[11, id, 4, 0, p[4], p[5], 1, 0]);
            }
            _ => return None,
        }
        if self.peer_done && self.local_done {
            if let Some(a) = self.audio.as_mut() {
                if i == 1 {
                    a.state = State::Start
                }
                self.stage = Stage::Protocol;
                self.audio_command()?;
            } else if i == 0 {
                self.channel = 1;
                self.open()?
            } else {
                self.stage = Stage::Protocol;
                self.enqueue(self.remote[0], &[0x70])?;
            }
        }
        Some(())
    }
    /// Reject fragments, broadcast and unrelated connection handles.
    pub fn receive(&mut self, acl: &[u8]) -> Result<Option<Input>, ()> {
        if acl.len() < 8
            || u16::from_le_bytes([acl[0], acl[1]]) != self.handle | 0x2000
            || u16::from_le_bytes([acl[2], acl[3]]) as usize != acl.len() - 4
            || u16::from_le_bytes([acl[4], acl[5]]) as usize != acl.len() - 8
        {
            return Err(());
        }
        let data = &acl[8..];
        match u16::from_le_bytes([acl[6], acl[7]]) {
            1 => self.signal(data).ok_or(())?,
            64 if self.audio.is_some() && self.stage == Stage::Protocol => {
                let a = self.audio.as_mut().ok_or(())?;
                a.receive(data).ok_or(())?;
                match a.state {
                    State::Offered => {}
                    State::Media => {
                        self.channel = 1;
                        self.open().ok_or(())?
                    }
                    State::Active => self.stage = Stage::Ready,
                    _ => self.audio_command().ok_or(())?,
                }
            }
            _ if self.audio.is_some() => return Err(()),
            64 if self.stage == Stage::Protocol && data == [0] => self.stage = Stage::Ready,
            65 if self.ready() => match data {
                [0xa1, 1, keys @ ..] if self.kind & 1 != 0 && keys.len() == 8 => {
                    return Ok(Some(Input::Keys(keys.try_into().unwrap())))
                }
                [0xa1, 2, b, x, y, wheel @ ..] if self.kind & 2 != 0 && wheel.len() <= 1 => {
                    return Ok(Some(Input::Mouse(
                        *x as i8 as i32,
                        *y as i8 as i32,
                        wheel.first().copied().unwrap_or(0) as i8 as i32,
                        *b & 7,
                    )))
                }
                _ => return Err(()),
            },
            _ => return Err(()),
        }
        Ok(None)
    }
}
