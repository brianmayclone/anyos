// SPDX-License-Identifier: MIT
//! Kernel-only xHCI UVC transport: bulk cameras on the default alternate and
//! isochronous high-speed cameras, as built into most laptops.
//! Only the capture service enters open, after a one-time camera grant.
use super::super::audio::format::PcmMode;
use super::*;
use crate::drivers::usb::media::{self, uvc};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::boxed::Box;

pub(crate) const MAX_FRAME: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(crate) struct Device {
    addr: u8,
    attachment: u64,
    speed: UsbSpeed,
    pub mode: [u8; media::RECORD],
}

fn supported(mode: &[u8], speed: UsbSpeed) -> bool {
    mode[0] == 1
        && match mode[4] {
            2 => mode[2] == 0,
            1 => mode[2] != 0 && speed == UsbSpeed::High,
            _ => false,
        }
}

/// Retain the controller-assigned attachment generation across approval.
pub(crate) fn select() -> Option<Device> {
    let devices = super::super::USB_DEVICES.lock();
    for dev in devices.iter() {
        if dev.controller != ControllerType::Xhci {
            continue;
        }
        let mut records = [0; media::RECORD * 16];
        let count = media::discover(&dev.config_raw, &mut records);
        let Some(mode) = records[..count * media::RECORD]
            .chunks_exact(media::RECORD)
            .find(|r| supported(r, dev.speed))
        else {
            continue;
        };
        let guard = XHCI_CTRL.lock();
        let ctrl = guard.owner(dev.address)?;
        let Ok(slot) = ctrl.slot(dev.address) else {
            continue;
        };
        return Some(Device {
            addr: dev.address,
            attachment: ctrl.slots[slot].attachment,
            speed: dev.speed,
            mode: mode.try_into().ok()?,
        });
    }
    None
}

/// Packets under way. A camera on high speed sends up to 8000 per second. The
/// event ring holds 255 entries, so this many can never overflow it.
const DEPTH: usize = 144;
/// Time between two visits of the worker, far below what DEPTH bridges
const VISIT_MS: u32 = 4;

#[derive(Clone, Copy, Default)]
struct Packet {
    trb: u64,
    /// None if the packet was lost on the bus
    bytes: Option<usize>,
    /// Something is missing before this packet.
    gap: bool,
}

pub(super) struct Packets {
    pages: Vec<Page>,
    packets: [Packet; DEPTH],
    size: usize,
    /// Buffers in one page
    share: usize,
    first: usize,
    queued: usize,
    ready: usize,
    gap: bool,
}

impl Packets {
    fn new(size: usize) -> ResultHC<Box<Self>> {
        if !(1..=4096).contains(&size) {
            return Err("UVC: packet size");
        }
        // A buffer must not cross a page, as the pages are not contiguous.
        let share = 4096 / size.next_power_of_two();
        let mut pages = Vec::with_capacity(DEPTH.div_ceil(share));
        for _ in 0..DEPTH.div_ceil(share) {
            pages.push(Page::new()?);
        }
        Ok(Box::new(Self {
            pages,
            packets: [Packet::default(); DEPTH],
            size,
            share,
            first: 0,
            queued: 0,
            ready: 0,
            gap: true,
        }))
    }

    fn place(&self, at: usize) -> (usize, usize) {
        (at / self.share, at % self.share * (4096 / self.share))
    }

    pub(super) fn complete(&mut self, trb: u64, status: u32) {
        let code = (status >> 24) as u8;
        if matches!(code, 14 | 15) {
            // The queue ran empty: what follows does not join on.
            match self.ready < self.queued {
                true => self.packets[(self.first + self.ready) % DEPTH].gap = true,
                false => self.gap = true,
            }
            return;
        }
        let Some(n) =
            (self.ready..self.queued).find(|i| self.packets[(self.first + i) % DEPTH].trb == trb)
        else {
            return;
        };
        let residual = (status & 0xff_ffff) as usize;
        if matches!(code, CC_SUCCESS | CC_SHORT_PACKET) && residual <= self.size {
            self.packets[(self.first + n) % DEPTH].bytes = Some(self.size - residual);
        }
        // Packets without an event of their own were missed.
        self.ready = n + 1;
    }

    /// Hand arrived packets to the assembler until an image is complete.
    fn assemble(&mut self, frames: &mut uvc::Frames) -> bool {
        while self.ready > 0 {
            let at = self.first;
            let packet = self.packets[at];
            self.first = (at + 1) % DEPTH;
            self.ready -= 1;
            self.queued -= 1;
            if packet.gap || packet.bytes.is_none() {
                frames.discard();
            }
            let Some(bytes @ 1..) = packet.bytes else {
                continue;
            };
            let (page, offset) = self.place(at);
            // Completed packets belong to the CPU until they are queued again.
            let data =
                unsafe { core::slice::from_raw_parts(self.pages[page].ptr().add(offset), bytes) };
            if frames.push(data).is_some() {
                return true;
            }
        }
        false
    }
}

