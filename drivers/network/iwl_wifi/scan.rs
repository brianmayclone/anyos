// SPDX-License-Identifier: MIT
//! QuZ API 77 receive-only scan. Wire formats from Intel iwlwifi
//! fw/api/{scan,nvm-reg,rx}.h and iwl-fh.h (Linux v6.8).
use super::{
    Block, Bus, Context, Info, Receiver, Result, CLOCK, DATA, GP, INTA, PAGE, POSTED, RF_ON, SLEEP,
};
use core::sync::atomic::{fence, Ordering};

pub(super) const LOST: &str = "AX201 ownership lost";
pub(super) fn owned(bus: &impl Bus) -> Result<()> {
    let hw = bus.read(0);
    if hw == u32::MAX || hw & super::OWN == 0 {
        Err(LOST)
    } else {
        Ok(())
    }
}

const CFG: u8 = 0x0c;
const REQUEST: u8 = 0x0d;
const COMPLETE: u8 = 0x0f;
const MCC: u8 = 0xc8;
const MPDU: u8 = 0xc1;
const SIZE: usize = 8 + 36 + (4 + 67 * 8) + 12 + (5 * 4 + 512 + 4 + 20 * 34 + 8 * 4 + 16 * 6);
const _: () = assert!(SIZE == 1940);
const BEGIN: usize = 256; // The first three 64-byte TBs belong to initialization.
const SECOND: usize = BEGIN + 64;
const RX_DESC: usize = 48;
const UID: u32 = 0; // one regular scan, no scheduled or concurrent UIDs

// Extended NVM indices. Keep a single sweep comfortably inside the 5s
// management deadline. No DFS or 6 GHz channels. Index 14 = channel 36.
const CHANNELS: [(u8, u8); 22] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 4),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 8),
    (8, 9),
    (9, 10),
    (10, 11),
    (11, 12),
    (12, 13),
    (14, 36),
    (15, 40),
    (16, 44),
    (17, 48),
    (42, 149),
    (43, 153),
    (44, 157),
    (45, 161),
    (46, 165),
];
fn word(s: &[u8], n: usize) -> u32 {
    u32::from_le_bytes(s[n..n + 4].try_into().unwrap())
}
fn put(s: &mut [u8], n: usize, value: u32) {
    s[n..n + 4].copy_from_slice(&value.to_le_bytes())
}

#[derive(Default, Clone, Copy)]
pub(super) struct Channels {
    sku: u32,
    lar: bool,
    eligible: u32,
    // Passive reception does not imply permission to initiate traffic.
    factory_active: u32,
    current_active: u32,
}
// Single legacy 2.4 GHz station. Never select indoor-only, DFS or
// passive-only channels. Per Intel iwl-nvm-parse.c NVM_CHANNEL_*.
fn active20(ch: u8, flags: u32) -> bool {
    (1..=11).contains(&ch) && flags & 0x139 == 0x109
}

impl Channels {
    pub(super) fn nvm(prefix: &[u8; 28], mut channel: impl FnMut(usize) -> u32) -> Self {
        let mut profile = Self {
            lar: word(prefix, 20) != 0,
            ..Self::default()
        };
        for (i, &(idx, ch)) in CHANNELS.iter().enumerate() {
            let band = if ch <= 14 { 1 } else { 2 };
            if idx as u32 >= word(prefix, 24) || word(prefix, 8) & band == 0 {
                continue;
            }
            // With location-aware regulation channel validity comes from the
            // current firmware regulatory profile, not the factory bitmap.
            let flags = channel(idx as usize);
            if active20(ch, flags) {
                profile.factory_active |= 1 << i;
            }
            if profile.lar || flags & 0x101 == 0x101 {
                profile.sku |= 1 << i
            }
        }
        profile
    }

