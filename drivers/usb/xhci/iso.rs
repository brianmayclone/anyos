// SPDX-License-Identifier: MIT
//! Native xHCI isochronous transfers. Audio sends one packet per millisecond,
//! cameras have their own rhythm. Buffer ownership stays with the endpoint
//! until completion or a successful Disable Slot.
use super::super::audio::format::PcmMode;
use super::talk::{Device, Host, Wait};
use super::*;
use crate::task::scheduler::current_tid;
use alloc::boxed::Box;

const PACKET: usize = 48 * 4;
const DEPTH: usize = 64;
pub(super) const TRB_ISOCH: u32 = 5;
pub(super) const STOP_ENDPOINT: u32 = 15;
const SET_DEQUEUE: u32 = 16;
pub(super) const SCHEDULE_IMMEDIATE: u32 = 1 << 31;

pub(super) struct Playback {
    pages: Vec<Page>,
    pending: [(u64, u8); DEPTH],
    head: usize,
    len: usize,
    frames: usize,
}

impl Playback {
    fn new() -> ResultHC<Box<Self>> {
        let mut pages = Vec::with_capacity(DEPTH / 16);
        for _ in 0..DEPTH / 16 {
            pages.push(Page::new()?);
        }
        Ok(Box::new(Self {
            pages,
            pending: [(0, 0); DEPTH],
            head: 0,
            len: 0,
            frames: 0,
        }))
    }

    pub(super) fn complete(&mut self, ptr: u64, code: u8) {
        // Ring underrun (empty after the last TD) does not return a buffer.
        if code == 14 || self.len == 0 {
            return;
        }
        let Some(n) = (0..self.len).find(|i| self.pending[(self.head + i) % DEPTH].0 == ptr) else {
            return;
        };
        // Endpoint events are ordered. A missed service can skip a TD.
        for _ in 0..=n {
            self.frames -= self.pending[self.head].1 as usize;
            self.head = (self.head + 1) % DEPTH;
            self.len -= 1;
        }
    }
}

pub(in crate::drivers::usb) struct Stream {
    attachment: u64,
    dci: usize,
    pub(super) token: u64,
}

pub(in crate::drivers::usb) fn open(addr: u8, high: bool, mode: PcmMode) -> ResultHC<Stream> {
    let mut ring = Ring::new()?;
    ring.playback = Some(Playback::new()?);
    activate(addr, high, mode, AUDIO, ring, None)
}

/// How often an endpoint is served
#[derive(Clone, Copy)]
pub(super) struct Rhythm {
    /// Exponent for the number of microframes in an interval
    pub interval: u32,
    /// Packets in an interval beyond the first
    pub burst: u32,
}

pub(super) const AUDIO: Rhythm = Rhythm { interval: 3, burst: 0 };