impl Drop for Packets {
    fn drop(&mut self) {
        // No image may stay in memory that others get.
        for page in &self.pages {
            page.clear();
        }
    }
}

/// The running isochronous camera. A program that is busy with an image would
/// lose the next ones, so a worker collects them.
struct Live {
    id: u64,
    attachment: u64,
    dci: usize,
    burst: u32,
    frames: uvc::Frames,
    latest: Vec<u8>,
    /// Bytes of an image that nobody has fetched, or 0
    fresh: usize,
    failed: bool,
    served: bool,
}

static LIVE: Spinlock<Option<Box<Live>>> = Spinlock::new(None);

/// Stop collecting the packets of this endpoint.
pub(super) fn forget(attachment: u64, dci: usize) {
    let live = LIVE.lock().take_if(|l| l.attachment == attachment && l.dci == dci);
    drop(live);
}

impl Live {
    fn visit(&mut self) -> Option<()> {
        let mut guard = XHCI_CTRL.lock();
        let ctrl = guard.stream_owner(self.attachment)?;
        for _ in 0..RING_SIZE {
            if ctrl.next_event().is_none() {
                break;
            }
        }
        let slot = ctrl
            .slots
            .iter_mut()
            .find(|s| s.attachment == self.attachment && s.addr != 0)?;
        let id = slot.id;
        let ring = slot.endpoints[self.dci].as_mut()?;
        let packets = ring.video.as_mut()?;
        while packets.assemble(&mut self.frames) {
            self.fresh = self.frames.take(&mut self.latest);
        }
        let count = DEPTH - packets.queued;
        for _ in 0..count {
            let packets = ring.video.as_ref()?;
            let at = (packets.first + packets.queued) % DEPTH;
            let (page, offset) = packets.place(at);
            let (param, size) = (packets.pages[page].0 + offset as u64, packets.size);
            let trb = ring.submit(&[Trb {
                param,
                status: size as u32,
                // Bits 16..19: packets in the last burst, less one
                ctrl: iso::TRB_ISOCH << 10
                    | TRB_IOC
                    | TRB_ISP
                    | iso::SCHEDULE_IMMEDIATE
                    | self.burst << 16,
            }]);
            let packets = ring.video.as_mut()?;
            let gap = core::mem::take(&mut packets.gap) || packets.queued == packets.ready;
            packets.packets[at] = Packet { trb, bytes: None, gap };
            packets.queued += 1;
        }
        if count > 0 {
            ctrl.doorbell(id, self.dci as u32);
        }
        Some(())
    }
}

extern "C" fn collect() {
    let mut mine = None;
    loop {
        {
            let mut live = LIVE.lock();
            let Some(live) = live.as_mut() else { break };
            if mine.is_none() && !live.served {
                live.served = true;
                mine = Some(live.id);
            }
            if mine != Some(live.id) || live.failed {
                break;
            }
            live.failed = live.visit().is_none();
        }
        scheduler::sleep_until(get_ticks().wrapping_add(VISIT_MS));
    }
    scheduler::exit_current(0);
}

enum Pipe {
    Bulk { packet: u16, dma: Page, frames: uvc::Frames },
    Isochronous { id: u64, dci: usize, token: u64, image: Vec<u8> },
}

pub(crate) struct Camera {
    device: Device,
    frame_size: usize,
    pipe: Pipe,
}

impl Camera {
    pub(crate) fn open(device: Device) -> ResultHC<Self> {
        let Device { addr, attachment, mode, .. } = device;
        let bulk = mode[4] == 2;
        let config = if bulk {
            Vec::new()
        } else {
            let devices = super::super::USB_DEVICES.lock();
            devices
                .iter()
                .find(|d| d.controller == ControllerType::Xhci && d.address == addr)
                .map(|d| d.config_raw.clone())
                .ok_or("UVC: device changed")?
        };
        let dci = endpoint_dci(mode[3])?;
        let limit = if bulk { 4096 } else { 3 * 1024 };
        let frames = {
            let found = super::talk::Device::find(addr)?;
            if found.attachment != attachment {
                return Err("UVC: device changed");
            }
            if !bulk {
                // Before the first question: it would disturb a running camera.
                iso::vacate(found, dci)?;
            } else if !found.with(|ctrl, idx| Ok(ctrl.slots[idx].endpoints[dci].is_some()))? {
                return Err("UVC: endpoint unavailable");
            }
            uvc::negotiate(&mode, limit, MAX_FRAME, |request, selector, data| {
                let setup = SetupPacket {
                    bm_request_type: if request == 1 { 0x21 } else { 0xa1 },
                    b_request: request,
                    w_value: selector,
                    w_index: mode[1] as u16,
                    w_length: data.len() as u16,
                };
                if request == 1 {
                    found.ask(&setup, data).ok().map(|_| data.len())
                } else {
                    let received = found.ask(&setup, &[]).ok()?;
                    if received.len() != data.len() {
                        return None;
                    }
                    data.copy_from_slice(&received);
                    Some(data.len())
                }
            })
            .ok_or("UVC: negotiation failed")?
        };
        let frame_size = frames.frame_size();
        let pipe = if bulk {
            let packet = u16::from_le_bytes([mode[22], mode[23]]);
            Pipe::Bulk { packet, dma: Page::new()?, frames }
        } else {
            let image = blank(frame_size)?;
            let (id, token) = start(device, &config, dci, frames)?;
            Pipe::Isochronous { id, dci, token, image }
        };
        Ok(Self { device, frame_size, pipe })
    }