    fn current(&mut self, reply: &[u8]) -> Result<()> {
        self.current_active = 0;
        if reply.len() < 20 || word(reply, 0) > 1 {
            return Err("AX201 current regulatory profile unavailable");
        }
        let n = word(reply, 16) as usize;
        if !(1..=110).contains(&n) || reply.len() != 20 + 4 * n {
            return Err("AX201 malformed regulatory profile");
        }
        self.eligible = 0;
        // MCC_UPDATE v5. A world/default or uninitialized domain is
        // adequate for listening only. Recheck on every profile response.
        let local = reply[4..6].iter().all(u8::is_ascii_uppercase)
            && &reply[4..6] != b"ZZ"
            && matches!(reply[12], 1..=5 | 9);
        for (i, &(idx, ch)) in CHANNELS.iter().enumerate() {
            if (idx as usize) < n && word(reply, 20 + idx as usize * 4) & 0x101 == 0x101 {
                self.eligible |= self.sku & (1 << i);
                if local && active20(ch, word(reply, 20 + idx as usize * 4)) {
                    self.current_active |= self.factory_active & self.sku & (1 << i);
                }
            }
        }
        Ok(())
    }

    fn allows(&self, channel: u8) -> bool {
        CHANNELS
            .iter()
            .enumerate()
            .any(|(i, &(_, ch))| ch == channel && self.eligible & (1 << i) != 0)
    }

    fn request(&self, out: &mut [u8; SIZE]) -> Result<()> {
        if self.eligible == 0 {
            return Err("AX201 no permitted scan channels");
        }
        out.fill(0);
        put(out, 0, UID);
        put(out, 4, 6); // out-of-channel priority
                        // General v11 flags: FORCE_PASSIVE + PASS_ALL. No directed SSIDs,
                        // no template, no passive-to-active conversion and no probe frame.
        out[8..10].copy_from_slice(&0x802u16.to_le_bytes());
        put(out, 36, 6);
        out[40..42].fill(110);
        out[44] = 1 << 5; // channel order
        for (i, &(_, ch)) in CHANNELS.iter().enumerate() {
            if self.eligible & (1 << i) == 0 {
                continue;
            }
            let start = 48 + 8 * out[45] as usize;
            out[start + 4..start + 8].copy_from_slice(&[ch, u8::from(ch <= 14), 1, 0]);
            out[45] += 1;
        }
        out[584 + 2] = 1; // single iteration, no repeat interval
        Ok(())
    }
}

fn beacon<'a>(channels: &Channels, data: &'a [u8]) -> Option<(&'a [u8], i8, u8)> {
    if data.len() < RX_DESC + 36 || data[3] & 0x20 != 0 || word(data, 12) & 3 != 3 {
        return None;
    }
    let len = u16::from_le_bytes([data[0], data[1]]) as usize;
    let frame = data.get(RX_DESC..RX_DESC + len)?;
    let channel = data[34];
    if len < 36
        || frame[0] != 0x80
        || frame[1] & 0x47 != 0
        || frame[4..10] != [255; 6]
        || !channels.allows(channel)
    {
        return None;
    }
    let mut ies = &frame[36..];
    while !ies.is_empty() {
        let n = usize::from(*ies.get(1)?);
        let value = ies.get(2..2 + n)?;
        if ies[0] == 3 && value != [channel] {
            return None;
        }
        ies = &ies[2 + n..];
    }
    let energy = [data[32], data[33]]
        .into_iter()
        .filter(|v| matches!(v, 1..=127))
        .min();
    Some((frame, energy.map_or(i8::MIN, |e| -(e as i8)), channel))
}

/// Raw DMA pointers are derived before boot. This object cannot outlive
/// the receiver, is never shared, and is dropped before stop-master.
pub(crate) struct Transport<'a> {
    receiver: &'a Receiver,
    channels: Channels,
    station: Option<[u8; 6]>,
    next: usize,
    tail: usize,
    state: [bool; POSTED],
    pending: [usize; 8],
    addresses: [u64; POSTED],
    cmd: u8,
    outstanding: Option<(u8, u8)>,
    scanning: bool,
    done: bool,
}
impl<'a> Transport<'a> {
    pub(super) fn new<B: Block>(
        receiver: &'a Receiver,
        ctx: &Context<B>,
        bus: &mut impl Bus,
    ) -> Result<Self> {
        let mut t = Self {
            receiver,
            station: None,
            channels: ctx.quz.as_ref().ok_or("AX201 missing profile")?.channels,
            next: ctx.next,
            tail: POSTED,
            state: ctx.seen,
            pending: [0; 8],
            addresses: core::array::from_fn(|i| ctx.pins[DATA + i].address()),
            cmd: 3,
            outstanding: None,
            scanning: false,
            done: false,
        };
        for i in 0..POSTED {
            if t.state[i] {
                t.recycle(bus, i)?
            }
        }
        Ok(t)
    }
    pub(crate) fn station(&mut self, mac: Option<[u8; 6]>) {
        self.station = mac
    }
    pub(crate) fn active_candidate(&self, channel: u8) -> bool {
        !self.busy()
            && self.done
            && self.station.is_some()
            && (1..=11).contains(&channel)
            && self.channels.current_active & (1 << (channel - 1)) != 0
    }

