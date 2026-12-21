// SPDX-License-Identifier: MIT
//! UAC1 isochronous capture. Selection performs no USB transfers. The
//! kernel recording broker opens one attachment only after informed consent.
use super::super::audio::{
    format::PcmMode,
    input::{self, Mode},
};
use super::*;
use alloc::boxed::Box;
use core::sync::atomic::AtomicU8;

static GAIN: AtomicU8 = AtomicU8::new(100);
const DEPTH: usize = 32;

#[derive(Clone, Copy)]
pub(crate) struct Device {
    pub(crate) port: u8,
    addr: u8,
    attachment: u64,
    high: bool,
    mode: Mode,
}

pub(crate) fn select() -> Option<Device> {
    let devices = super::super::USB_DEVICES.lock();
    for dev in devices.iter() {
        if dev.controller != ControllerType::Xhci
            || !matches!(dev.speed, UsbSpeed::Full | UsbSpeed::High)
            || !dev
                .interfaces
                .iter()
                .any(|i| i.class == 1 && i.subclass == 2 && i.protocol == 0)
        {
            continue;
        }
        let high = dev.speed == UsbSpeed::High;
        let Some(mode) = input::select(&dev.config_raw, high) else {
            continue;
        };
        let guard = XHCI_CTRL.lock();
        let ctrl = guard.owner(dev.address).filter(|c| !c.halted)?;
        let Ok(idx) = ctrl.slot(dev.address) else {
            continue;
        };
        return Some(Device {
            port: dev.port,
            addr: dev.address,
            attachment: ctrl.slots[idx].attachment,
            high,
            mode,
        });
    }
    None
}

pub(crate) fn gain(set: Option<u8>) -> Option<(u8, u8)> {
    select()?;
    if let Some(level) = set {
        GAIN.store(level.min(100), Ordering::Relaxed);
    }
    Some((1, GAIN.load(Ordering::Relaxed)))
}

#[derive(Default, Clone, Copy)]
struct Packet {
    ptr: u64,
    bytes: usize,
    offset: usize,
}

pub(super) struct Input {
    pages: Vec<Page>,
    packets: [Packet; DEPTH],
    size: usize,
    first: usize,
    queued: usize,
    ready: usize,
    failed: bool,
}
impl Input {
    fn new(size: usize) -> ResultHC<Box<Self>> {
        let mut pages = Vec::with_capacity(DEPTH / 16);
        for _ in 0..DEPTH / 16 {
            pages.push(Page::new()?);
        }
        Ok(Box::new(Self {
            pages,
            packets: [Packet::default(); DEPTH],
            size,
            first: 0,
            queued: 0,
            ready: 0,
            failed: false,
        }))
    }

    pub(super) fn complete(&mut self, ptr: u64, status: u32) {
        let code = (status >> 24) as u8;
        if matches!(code, 14 | 15) {
            return;
        } // empty endpoint, no TD
        let Some(n) =
            (self.ready..self.queued).find(|i| self.packets[(self.first + i) % DEPTH].ptr == ptr)
        else {
            return;
        };
        let residual = (status & 0xffffff) as usize;
        let packet = &mut self.packets[(self.first + n) % DEPTH];
        if matches!(code, CC_SUCCESS | CC_SHORT_PACKET) && residual <= self.size {
            packet.bytes = self.size - residual;
        } else if code != 23 {
            // missed service returns no data
            self.failed = true;
        }
        // Earlier missed intervals are represented by empty packets.
        self.ready = n + 1;
    }

    fn consume(&mut self, out: &mut [u8], channels: u8, stale: bool) -> usize {
        let mut n = 0;
        let frame_bytes = channels as usize * 2;
        let gain = GAIN.load(Ordering::Relaxed);
        while self.ready > 0 && n + 4 <= out.len() {
            let index = self.first;
            let sample = &mut self.packets[index];
            if !stale && sample.bytes >= frame_bytes {
                let ptr = self.pages[index / 16].ptr();
                // Only completed and unqueued packets are CPU-owned.
                let raw = unsafe {
                    core::slice::from_raw_parts(
                        ptr.add((index % 16) * 256 + sample.offset),
                        sample.bytes - sample.offset,
                    )
                };
                let used = input::convert(raw, &mut out[n..], channels, gain);
                n += used;
                sample.offset += used / 4 * frame_bytes;
                if sample.offset + frame_bytes <= sample.bytes {
                    break;
                }
            }
            self.first = (self.first + 1) % DEPTH;
            self.ready -= 1;
            self.queued -= 1;
        }
        n
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        for page in &self.pages {
            page.clear();
        }
    }
}