    pub(crate) fn frame_size(&self) -> usize {
        self.frame_size
    }

    /// Bulk: one bounded USB transaction at a time, so that callers can observe
    /// revocation and detach between transfers, even on a broken stream.
    /// Isochronous: the newest image, if there is one since the last call.
    pub(crate) fn next(&mut self) -> ResultHC<Option<&[u8]>> {
        let (dma, frames) = match &mut self.pipe {
            Pipe::Bulk { dma, frames, .. } => (dma, frames),
            Pipe::Isochronous { id, image, .. } => {
                let mut live = LIVE.lock();
                let live = live
                    .as_mut()
                    .filter(|l| l.id == *id && !l.failed)
                    .ok_or("UVC: stream ended")?;
                let bytes = core::mem::take(&mut live.fresh);
                if bytes == 0 {
                    return Ok(None);
                }
                core::mem::swap(&mut live.latest, image);
                return Ok(Some(&image[..bytes]));
            }
        };
        let device = super::talk::Device::find(self.device.addr)?;
        if device.attachment != self.device.attachment {
            return Err("xHCI: attachment changed");
        }
        let n = match device.bulk(self.device.mode[3], dma.0, frames.transfer_size(), 1000, false) {
            Ok(n) => n,
            Err(e) => {
                frames.discard();
                return Err(e);
            }
        };
        if n == 0 {
            return Ok(None);
        }
        if n > frames.transfer_size() {
            frames.discard();
            return Err("UVC: oversized transfer");
        }
        Ok(frames.push(unsafe { core::slice::from_raw_parts(dma.ptr(), n) }))
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        if let Pipe::Isochronous { id, dci, token, .. } = self.pipe {
            let live = LIVE.lock().take_if(|l| l.id == id);
            drop(live);
            let d = &self.device;
            iso::close(d.addr, d.attachment, dci, token);
        }
    }
}

fn blank(size: usize) -> ResultHC<Vec<u8>> {
    let mut image = Vec::new();
    image.try_reserve_exact(size).map_err(|_| "UVC: no memory")?;
    image.resize(size, 0);
    Ok(image)
}

/// Switch to the setting with enough bandwidth and collect its packets.
fn start(device: Device, config: &[u8], dci: usize, frames: uvc::Frames) -> ResultHC<(u64, u64)> {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    let Device { addr, attachment, mode, .. } = device;
    let setting = media::alternate(config, mode[1], mode[3], frames.transfer_size())
        .ok_or("UVC: no setting with enough bandwidth")?;
    let burst = setting.packets as u32 - 1;
    let live = Box::new(Live {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        attachment,
        dci,
        burst,
        latest: blank(frames.frame_size())?,
        frames,
        fresh: 0,
        failed: false,
        served: false,
    });
    let id = live.id;
    let mut ring = Ring::new()?;
    ring.video = Some(Packets::new(setting.bytes())?);
    let token = iso::activate(
        addr,
        true,
        PcmMode {
            interface: mode[1],
            alternate: setting.number,
            endpoint: mode[3],
            max_packet: setting.packet,
            set_rate: false,
            clock: None,
        },
        iso::Rhythm {
            interval: poll::interval(true, setting.interval).ok_or("UVC: interval")?,
            burst,
        },
        ring,
        Some(attachment),
    )?
    .token;
    let old = LIVE.lock().replace(live);
    drop(old);
    if scheduler::spawn_worker(collect, 60, "camera") == 0 {
        let live = LIVE.lock().take_if(|l| l.id == id);
        drop(live);
        iso::close(addr, attachment, dci, token);
        return Err("UVC: no worker");
    }
    Ok((id, token))
}