    fn recycle(&mut self, bus: &mut impl Bus, index: usize) -> Result<()> {
        owned(bus)?;
        let slot = self.tail;
        self.pending[slot % 8] = index;
        unsafe {
            self.receiver
                .free
                .add(slot)
                .write_volatile(self.addresses[index] | (index + 1) as u64)
        }
        self.tail = (slot + 1) % 256;
        if self.tail % 8 == 0 {
            fence(Ordering::Release);
            owned(bus)?;
            bus.write(0x1c80, self.tail as u32);
            for &id in &self.pending {
                self.state[id] = false
            }
        }
        Ok(())
    }

    fn send(&mut self, bus: &mut impl Bus, id: u8, payload: &[u8]) -> Result<()> {
        if self.outstanding.is_some()
            || !matches!((id, payload.len()), (MCC, 28) | (CFG, 12) | (REQUEST, SIZE))
        {
            return Err("AX201 unexpected scan command");
        }
        owned(bus)?;
        let gp = bus.read(GP);
        if gp == u32::MAX || gp & (RF_ON | CLOCK | SLEEP) != RF_ON | CLOCK {
            return Err("AX201 radio unavailable");
        }
        let sequence = self.cmd;
        let mut desc = [0u8; 256];
        let first = payload.len().min(12);
        let rest = payload.len() - first;
        let addr = self.receiver.payload_address;
        desc[0] = if rest == 0 { 1 } else { 2 };
        desc[2] = 8 + first as u8;
        desc[4..12].copy_from_slice(&(addr + BEGIN as u64).to_le_bytes());
        if rest > 0 {
            desc[12..14].copy_from_slice(&(rest as u16).to_le_bytes());
            desc[14..22].copy_from_slice(&(addr + SECOND as u64).to_le_bytes());
        }
        let mut head = [id, 1, sequence, 0, 0, 0, 0, 0];
        head[4..6].copy_from_slice(&(payload.len() as u16).to_le_bytes());
        // DQA0 has 32 256-byte slots; its sequence advances modulo 256.
        // Only one command can refer to these two payload buffers at once.
        owned(bus)?;
        unsafe {
            let base = self.receiver.payload;
            core::ptr::copy_nonoverlapping(head.as_ptr(), base.add(BEGIN), 8);
            core::ptr::copy_nonoverlapping(payload.as_ptr(), base.add(BEGIN + 8), first);
            core::ptr::copy_nonoverlapping(payload.as_ptr().add(first), base.add(SECOND), rest);
            core::ptr::copy_nonoverlapping(
                desc.as_ptr(),
                self.receiver.commands.add(256 * (sequence as usize % 32)),
                256,
            );
        }
        fence(Ordering::Release);
        owned(bus)?;
        self.cmd = self.cmd.wrapping_add(1);
        self.outstanding = Some((id, sequence));
        bus.write(0x460, u32::from(self.cmd));
        Ok(())
    }

