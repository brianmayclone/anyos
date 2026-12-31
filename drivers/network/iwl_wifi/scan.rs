// SPDX-License-Identifier: MIT
//! QuZ API 77 receive-only scan. Wire formats from Intel iwlwifi
//! fw/api/{scan,nvm-reg,rx}.h and iwl-fh.h (Linux v6.8).
use super::{
    client::{Config, Target},
    Block, Bus, Context, Info, Receiver, Result, CLOCK, DATA, GP, INTA, PAGE, POSTED, RF_ON, SLEEP,
};
use core::sync::atomic::{fence, Ordering};

pub(super) const LOST: &str = "Intel WLAN ownership lost";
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
const MISSED: u8 = 0xa2;
const SESSION: u8 = 0x05; // MAC_CONF_GROUP
const SESSION_EVENT: u8 = 0xfb;
const FROM_WIFI: u8 = 5; // MCC_SOURCE_WIFI
// IWL_MVM_MISSED_BEACONS_THRESHOLD_LONG
const MISSED_LIMIT: u32 = 16;
const SIZE: usize = 8 + 36 + (4 + 67 * 8) + 12 + (5 * 4 + 512 + 4 + 20 * 34 + 8 * 4 + 16 * 6);
const _: () = assert!(SIZE == 1940);
const BEGIN: usize = 256; // The first three 64-byte TBs belong to initialization.
const SECOND: usize = BEGIN + 64;
/// Receive descriptor of RX_MPDU: length and offsets of the energy pair,
/// channel and on-air time. The status word is at 12 in both versions.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    size: usize,
    energy: usize,
    channel: usize,
    time: usize,
}
pub(super) const V1: Layout = Layout {
    size: 48,
    energy: 32,
    channel: 34,
    time: 36,
};
pub(super) const V3: Layout = Layout {
    size: 64,
    energy: 40,
    channel: 42,
    time: 44,
};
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
// Never select DFS or passive-only channels. An ordinary client may join an
// AP on an indoor channel. Per Intel iwl-nvm-parse.c NVM_CHANNEL_*.
fn active20(ch: u8, flags: u32) -> bool {
    libwifi::client_channel(ch) && flags & 0x119 == 0x109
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
            // The factory bitmap may leave channels closed that the
            // location-aware profile opens later.
            if profile.lar || active20(ch, flags) {
                profile.factory_active |= 1 << i;
            }
            if profile.lar || flags & 0x101 == 0x101 {
                profile.sku |= 1 << i
            }
        }
        profile
    }

    fn current(&mut self, reply: &[u8]) -> Result<()> {
        if reply.len() < 20 {
            return Err("Intel WLAN current regulatory profile unavailable");
        }
        let n = word(reply, 16) as usize;
        if !(1..=110).contains(&n) || reply.len() != 20 + 4 * n {
            return Err("Intel WLAN malformed regulatory profile");
        }
        self.eligible = 0;
        self.current_active = 0;
        // MCC_UPDATE v5. The per-channel flags are authoritative in every
        // domain. The world profile marks channels it only permits for
        // listening as inactive, so no country name check is needed.
        for (i, &(idx, ch)) in CHANNELS.iter().enumerate() {
            if (idx as usize) < n && word(reply, 20 + idx as usize * 4) & 0x101 == 0x101 {
                self.eligible |= self.sku & (1 << i);
                if active20(ch, word(reply, 20 + idx as usize * 4)) {
                    self.current_active |= self.factory_active & self.sku & (1 << i);
                }
            }
        }
        Ok(())
    }

    fn active(&self, channel: u8) -> bool {
        CHANNELS
            .iter()
            .position(|&(_, ch)| ch == channel)
            .is_some_and(|i| self.current_active & (1 << i) != 0)
    }

    fn allows(&self, channel: u8) -> bool {
        CHANNELS
            .iter()
            .enumerate()
            .any(|(i, &(_, ch))| ch == channel && self.eligible & (1 << i) != 0)
    }

    fn request(&self, out: &mut [u8; SIZE]) -> Result<()> {
        if self.eligible == 0 {
            return Err("Intel WLAN no permitted scan channels");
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

fn beacon<'a>(channels: &Channels, rx: Layout, data: &'a [u8]) -> Option<(&'a [u8], i8, u8)> {
    if data.len() < rx.size + 36 || data[3] & 0x20 != 0 || word(data, 12) & 3 != 3 {
        return None;
    }
    let len = u16::from_le_bytes([data[0], data[1]]) as usize;
    let frame = data.get(rx.size..rx.size + len)?;
    let channel = data[rx.channel];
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
    let energy = [data[rx.energy], data[rx.energy + 1]]
        .into_iter()
        .filter(|v| matches!(v, 1..=127))
        .min();
    Some((frame, energy.map_or(i8::MIN, |e| -(e as i8)), channel))
}

// RX_MPDU descriptor, fw/api/rx.h. We have no firmware keys. Keep
// the entire software CCMP envelope, skipping alignment after the MAC
// header only. Reject aggregation and hardware-processed crypto.
pub(super) fn downlink(rx: Layout, data: &mut [u8]) -> Option<&[u8]> {
    if data.len() < rx.size + 24 || data[3] & 0x40 != 0 {
        return None;
    }
    let status = word(data, 12);
    // Bit 3 names a key of the firmware. It can be set for a frame that is still
    // encrypted, so only bit 11 (decrypted) counts. CCMP checks the content.
    if status & 0x803 != 3 || !matches!(status & 0x700, 0 | 0x700) {
        return None;
    }
    let length = usize::from(u16::from_le_bytes([data[0], data[1]]));
    let trailer = usize::from((data[2] & 0xf0) >> 3);
    let aligned = data[3] & 0x20 != 0;
    let frame = data.get_mut(rx.size..rx.size + length)?;
    let len = frame.len().checked_sub(trailer)?;
    if len < 24 {
        return None;
    }
    if !aligned {
        return Some(&frame[..len]);
    }
    // Plain QoS Data and software-encrypted QoS Data both use 26-byte
    // headers. No four-address, HT control or fragmented data.
    if len < 28 || frame[0] != 0x88 || frame[1] & 0x87 != 2 || frame[24] & 128 != 0 {
        return None;
    }
    frame.copy_within(28..len, 26);
    Some(&frame[..len - 2])
}

// Fail closed even if a future higher-level caller submits a plain data
// frame while a secure profile is selected. Only EAPOL may use that path.
pub(super) fn permitted(security: libwifi::WifiSecurity, mpdu: &[u8]) -> bool {
    use libwifi::WifiSecurity::*;
    match (security, mpdu.first(), mpdu.get(1)) {
        (Open | Wpa2Personal | Transition | Wpa3Personal, Some(0xb0 | 0), Some(0)) => true,
        (Open, Some(8), Some(1)) => true,
        // Protected farewell or session query
        (Wpa2Personal | Transition | Wpa3Personal, Some(0xc0 | 0xd0), Some(0x40)) => {
            (42..=1548).contains(&mpdu.len())
        }
        (Wpa2Personal | Transition | Wpa3Personal, Some(8), Some(0x41)) => {
            (48..=1548).contains(&mpdu.len())
        }
        (Wpa2Personal | Transition | Wpa3Personal, Some(8), Some(1)) => {
            mpdu.len() >= 36 && mpdu[24..32] == [0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e]
        }
        _ => false,
    }
}

/// Airtime the firmware reserves on the channel of an unassociated station.
/// Without it nothing keeps the radio tuned to the AP between two frames.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Window {
    Closed,
    Requested,
    Open,
    Failed,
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
    // Free-running write pointer, modulo 256 before AX210.
    cmd: u16,
    rx: Layout,
    outstanding: Option<(u8, u8, u8)>,
    // Startup commands ahead of the first scan, then the antenna masks.
    startup: Option<(u8, [u8; 12])>,
    // Scan once the current regulatory profile has been read.
    scan_next: bool,
    // Regulatory change announced by the firmware and not yet confirmed.
    country: Option<[u8; 3]>,
    window: Window,
    missed: u32,
    // Lost and acknowledged frames since the last query.
    delivered: [u32; 2],
    candidate: Option<Target>,
    advertisement: alloc::vec::Vec<u8>,
    selected: Option<[u8; 6]>,
    setup: Option<(Config, u8)>,
    bound: Option<u8>,
    queues: super::traffic::Queues,
    chain: u32,
    soc: [u32; 2],
    regions: usize,
    associated: bool,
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
            channels: ctx.quz.as_ref().ok_or("Intel WLAN missing profile")?.channels,
            next: ctx.next,
            tail: POSTED,
            state: ctx.seen,
            pending: [0; 8],
            addresses: core::array::from_fn(|i| ctx.pins[DATA + i].address()),
            cmd: 3,
            rx: if receiver.gen3 { V3 } else { V1 },
            outstanding: None,
            startup: None,
            scan_next: false,
            country: None,
            window: Window::Closed,
            missed: 0,
            delivered: [0; 2],
            candidate: None,
            advertisement: alloc::vec::Vec::new(),
            selected: None,
            setup: None,
            bound: None,
            queues: Default::default(),
            chain: 0,
            soc: ctx.soc,
            regions: ctx.regions,
            associated: false,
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
    // Retain the exact selected beacon for the supplicant, not just its
    // summary classification. A new selection invalidates the old IEs.
    pub(crate) fn advertisement(&self) -> Option<libwifi::Beacon<'_>> {
        let bytes = self.advertisement.get(34..)?;
        libwifi::Beacon::parse(u16::from_le_bytes([bytes[0], bytes[1]]), &bytes[2..])
    }
    pub(crate) fn active_candidate(&self, channel: u8) -> bool {
        // Frames in flight do not change what the profile permits.
        !self.commanding()
            && self.done
            && self.station.is_some()
            && self.channels.active(channel)
    }

    fn recycle(&mut self, bus: &mut impl Bus, index: usize) -> Result<()> {
        owned(bus)?;
        let slot = self.tail;
        self.pending[slot % 8] = index;
        unsafe {
            let id = (index + 1) as u64;
            if self.receiver.gen3 {
                let entry = self.receiver.free.add(slot * 2);
                entry.write_volatile(id);
                entry.add(1).write_volatile(self.addresses[index]);
            } else {
                self.receiver
                    .free
                    .add(slot)
                    .write_volatile(self.addresses[index] | id)
            }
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
            return Err("Intel WLAN unexpected scan command");
        }
        self.submit(bus, id, 1, 0, payload)
    }

    fn submit(
        &mut self,
        bus: &mut impl Bus,
        id: u8,
        group: u8,
        version: u8,
        payload: &[u8],
    ) -> Result<()> {
        if self.outstanding.is_some() || payload.len() > SIZE {
            return Err("Intel WLAN command rejected before submission");
        }
        owned(bus)?;
        let gp = bus.read(GP);
        if gp == u32::MAX || gp & (RF_ON | CLOCK | SLEEP) != RF_ON | CLOCK {
            return Err("Intel WLAN radio unavailable");
        }
        let sequence = self.cmd as u8;
        let slots = if self.receiver.gen3 { 128 } else { 32 };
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
        let mut head = [id, group, sequence, 0, 0, 0, 0, version];
        head[4..6].copy_from_slice(&(payload.len() as u16).to_le_bytes());
        // DQA0 has 32 or 128 slots, its sequence advances modulo 256.
        // Only one command can refer to these two payload buffers at once.
        owned(bus)?;
        unsafe {
            let base = self.receiver.payload;
            core::ptr::copy_nonoverlapping(head.as_ptr(), base.add(BEGIN), 8);
            core::ptr::copy_nonoverlapping(payload.as_ptr(), base.add(BEGIN + 8), first);
            core::ptr::copy_nonoverlapping(payload.as_ptr().add(first), base.add(SECOND), rest);
            core::ptr::copy_nonoverlapping(
                desc.as_ptr(),
                self.receiver.commands.add(256 * (sequence as usize % slots)),
                256,
            );
        }
        fence(Ordering::Release);
        owned(bus)?;
        self.cmd = self.cmd.wrapping_add(1) & if self.receiver.gen3 { u16::MAX } else { 255 };
        self.outstanding = Some((id, group, sequence));
        bus.write(0x460, u32::from(self.cmd));
        Ok(())
    }

    pub(crate) fn configure(&mut self, bus: &mut impl Bus, info: Info) -> Result<()> {
        let mut config = [0u8; 12];
        put(&mut config, 4, info.tx);
        put(&mut config, 8, info.rx);
        self.startup = Some((0, config));
        self.advance_startup(bus)
    }
    fn advance_startup(&mut self, bus: &mut impl Bus) -> Result<()> {
        let Some((step, config)) = self.startup else {
            return Ok(());
        };
        match step {
            // BT_CONFIG v6: BT_COEX_NW with SYNC2SCO, MPLUT and
            // HIGH_BAND_RET. Bluetooth shares both antennas.
            0 => self.submit(bus, 0x9b, 1, 0, &[1, 0, 0, 0, 0x15, 0, 0, 0]),
            1 => {
                let mut soc = [0u8; 8];
                put(&mut soc, 0, self.soc[0]);
                put(&mut soc, 4, self.soc[1]);
                self.submit(bus, 1, 2, 0, &soc)
            }
            2 => self.send(bus, CFG, &config),
            _ => {
                self.startup = None;
                Ok(())
            }
        }
    }
    pub(crate) fn begin(&mut self, bus: &mut impl Bus) -> Result<()> {
        self.rescan(bus, None)
    }

    pub(crate) fn rescan(&mut self, bus: &mut impl Bus, selected: Option<[u8; 6]>) -> Result<()> {
        if self.busy() || self.bound.is_some() {
            return Err("Intel WLAN scan busy");
        }
        self.selected = selected;
        self.candidate = None;
        self.advertisement.clear();
        self.done = false;
        if self.channels.lar {
            // MCC_SOURCE_GET_CURRENT: never impose a country on firmware.
            let mut query = [0u8; 28];
            query[..3].copy_from_slice(b"ZZ\x10");
            self.send(bus, MCC, &query)?;
            self.scan_next = true;
            Ok(())
        } else {
            self.channels.eligible = self.channels.sku;
            self.channels.current_active = self.channels.factory_active & self.channels.sku;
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
        self.commanding() || self.queues.busy()
    }
    /// A firmware command or the setup built from several is unfinished.
    pub(crate) fn commanding(&self) -> bool {
        self.outstanding.is_some()
            || self.scanning
            || self.setup.is_some()
            || self.startup.is_some()
    }
    pub(crate) fn pump(
        &mut self,
        bus: &mut impl Bus,
        mut report: impl FnMut(&[u8], i8, u8),
    ) -> Result<()> {
        owned(bus)?;
        let gp = bus.read(GP);
        if bus.read(INTA) & 0x22000000 != 0 || gp == u32::MAX || gp & RF_ON == 0 {
            return Err("Intel WLAN firmware fault or blocked during scan");
        }
        let producer =
            unsafe { self.receiver.status.cast::<u16>().read_volatile() } as usize
                & if self.receiver.gen3 { 0xff } else { 0xfff };
        if producer >= 256 {
            return Err("Intel WLAN invalid scan producer");
        }
        fence(Ordering::Acquire);
        let mut start = false;
        let mut advance = false;
        while self.next != producer {
            let id = unsafe {
                if self.receiver.gen3 {
                    let entry = self.receiver.used.add(self.next * 32);
                    if entry.add(6).read_volatile() & 1 != 0 {
                        return Err("Intel WLAN fragmented completion");
                    }
                    usize::from(entry.add(4).cast::<u16>().read_volatile())
                } else {
                    let entry = self.receiver.used.cast::<u32>().add(self.next);
                    entry.read_volatile() as usize & 0xfff
                }
            };
            if id == 0 || id > POSTED || core::mem::replace(&mut self.state[id - 1], true) {
                return Err("Intel WLAN invalid scan buffer");
            }
            self.next = (self.next + 1) % 256;
            let page = self.receiver.buffers[id - 1];
            let mut offset = 0;
            // One receive buffer may hold a reply next to notifications.
            while let Some((header, len, next)) = unsafe { super::packet(page, offset)? } {
                let ptr = unsafe { page.add(core::mem::replace(&mut offset, next)) };
                if self.receiver.gen3 {
                    offset = PAGE; // a single packet per buffer
                }
                let mut data = [0u8; PAGE];
                let data = &mut data[..len - 4];
                for (i, byte) in data.iter_mut().enumerate() {
                    *byte = unsafe { ptr.add(i + 8).read_volatile() }
                }
                let seq = u16::from_le_bytes([header[6], header[7]]);
                let id_group = (header[4], header[5]);
                if matches!(id_group, (0x1c, 0 | 1)) && self.bound.is_some() {
                    let delivered = self.queues.complete(data)?;
                    self.delivered[usize::from(delivered)] += 1;
                } else if seq & 0x8000 != 0 {
                    match id_group {
                        // MCC_CHUB_UPDATE proposes a country. It only takes
                        // effect once the host confirms it with MCC_UPDATE.
                        // An associated station ignores hints from beacons.
                        (0xc9, 0 | 1) if data.len() >= 4 => {
                            if !(self.associated && data[2] == FROM_WIFI) {
                                self.country = Some([data[0], data[1], data[2]]);
                            }
                        }
                        (SESSION_EVENT, 3) if data.len() == 16 && word(data, 0) == 0 => {
                            self.window = match (word(data, 4), word(data, 8)) {
                                (1, 1) => Window::Open,
                                (_, 1) | (0, _) => Window::Failed,
                                _ => Window::Closed,
                            };
                            if self.setup.as_ref().is_some_and(|(_, step)| *step == OPENING) {
                                advance = true
                            }
                        }
                        // Consecutive count, reset whenever a beacon arrives.
                        (MISSED, 0 | 1) if data.len() >= 12 && word(data, 0) == 0 => {
                            self.missed = word(data, 8)
                        }
                        (0xfe, 4) => return Err("Intel WLAN thermal shutdown"),
                        (MPDU, 0) if self.bound.is_some() => {
                            if let Some(ch) = self.bound.filter(|ch| data.get(self.rx.channel) == Some(ch)) {
                                if let Some(frame) = downlink(self.rx, data) {
                                    // Beacon transmitter and BSSID must both identify our AP.
                                    // For downlink data address 3 is the original source.
                                    if self.selected.is_some_and(|p| {
                                        frame[10..16] == p && (frame[0] != 0x80 || frame[16..22] == p)
                                    }) {
                                        report(frame, i8::MIN, ch)
                                    }
                                }
                            }
                        }
                        (MPDU, 0) if self.scanning => {
                            if let Some((frame, rssi, ch)) = beacon(&self.channels, self.rx, data) {
                                if !self.station.is_some_and(|mac| mac == frame[10..16]) {
                                    if self
                                        .selected
                                        .as_ref()
                                        .is_some_and(|peer| peer[..] == frame[10..16])
                                    {
                                        self.candidate = Target::parse(frame, ch, word(data, self.rx.time));
                                        self.advertisement.clear();
                                        if self.candidate.is_some() {
                                            self.advertisement.extend_from_slice(frame);
                                        }
                                    }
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
                                return Err("Intel WLAN scan incomplete");
                            }
                            self.done = true;
                        }
                        (1, 0 | 1) => return Err("Intel WLAN unexpected firmware restart"),
                        _ => {}
                    }
                } else {
                    let Some((command, group, index)) = self.outstanding.take() else {
                        return Err("Intel WLAN unexpected scan reply");
                    };
                    // Legacy commands may be answered in either legacy group.
                    let group_ok = header[5] == group || group == 1 && header[5] == 0;
                    if seq != u16::from(index) || header[4] != command || !group_ok {
                        return Err("Intel WLAN unmatched scan reply");
                    }
                    if let Some((step, _)) = &mut self.startup {
                        if !data.is_empty() && data != [0; 4] {
                            return Err("Intel WLAN startup command rejected");
                        }
                        *step += 1;
                        advance = true;
                    } else if let Some((_, step)) = &mut self.setup {
                        let ok = match *step {
                            QUEUE_MANAGEMENT | QUEUE_DATA => {
                                self.queues.assign(*step == QUEUE_DATA, self.receiver.gen3, data)?;
                                true
                            }
                            BINDING => data == [0; 4],
                            // ADD_STA_SUCCESS, upper bits describe aggregation
                            STATION => data.len() == 4 && data[0] == 1,
                            // The regional reply may name the selected profile.
                            REGIONAL => data.len() <= 4,
                            _ => data.is_empty() || data == [0; 4],
                        };
                        if !ok {
                            return Err("Intel WLAN station context rejected");
                        }
                        *step += 1;
                        advance = true;
                    } else if self.bound.is_some() && command == 0x28 {
                        if !data.is_empty() && data != [0; 4] {
                            return Err("Intel WLAN association rejected");
                        }
                        self.associated = true;
                    } else if command == MCC {
                        if core::mem::take(&mut self.scan_next) {
                            self.channels.current(data)?;
                            start = true
                        } else {
                            // Keep the profile in force if the new one is bad.
                            let mut next = self.channels;
                            if next.current(data).is_ok() {
                                self.channels = next
                            }
                        }
                    } else if !data.is_empty() && data != [0; 4] {
                        return Err("Intel WLAN scan command rejected");
                    }
                }
            }
            self.recycle(bus, id - 1)?;
        }
        if self.done && self.outstanding.is_none() {
            self.scanning = false
        }
        if advance && self.outstanding.is_none() {
            if self.startup.is_some() {
                self.advance_startup(bus)?;
            } else {
                self.advance_station(bus)?;
            }
        } else if start {
            self.start(bus)?
        }
        // Confirm a proposed country between other commands. An association
        // in progress finishes on the profile it was started with.
        if self.channels.lar
            && self.outstanding.is_none()
            && self.startup.is_none()
            && self.setup.is_none()
            && (self.bound.is_none() || self.associated)
        {
            if let Some(country) = self.country.take() {
                let mut update = [0u8; 28];
                update[..3].copy_from_slice(&country);
                self.send(bus, MCC, &update)?;
            }
        }
        Ok(())
    }
}

// Order of the station setup commands. Each one waits for its reply.
const REGIONAL: u8 = 2;
const BINDING: u8 = 6;
const STATION: u8 = 7;
const QUEUE_MANAGEMENT: u8 = 11;
const QUEUE_DATA: u8 = 12;
const OPENING: u8 = 14;

// A directed selection always requires a fresh *passive* scan. No hidden
// SSID probes, cross-channel BSS reuse or fallback from protected to open.
impl Transport<'_> {
    pub(crate) fn selected_profile(
        &self,
        peer: [u8; 6],
        ch: u8,
        name: &[u8],
        security: libwifi::WifiSecurity,
    ) -> bool {
        self.active_candidate(ch)
            && self
                .candidate
                .is_some_and(|b| b.matches(peer, ch, name, security))
    }
    pub(crate) fn prepare_station(
        &mut self,
        bus: &mut impl Bus,
        info: Info,
        board: super::client::Board,
        peer: [u8; 6],
        ch: u8,
        name: &[u8],
        security: libwifi::WifiSecurity,
    ) -> Result<()> {
        if self.receiver.tx.is_none()
            || !self.active_candidate(ch)
            || self.bound.is_some()
            || !matches!(
                security,
                libwifi::WifiSecurity::Open
                    | libwifi::WifiSecurity::Wpa2Personal
                    | libwifi::WifiSecurity::Transition
                    | libwifi::WifiSecurity::Wpa3Personal
            )
        {
            return Err("Intel WLAN unsupported profile or channel");
        }
        let target = self
            .candidate
            .as_ref()
            .filter(|b| b.matches(peer, ch, name, security))
            .ok_or("Intel WLAN selected AP no longer matches")?;
        let local = self.station.ok_or("Intel WLAN missing station address")?;
        self.chain = info.tx & info.tx.wrapping_neg();
        let tables = (self.receiver.six_ghz, self.regions);
        self.setup = Some((Config::new(info, board, tables, local, target)?, 0));
        self.advance_station(bus)
    }

    fn advance_station(&mut self, bus: &mut impl Bus) -> Result<()> {
        let (cfg, step) = self.setup.as_mut().ok_or("Intel WLAN no pending setup")?;
        if *step == 1 && cfg.power.is_none() {
            *step = REGIONAL
        }
        if *step == REGIONAL && cfg.regional.is_none() {
            *step = REGIONAL + 1
        }
        let (id, group, version, data): (u8, u8, u8, &[u8]) = match *step {
            0 => (0x98, 1, 0, &cfg.antenna),
            1 => {
                let (bytes, size) = cfg.power.as_ref().ok_or("Intel WLAN missing limits")?;
                (0x9f, 1, 0, &bytes[..*size])
            }
            REGIONAL => {
                let (bytes, size) = cfg.regional.as_ref().ok_or("Intel WLAN missing offsets")?;
                (5, 4, 0, &bytes[..*size])
            }
            3 => (0x08, 1, 0, &cfg.phy),
            4 => (0x08, 5, 2, &cfg.rlc),
            5 => (0x28, 1, 0, &cfg.mac),
            BINDING => (0x2b, 1, 0, &cfg.binding),
            STATION => (0x18, 1, 0, &cfg.station),
            // Enable the firmware thermal cutoff before admitting traffic.
            8 => (4, 4, 0, &[0; 20]),
            9 => (0xa9, 1, 0, &cfg.keepalive),
            10 => (0x0f, 5, 0, &cfg.rates),
            QUEUE_MANAGEMENT | QUEUE_DATA => {
                let queue = self
                    .receiver
                    .tx
                    .as_ref()
                    .ok_or("Intel WLAN no queue memory")?
                    .request(*step == QUEUE_DATA);
                return self.submit(bus, 0x17, 5, 0, &queue);
            }
            // SESSION_PROTECTION v1 for MAC 0: add, CONF_ASSOC, 900 ms. The
            // firmware drops it as soon as the MAC becomes associated.
            13 => {
                let mut request = [0u8; 24];
                put(&mut request, 4, 1);
                put(&mut request, 12, 878);
                // The start notification may overtake the command reply.
                self.window = Window::Requested;
                return self.submit(bus, SESSION, 3, 0, &request);
            }
            OPENING => {
                match self.window {
                    Window::Requested => return Ok(()),
                    Window::Open => {}
                    _ => return Err("Intel WLAN no airtime for association"),
                }
                self.missed = 0;
                self.bound = Some(
                    self.candidate
                        .as_ref()
                        .ok_or("Intel WLAN missing selected AP")?
                        .channel,
                );
                self.setup = None;
                return Ok(());
            }
            _ => return Err("Intel WLAN invalid station setup stage"),
        };
        let mut copy = [0u8; 148];
        let n = data.len();
        copy[..n].copy_from_slice(data);
        self.submit(bus, id, group, version, &copy[..n])
    }
}