/// Input endpoints must still belong to the attachment selected before the
/// permission dialog opened. Never switch to a newly attached microphone.
pub(super) fn activate(
    addr: u8,
    high: bool,
    mode: PcmMode,
    rhythm: Rhythm,
    mut ring: Ring,
    expected: Option<u64>,
) -> ResultHC<Stream> {
    let dci = endpoint_dci(mode.endpoint)?;
    let input = dci & 1 != 0;
    if input != expected.is_some() || input != (ring.capture.is_some() || ring.video.is_some()) {
        return Err("wrong transfer direction");
    }
    let device = Device::find(addr)?;
    if expected.is_some_and(|generation| generation != device.attachment) {
        return Err("USB audio device changed");
    }
    let speed = if high { PSI_HIGH } else { PSI_FULL };
    vacate(device, dci)?;
    let holder = Holder::new(speed, mode.interface);
    if let Some(clock) = mode.clock {
        clock.prepare(|request, selector, write, bytes| {
            let setup = SetupPacket {
                bm_request_type: if write { 0x21 } else { 0xa1 },
                b_request: request,
                w_value: (selector as u16) << 8,
                w_index: clock.index,
                w_length: bytes.len() as u16,
            };
            if write {
                return device.ask(&setup, bytes).map(|_| ());
            }
            let data = device.ask(&setup, &[])?;
            if data.len() != bytes.len() {
                return Err("UAC2: short clock reply");
            }
            bytes.copy_from_slice(&data);
            Ok(())
        })?;
    }
    let (id, command) = device.with(|ctrl, idx| {
        // Somebody else may have been faster.
        if ctrl.slots[idx].endpoints[dci].is_some() {
            return Err("endpoint busy");
        }
        let next = Page::new()?;
        let highest = ctrl.slots[idx].endpoints.iter().rposition(Option::is_some).unwrap_or(1);
        ring.holder = Some(holder);
        ctrl.slots[idx].endpoints[dci] = Some(ring);
        ctrl.input.clear();
        ctrl.slot_input(idx, speed, highest.max(dci), 1 << dci);
        let kind = if input { 5 } else { 1 };
        ctrl.endpoint_input(idx, dci, kind, mode.max_packet);
        let offset = (dci + 1) * ctrl.ctx_size;
        // Isochronous endpoints have no retries (CErr) and below SuperSpeed no Mult.
        let bytes = mode.max_packet as u32 * (rhythm.burst + 1);
        ctrl.input.put32(offset, rhythm.interval << 16);
        ctrl.input.put32(
            offset + 4,
            (mode.max_packet as u32) << 16 | rhythm.burst << 8 | kind << 3,
        );
        ctrl.input
            .put32(offset + 16, bytes << 16 | if input { bytes } else { PACKET as u32 });
        Ok((ctrl.slots[idx].id, core::mem::replace(&mut ctrl.input, next)))
    })?;
    if let Err(e) = device.host.command(TRB_CONFIG_ENDPOINT, u32::from(id) << 24, Some(command)) {
        if e == COMMAND_REFUSED {
            // Not enough bandwidth, for example. Another attempt must stay possible.
            let _ = device.with(|ctrl, idx| {
                ctrl.slots[idx].endpoints[dci] = None;
                Ok(())
            });
        } else {
            // Nobody knows whether the controller uses the ring.
            device.give_up();
        }
        return Err(e);
    }
    let interface = SetupPacket {
        bm_request_type: 1,
        b_request: 11,
        w_value: mode.alternate as u16,
        w_index: mode.interface as u16,
        w_length: 0,
    };
    let mut started = device.ask(&interface, &[]);
    if started.is_ok() && mode.set_rate {
        let request = SetupPacket {
            bm_request_type: 0x22,
            b_request: 1,
            w_value: 0x100,
            w_index: mode.endpoint as u16,
            w_length: 3,
        };
        started = device.ask(&request, &[0x80, 0xbb, 0]);
    }
    if let Err(err) = started {
        // After a timeout the device is gone already, and all this fails.
        let _ = device.ask(&SetupPacket { w_value: 0, ..interface }, &[]);
        release(device, speed, dci);
        return Err(err);
    }
    device.with(|ctrl, idx| {
        let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or(GONE)?;
        if !input {
            // The system plays, whichever thread has found the device.
            ring.holder = None;
        }
        Ok(())
    })?;
    Ok(Stream { attachment: device.attachment, dci, token: holder.token })
}

/// A program that records, or whoever closes its endpoint. The system itself
/// plays sound and is not named here.
#[derive(Clone, Copy)]
pub(super) struct Holder {
    tid: u32,
    /// Changes with every holder, so that only one of them closes the endpoint
    token: u64,
    speed: u32,
    interface: u8,
}

impl Holder {
    fn new(speed: u32, interface: u8) -> Self {
        static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
        Self { tid: current_tid(), token: NEXT.fetch_add(1, Ordering::Relaxed), speed, interface }
    }
}

/// Stop an input stream, select the setting without bandwidth and release the
/// endpoint. Its buffers are freed only once the controller let go of them.
pub(super) fn close(addr: u8, attachment: u64, dci: usize, token: u64) {
    if let Ok(device) = Device::find(addr).and_then(|d| (d.attachment == attachment).then_some(d).ok_or(GONE)) {
        // Somebody else may have closed it already.
        let _ = finish(device, dci, token);
    }
}