    pub(crate) fn configure(&mut self, bus: &mut impl Bus, info: Info) -> Result<()> {
        let mut config = [0u8; 12];
        put(&mut config, 4, info.tx);
        put(&mut config, 8, info.rx);
        self.send(bus, CFG, &config)
    }
    pub(crate) fn begin(&mut self, bus: &mut impl Bus) -> Result<()> {
        if self.scanning {
            return Err("AX201 scan busy");
        }
        self.done = false;
        if self.channels.lar {
            // MCC_SOURCE_GET_CURRENT: never impose a country on firmware.
            let mut query = [0u8; 28];
            query[..3].copy_from_slice(b"ZZ\x10");
            self.send(bus, MCC, &query)
        } else {
            self.channels.eligible = self.channels.sku;
            self.start(bus)
        }
    }
    fn start(&mut self, bus: &mut impl Bus) -> Result<()> {
        let mut req = [0u8; SIZE];
        self.channels.request(&mut req)?;
        self.send(bus, REQUEST, &req)?;
        self.scanning = true;
        Ok(())
    }

    pub(crate) fn busy(&self) -> bool {
        self.outstanding.is_some() || self.scanning
    }
    pub(crate) fn pump(
        &mut self,
        bus: &mut impl Bus,
        mut report: impl FnMut(&[u8], i8, u8),
    ) -> Result<()> {
        owned(bus)?;
        let gp = bus.read(GP);
        if bus.read(INTA) & 0x22000000 != 0 || gp == u32::MAX || gp & RF_ON == 0 {
            return Err("AX201 firmware fault or blocked during scan");
        }
        let producer =
            unsafe { self.receiver.status.cast::<u16>().read_volatile() } as usize & 0xfff;
        if producer >= 256 {
            return Err("AX201 invalid scan producer");
        }
        fence(Ordering::Acquire);
        let mut start = false;
        while self.next != producer {
            let id = unsafe {
                self.receiver
                    .used
                    .cast::<u32>()
                    .add(self.next)
                    .read_volatile()
            } as usize
                & 0xfff;
            if id == 0 || id > POSTED || core::mem::replace(&mut self.state[id - 1], true) {
                return Err("AX201 invalid scan buffer");
            }
            self.next = (self.next + 1) % 256;
            let ptr = self.receiver.buffers[id - 1];
            let header: [u8; 8] = core::array::from_fn(|i| unsafe { ptr.add(i).read_volatile() });
            let len = word(&header, 0) as usize & 0x3fff;
            if !(4..=PAGE - 4).contains(&len) {
                return Err("AX201 malformed scan packet");
            }
            let mut data = [0u8; PAGE];
            let data = &mut data[..len - 4];
            for (i, byte) in data.iter_mut().enumerate() {
                *byte = unsafe { ptr.add(i + 8).read_volatile() }
            }
            let seq = u16::from_le_bytes([header[6], header[7]]);
            let id_group = (header[4], header[5]);
            if seq & 0x8000 != 0 {
                match id_group {
                    // MCC_CHUB_UPDATE supersedes the last channel map.
                    // Keep the passive sweep but require a new GET_CURRENT
                    // before considering any station operation.
                    (0xc9, 0 | 1) => self.channels.current_active = 0,
                    (MPDU, 0) if self.scanning => {
                        if let Some((frame, rssi, ch)) = beacon(&self.channels, data) {
                            if !self.station.is_some_and(|mac| mac == frame[10..16]) {
                                report(frame, rssi, ch)
                            }
                        }
                    }
                    (COMPLETE, 0 | 1) => {
                        if !self.scanning
                            || self.done
                            || data.len() != 16
                            || word(data, 0) != UID
                            || data[6] != 1
                        {
                            return Err("AX201 scan incomplete");
                        }
                        self.done = true;
                    }
                    (1, 0 | 1) => return Err("AX201 unexpected firmware restart"),
                    _ => {}
                }
            } else {
                let Some((command, index)) = self.outstanding.take() else {
                    return Err("AX201 unexpected scan reply");
                };
                if seq != u16::from(index) || header[4] != command || header[5] > 1 {
                    return Err("AX201 unmatched scan reply");
                }
                if command == MCC {
                    self.channels.current(data)?;
                    start = true
                } else if !data.is_empty() && data != [0; 4] {
                    return Err("AX201 scan command rejected");
                }
            }
            self.recycle(bus, id - 1)?;
        }
        if self.done && self.outstanding.is_none() {
            self.scanning = false
        }
        if start {
            self.start(bus)?
        }
        Ok(())
    }
}