impl Transport<'_> {
    pub(crate) fn associate(&mut self, bus: &mut impl Bus, aid: u16) -> Result<()> {
        if self.bound.is_none() || self.associated || self.busy() {
            return Err("Intel WLAN unexpected association");
        }
        let cfg = self
            .candidate
            .as_ref()
            .ok_or("Intel WLAN missing AP")?
            .mac(self.station.ok_or("Intel WLAN missing MAC")?, Some(aid))?;
        self.submit(bus, 0x28, 1, 0, &cfg)
    }
    /// Lost and acknowledged frames since the previous call.
    pub(crate) fn delivered(&mut self) -> [u32; 2] {
        core::mem::take(&mut self.delivered)
    }
    /// Another data packet fits next to those in flight.
    pub(crate) fn room(&self) -> bool {
        self.associated && !self.commanding() && self.queues.room()
    }
    /// Reason why a bound station can no longer use its link. An associated
    /// MAC does not forward beacons, the firmware counts missing ones.
    pub(crate) fn link_lost(&self) -> Option<&'static str> {
        let channel = self.bound?;
        let joining = matches!(self.outstanding, Some((0x28, _, _)));
        if !self.associated {
            return (!joining && self.window != Window::Open)
                .then_some("Intel WLAN association window expired");
        }
        if self.missed > MISSED_LIMIT {
            return Some("Intel WLAN beacons lost");
        }
        (!self.channels.active(channel)).then_some("Intel WLAN channel no longer permitted")
    }
    pub(crate) fn transmit(&mut self, bus: &mut impl Bus, mpdu: &[u8]) -> Result<()> {
        let channel = self.bound.ok_or("Intel WLAN unbound")?;
        let target = self.candidate.as_ref().ok_or("Intel WLAN missing AP")?;
        if !permitted(target.security, mpdu)
            || !self.active_candidate(channel)
            || mpdu.len() < 24
            || !self.station.is_some_and(|mac| mpdu[10..16] == mac)
            || !self.selected.is_some_and(|peer| {
                mpdu[4..10] == peer && (self.associated || mpdu[16..22] == peer)
            })
            || matches!(mpdu[0], 8 | 0xc0 | 0xd0) != self.associated
        {
            return Err("Intel WLAN station frame outside association");
        }
        self.queues.post(
            bus,
            self.receiver
                .tx
                .as_ref()
                .ok_or("Intel WLAN TX buffers missing")?,
            self.chain,
            target,
            mpdu,
        )
    }
}