/// The endpoint must be free. A program can be ended at any time. If nobody
/// has closed what it used, whoever comes next does.
pub(super) fn vacate(device: Device, dci: usize) -> ResultHC<()> {
    let Some(holder) = device.with(|ctrl, idx| Ok(ctrl.slots[idx].endpoints[dci].as_ref().map(|ring| ring.holder)))?
    else {
        return Ok(());
    };
    // Not under the lock of the controllers
    let left = holder.filter(|h| Wait::new().left_by(h.tid)).ok_or("endpoint busy")?;
    finish(device, dci, left.token)
}

/// Switch off what an ended thread recorded with. It may have been ended in the
/// middle of a call, then it had no chance to do that.
pub(crate) fn left(tid: u32) {
    while let Some((device, dci, token)) = held_by(tid) {
        if finish(device, dci, token).is_err() {
            break;
        }
    }
}

fn held_by(tid: u32) -> Option<(Device, usize, u64)> {
    let guard = XHCI_CTRL.lock();
    for (index, ctrl) in guard.hosts.iter().enumerate() {
        for slot in ctrl.slots.iter().filter(|s| s.addr != 0) {
            for (dci, ring) in slot.endpoints.iter().enumerate() {
                if let Some(holder) = ring.as_ref().and_then(|r| r.holder).filter(|h| h.tid == tid) {
                    let device = Device { host: Host::of(&guard, index), attachment: slot.attachment };
                    return Some((device, dci, holder.token));
                }
            }
        }
    }
    None
}

/// Close the endpoint in the place of the holder with this token.
fn finish(device: Device, dci: usize, token: u64) -> ResultHC<()> {
    let before = device.with(|ctrl, idx| {
        let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or(GONE)?;
        let before = ring.holder.filter(|h| h.token == token).ok_or("endpoint busy")?;
        ring.holder = Some(Holder::new(before.speed, before.interface));
        Ok(before)
    })?;
    // Nobody may queue packets any more.
    camera::forget(device.attachment, dci);
    shut(device, before.speed, before.interface, dci);
    Ok(())
}

fn shut(device: Device, speed: u32, interface: u8, dci: usize) {
    let Ok(id) = device.with(|ctrl, idx| Ok(ctrl.slots[idx].id)) else {
        return;
    };
    let _ = device.host.command(STOP_ENDPOINT, u32::from(id) << 24 | (dci as u32) << 16, None);
    let idle = SetupPacket {
        bm_request_type: 1,
        b_request: 11,
        w_value: 0,
        w_index: interface as u16,
        w_length: 0,
    };
    if device.ask(&idle, &[]).is_err() {
        device.give_up();
        return;
    }
    release(device, speed, dci);
}

/// The controller drops the endpoint, and only then its memory is free.
fn release(device: Device, speed: u32, dci: usize) {
    let prepared = device.with(|ctrl, idx| {
        let next = Page::new()?;
        let highest = (1..32)
            .rev()
            .find(|&d| d != dci && ctrl.slots[idx].endpoints[d].is_some())
            .unwrap_or(1);
        ctrl.input.clear();
        ctrl.input.put32(0, 1 << dci);
        ctrl.slot_input(idx, speed, highest, 0);
        Ok((ctrl.slots[idx].id, core::mem::replace(&mut ctrl.input, next)))
    });
    let dropped = prepared.and_then(|(id, input)| {
        device.host.command(TRB_CONFIG_ENDPOINT, u32::from(id) << 24, Some(input))
    });
    if dropped.is_err() {
        device.give_up();
        return;
    }
    let _ = device.with(|ctrl, idx| {
        ctrl.slots[idx].endpoints[dci] = None;
        Ok(())
    });
}