pub(crate) struct Stream {
    device: Device,
    dci: usize,
    last: u32,
}

impl Stream {
    pub(crate) fn open(device: Device, now: u32) -> ResultHC<Self> {
        let mode = device.mode;
        let dci = endpoint_dci(mode.endpoint)?;
        let mut ring = Ring::new()?;
        ring.capture = Some(Input::new(mode.packet as usize)?);
        iso::activate(
            device.addr,
            device.high,
            PcmMode {
                interface: mode.interface,
                alternate: mode.alternate,
                endpoint: mode.endpoint,
                max_packet: mode.packet,
                set_rate: mode.set_rate,
                clock: None,
            },
            ring,
            Some(device.attachment),
        )?;
        Ok(Self {
            device,
            dci,
            last: now,
        })
    }

    pub(crate) fn read(&mut self, out: &mut [u8], now: u32) -> Option<usize> {
        let mut guard = XHCI_CTRL.lock();
        let ctrl = guard.stream_owner(self.device.attachment)?;
        for _ in 0..RING_SIZE {
            if ctrl.next_event().is_none() {
                break;
            }
        }
        let slot = ctrl
            .slots
            .iter_mut()
            .find(|s| s.attachment == self.device.attachment && s.addr != 0)?;
        let id = slot.id;
        let ring = slot.endpoints[self.dci].as_mut()?;
        let input = ring.capture.as_mut()?;
        if input.failed {
            return None;
        }
        let stale = now.wrapping_sub(self.last) > 250;
        let n = input.consume(out, self.device.mode.channels, stale);
        self.last = now;
        let count = DEPTH - input.queued;
        for _ in 0..count {
            let input = ring.capture.as_ref()?;
            let at = (input.first + input.queued) % DEPTH;
            let param = input.pages[at / 16].0 + ((at % 16) * 256) as u64;
            let status = input.size as u32;
            let ptr = ring.submit(&[Trb {
                param,
                status,
                ctrl: iso::TRB_ISOCH << 10 | TRB_IOC | TRB_ISP | iso::SCHEDULE_IMMEDIATE,
            }]);
            let input = ring.capture.as_mut()?;
            input.packets[at] = Packet {
                ptr,
                ..Packet::default()
            };
            input.queued += 1;
        }
        if count > 0 {
            ctrl.doorbell(id, self.dci as u32);
        }
        Some(n)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut guard = XHCI_CTRL.lock();
        let Some(ctrl) = guard.stream_owner(self.device.attachment) else {
            return;
        };
        let Some(idx) = ctrl
            .slots
            .iter()
            .position(|s| s.attachment == self.device.attachment && s.addr != 0)
        else {
            return;
        };
        let id = ctrl.slots[idx].id;
        let _ = ctrl.endpoint_command(iso::STOP_ENDPOINT, id, self.dci, 0);
        let idle = SetupPacket {
            bm_request_type: 1,
            b_request: 11,
            w_value: 0,
            w_index: self.device.mode.interface as u16,
            w_length: 0,
        };
        let reset = ctrl.control(idx, &idle);
        // A timeout may already have disabled and removed this slot.
        if reset.is_err() {
            if ctrl.slot(self.device.addr) == Ok(idx) {
                ctrl.disable(idx);
            }
            return;
        }
        let highest = (1..32)
            .rev()
            .find(|&d| d != self.dci && ctrl.slots[idx].endpoints[d].is_some())
            .unwrap_or(1);
        ctrl.input.clear();
        ctrl.input.put32(0, 1 << self.dci);
        ctrl.slot_input(
            idx,
            if self.device.high { PSI_HIGH } else { PSI_FULL },
            highest,
            0,
        );
        if ctrl.command(TRB_CONFIG_ENDPOINT, id, ctrl.input.0).is_ok() {
            ctrl.slots[idx].endpoints[self.dci] = None;
        } else {
            ctrl.disable(idx);
        }
    }
}