impl Stream {
    fn with_ring(&self, action: impl FnOnce(&mut Ring) -> usize) -> usize {
        let mut guard = XHCI_CTRL.lock();
        let Some(ctrl) = guard.stream_owner(self.attachment) else {
            return 0;
        };
        for _ in 0..RING_SIZE {
            if ctrl.next_event().is_none() {
                break;
            }
        }
        let Some(slot) = ctrl
            .slots
            .iter_mut()
            .find(|s| s.attachment == self.attachment && s.addr != 0)
        else {
            return 0;
        };
        let id = slot.id;
        let Some(ring) = slot.endpoints[self.dci].as_mut() else {
            return 0;
        };
        let at = ring.next_ptr();
        let value = action(ring);
        if ring.next_ptr() != at {
            ctrl.doorbell(id, self.dci as u32);
        }
        value
    }

    pub(in crate::drivers::usb) fn queued(&self) -> usize {
        self.with_ring(|ring| ring.playback.as_ref().map_or(0, |p| p.frames))
    }

    pub(in crate::drivers::usb) fn submit(&self, data: &[u8], volume: u8) -> usize {
        self.with_ring(|ring| {
            let mut used = 0;
            while data.len() - used >= PACKET || (used == 0 && data.len() >= 4) {
                let p = ring.playback.as_mut().unwrap();
                if p.len == DEPTH {
                    break;
                }
                let tail = (p.head + p.len) % DEPTH;
                let page = &p.pages[tail / 16];
                let offset = (tail % 16) * 256;
                let bytes = (data.len() - used).min(PACKET) & !3;
                // Each packet fits a single aligned DMA page. Only the free
                // tail is CPU owned. Pad a final partial millisecond with zero.
                let out =
                    unsafe { core::slice::from_raw_parts_mut(page.ptr().add(offset), PACKET) };
                for (src, dst) in data[used..used + bytes]
                    .chunks_exact(2)
                    .zip(out.chunks_exact_mut(2))
                {
                    let sample = i16::from_le_bytes([src[0], src[1]]) as i32;
                    dst.copy_from_slice(&((sample * volume as i32 / 100) as i16).to_le_bytes());
                }
                out[bytes..].fill(0);
                let param = page.0 + offset as u64;
                let ptr = ring.submit(&[Trb {
                    param,
                    status: PACKET as u32,
                    ctrl: TRB_ISOCH << 10 | TRB_IOC | SCHEDULE_IMMEDIATE,
                }]);
                let p = ring.playback.as_mut().unwrap();
                p.pending[tail] = (ptr, (bytes / 4) as u8);
                p.len += 1;
                p.frames += bytes / 4;
                used += bytes;
            }
            used
        })
    }

    pub(in crate::drivers::usb) fn stop(&self) {
        // Stop fetching before skipping pending TDs. Writing silence into
        // live DMA memory would race the hardware. A failed command keeps
        // the pages owned by xHCI until a confirmed slot disable.
        let mut guard = XHCI_CTRL.lock();
        let Some(ctrl) = guard.stream_owner(self.attachment) else {
            return;
        };
        let Some(idx) = ctrl
            .slots
            .iter()
            .position(|s| s.attachment == self.attachment && s.addr != 0)
        else {
            return;
        };
        let slot = &ctrl.slots[idx];
        let id = slot.id;
        let Some(ring) = slot.endpoints[self.dci].as_ref() else {
            return;
        };
        if !ring.playback.as_ref().is_some_and(|p| p.len > 0) {
            return;
        }
        let dequeue = ring.next_ptr() | ring.cycle as u64;
        if ctrl
            .endpoint_command(STOP_ENDPOINT, id, self.dci, 0)
            .is_err()
            || ctrl
                .endpoint_command(SET_DEQUEUE, id, self.dci, dequeue)
                .is_err()
        {
            return;
        }
        let ring = ctrl.slots[idx].endpoints[self.dci].as_mut().unwrap();
        let p = ring.playback.as_mut().unwrap();
        p.head = 0;
        p.len = 0;
        p.frames = 0;
    }
}
