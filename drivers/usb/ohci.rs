//! OpenHCI 1.0, PCI 0c:03:10. Polling, coherent 32-bit DMA.
//!
//! The first page contains the HCCA, control and bulk descriptors and a
//! permanent periodic list. Each interrupt pipe owns its own ED, TD and
//! receive buffer, so NAKs never stall the USB thread. Page two is a
//! bounce buffer. Two more pages hold asynchronous CDC receives. No caller's
//! address is retained by the controller.

mod bulk;

use super::roots::{self, Hosts, Sockets};
use super::*;
use crate::arch::x86::pit::{delay_ms, rdtsc, tsc_hz};
use crate::drivers::pci::{pci_config_read32, pci_config_write32};
use crate::memory::{address::PhysAddr, physical, physmap, virtual_mem};
use crate::sync::mutex::Mutex;
use core::ptr::{copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

const CONTROL: u32 = 4;
const COMMAND: u32 = 8;
const STATUS: u32 = 12;
const FRAME_INTERVAL: u32 = 0x34;
const ROOT_A: u32 = 0x48;
const PORT: u32 = 0x54;
const PERIODIC: u32 = 1 << 2;
const CONTROL_LIST: u32 = 1 << 4;
const BULK_LIST: u32 = 1 << 5;
const RUN: u32 = 2 << 6;
const SKIP: u32 = 1 << 14;

const CONTROL_ED: u32 = 256;
const BULK_ED: u32 = 272;
const TD: u32 = 288;
const SETUP: u32 = 352;
const PERIODIC_PIPES: usize = 16;
const PIPES: usize = PERIODIC_PIPES + 2;
const DMA_PAGES: usize = 4;
const FIRST_PIPE: u32 = 512;
const PIPE_SIZE: u32 = 128;
const DATA: u32 = 4096;

const OUT: u32 = 1 << 19;
const IN: u32 = 2 << 19;
const ROUND: u32 = 1 << 18;
const DATA0: u32 = 2 << 24;
const DATA1: u32 = 3 << 24;
const PENDING: u32 = 15 << 28;

type ResultHc<T> = Result<T, &'static str>;
static HOSTS: Hosts<Mutex<Host>> = Hosts::new();
struct Host {
    regs: u64,
    dma: u32,
    base: u64,
    ports: u8,
    pipes: [Option<(u8, u8)>; PIPES],
    running: bool,
}

fn ptr(addr: u64) -> *mut u8 {
    physmap::phys_to_virt_or_identity(PhysAddr::new(addr))
}

pub(super) fn wait(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let start = rdtsc();
    let cycles = tsc_hz().max(1_000_000_000) / 1000 * ms;
    while !done() {
        if rdtsc().wrapping_sub(start) >= cycles {
            return false;
        }
        core::hint::spin_loop();
    }
    true
}

impl Host {
    fn read(&self, reg: u32) -> u32 {
        unsafe { read_volatile((self.regs + reg as u64) as *const u32) }
    }
    fn write(&self, reg: u32, val: u32) {
        unsafe { write_volatile((self.regs + reg as u64) as *mut u32, val) }
    }
    fn mem(&self, offset: u32) -> *mut u8 {
        ptr((self.dma + offset) as u64)
    }
    fn get(&self, offset: u32) -> u32 {
        unsafe { read_volatile(self.mem(offset).cast()) }
    }
    fn put(&self, offset: u32, val: u32) {
        unsafe { write_volatile(self.mem(offset).cast(), val) }
    }

    fn start(&mut self) -> ResultHc<()> {
        if self.read(0) & 255 != 0x10 {
            return Err("unknown revision");
        }
        if self.read(CONTROL) & (1 << 8) != 0 {
            self.write(COMMAND, 1 << 3);
            if !wait(500, || self.read(CONTROL) & (1 << 8) == 0) {
                return Err("firmware ownership");
            }
        }
        self.write(0x14, 0xc000007f); // HcInterruptDisable
        self.write(CONTROL, 0);
        delay_ms(12);
        self.write(COMMAND, 1);
        if !wait(10, || self.read(COMMAND) & 1 == 0) {
            return Err("reset timeout");
        }
        self.ports = (self.read(ROOT_A) & 255) as u8;
        if !(1..=15).contains(&self.ports) {
            return Err("invalid port count");
        }
        let dma = physical::alloc_contiguous(DMA_PAGES)
            .ok_or("no DMA pages")?
            .as_u64();
        if dma > (1u64 << 32) - (DMA_PAGES * 4096) as u64 {
            for i in 0..DMA_PAGES {
                physical::free_frame(PhysAddr::new(dma + i as u64 * 4096));
            }
            return Err("DMA outside OHCI address range");
        }
        self.dma = dma as u32;
        unsafe {
            core::ptr::write_bytes(self.mem(0), 0, DMA_PAGES * 4096);
        }
        self.put(CONTROL_ED, SKIP);
        self.put(BULK_ED, SKIP);
        self.put(BULK_ED + 4, self.dma + bulk::FIRST);
        self.put(BULK_ED + 8, self.dma + bulk::FIRST);
        // Drain the two receive endpoints before servicing synchronous
        // bulk requests. Each receive has at most one TD per worker pass.
        // This keeps an outstanding IN ahead of a newly queued OUT even
        // on hosts with a single shared transaction buffer.
        let bulk_head = FIRST_PIPE + PERIODIC_PIPES as u32 * PIPE_SIZE;
        for i in 0..PIPES {
            let ed = FIRST_PIPE + i as u32 * PIPE_SIZE;
            self.put(ed, SKIP);
            if i + 1 == PIPES {
                self.put(ed + 12, self.dma + BULK_ED);
            } else if i + 1 != PERIODIC_PIPES {
                self.put(ed + 12, self.dma + ed + PIPE_SIZE);
            }
        }
        // Poll every eighth frame, close to the HID poll thread's 10 ms.
        for i in (0..32).step_by(8) {
            self.put(i * 4, self.dma + FIRST_PIPE);
        }
        fence(Ordering::Release);
        self.write(0x18, self.dma);
        self.write(0x20, self.dma + CONTROL_ED);
        self.write(0x28, self.dma + bulk_head);
        let fi = 11999;
        let fit = (!self.read(FRAME_INTERVAL)) & (1 << 31);
        self.write(FRAME_INTERVAL, fit | (((fi - 210) * 6 / 7) << 16) | fi);
        self.write(0x40, fi * 9 / 10);
        self.write(0x44, 0x628);
        self.write(STATUS, 0x4000007f);
        self.write(CONTROL, RUN | PERIODIC | CONTROL_LIST | BULK_LIST);
        let frame = self.read(0x3c);
        if !wait(20, || self.read(0x3c) != frame) {
            self.write(CONTROL, 0);
            return Err("frame counter stopped");
        }
        self.write(0x50, 1 << 16); // global power
        for p in 0..self.ports {
            self.write(PORT + 4 * p as u32, 1 << 8);
        }
        delay_ms(100 + 2 * (self.read(ROOT_A) >> 24));
        self.running = true;
        Ok(())
    }

    fn td(&self, offset: u32, flags: u32, buf: u32, len: u32, next: u32) {
        self.put(offset, PENDING | flags);
        self.put(offset + 4, if len == 0 { 0 } else { self.dma + buf });
        self.put(offset + 8, self.dma + next);
        self.put(
            offset + 12,
            if len == 0 {
                0
            } else {
                self.dma + buf + len - 1
            },
        );
    }

    fn queue(&self, ed: u32, flags: u32, head: u32, tail: u32) {
        self.put(ed, SKIP);
        self.put(ed + 4, self.dma + tail);
        self.put(ed + 8, self.dma + head);
        fence(Ordering::Release);
        self.put(ed, flags);
    }

    // ED.HeadP advances after the TD result is written. We do not follow
    // hardware's reverse done links, but acknowledge WDH to keep it flowing.
    fn ready(&self, ed: u32) -> bool {
        if self.read(STATUS) & 2 != 0 {
            self.write(STATUS, 2);
        }
        self.finished(ed)
    }

    fn finished(&self, ed: u32) -> bool {
        let head = self.get(ed + 8);
        head & 1 != 0 || head & !15 == self.get(ed + 4)
    }

    fn complete(&mut self, ed: u32, first: u32, last: u32) -> ResultHc<()> {
        self.write(COMMAND, if ed == CONTROL_ED { 2 } else { 4 });
        if !wait(500, || self.ready(ed)) {
            self.put(ed, SKIP);
            // Do not repurpose the DMA area while this ED can still be active.
            let frame = self.read(0x3c);
            if !wait(5, || self.read(0x3c) != frame) {
                self.write(CONTROL, 0);
                self.running = false;
            }
            return Err("OHCI timeout");
        }
        fence(Ordering::Acquire);
        if self.get(ed + 8) & 1 != 0 {
            return Err("OHCI endpoint halted");
        }
        for td in (first..=last).step_by(16) {
            if self.get(td) >> 28 != 0 {
                return Err("OHCI transfer error");
            }
        }
        Ok(())
    }

    fn count(&self, td: u32, buf: u32, len: usize) -> ResultHc<usize> {
        let cbp = self.get(td + 4);
        if cbp == 0 {
            return Ok(len);
        }
        let done = cbp.wrapping_sub(self.dma + buf) as usize;
        if done > len {
            return Err("OHCI buffer overrun");
        }
        Ok(done)
    }
}

fn endpoint(addr: u8, ep: u8, speed: UsbSpeed, mps: u16) -> ResultHc<u32> {
    if addr > 127
        || mps == 0
        || mps > 64
        || !matches!(speed, UsbSpeed::Full | UsbSpeed::Low)
        || (speed == UsbSpeed::Low && mps > 8)
    {
        return Err("invalid OHCI endpoint");
    }
    Ok(addr as u32
        | ((ep as u32 & 15) << 7)
        | (((speed == UsbSpeed::Low) as u32) << 13)
        | (mps as u32) << 16)
}

pub(super) fn control(
    addr: u8,
    speed: UsbSpeed,
    mps: u16,
    setup: &SetupPacket,
    input: bool,
    len: u16,
) -> ResultHc<Vec<u8>> {
    if len > 4096 || len != setup.w_length || (!input && len != 0) {
        return Err("unsupported control data");
    }
    control_data(addr, speed, mps, setup, &[])
}

pub(super) fn class_control_out(
    addr: u8,
    speed: UsbSpeed,
    mps: u16,
    setup: &SetupPacket,
    payload: &[u8],
) -> ResultHc<()> {
    if payload.len() != setup.w_length as usize
        || setup.bm_request_type & 128 != 0
        || payload.len() > 4096
    {
        return Err("invalid control OUT");
    }
    control_data(addr, speed, mps, setup, payload).map(|_| ())
}

fn control_data(
    addr: u8,
    speed: UsbSpeed,
    mps: u16,
    setup: &SetupPacket,
    payload: &[u8],
) -> ResultHc<Vec<u8>> {
    let len = setup.w_length;
    let flags = endpoint(addr, 0, speed, mps)?;
    let host = HOSTS.of(addr).ok_or("no OHCI")?;
    let mut h = host.lock();
    unsafe {
        write_volatile(h.mem(SETUP).cast(), *setup);
    }
    h.td(TD, DATA0, SETUP, 8, TD + 16);
    let status = if len > 0 {
        let dir = if payload.is_empty() {
            IN | ROUND
        } else {
            unsafe {
                copy_nonoverlapping(payload.as_ptr(), h.mem(DATA), payload.len());
            }
            OUT
        };
        h.td(TD + 16, dir | DATA1, DATA, len as u32, TD + 32);
        TD + 32
    } else {
        TD + 16
    };
    h.td(
        status,
        DATA1
            | if len > 0 && payload.is_empty() {
                OUT
            } else {
                IN
            },
        0,
        0,
        status + 16,
    );
    if !h.running {
        return Err("OHCI offline");
    }
    h.queue(CONTROL_ED, flags, TD, status + 16);
    h.complete(CONTROL_ED, TD, status)?;
    if len == 0 {
        return Ok(Vec::new());
    }
    let n = h.count(TD + 16, DATA, len as usize)?;
    if !payload.is_empty() {
        if n != payload.len() {
            return Err("short control OUT");
        }
        return Ok(Vec::new());
    }
    Ok(unsafe { core::slice::from_raw_parts(h.mem(DATA), n) }.to_vec())
}

pub(super) fn bulk(
    addr: u8,
    speed: UsbSpeed,
    ep: u8,
    mps: u16,
    toggle: &mut u8,
    phys: u64,
    len: usize,
) -> ResultHc<usize> {
    if len > 4096 || speed != UsbSpeed::Full || ep & 15 == 0 {
        return Err("invalid OHCI bulk transfer");
    }
    let flags = endpoint(addr, ep, speed, mps)?;
    let host = HOSTS.of(addr).ok_or("no OHCI")?;
    let mut h = host.lock();
    if !h.running {
        return Err("OHCI offline");
    }
    let tail = h.get(BULK_ED + 4);
    let (td, next) = bulk::pair(tail.wrapping_sub(h.dma)).ok_or("OHCI invalid bulk tail")?;
    let old = h.get(BULK_ED);
    let append = bulk::append(h.get(BULK_ED + 8), tail, old, flags);
    if !append {
        // Changing endpoint or clearing a halt requires ownership of the ED.
        h.put(BULK_ED, SKIP);
        let frame = h.read(0x3c);
        if !wait(5, || h.read(0x3c) != frame) {
            // Leave this ED skipped. A later call must wait for a frame again.
            return Err("OHCI bulk list stalled");
        }
    }
    let input = ep & 128 != 0;
    if !input && len != 0 {
        unsafe {
            copy_nonoverlapping(ptr(phys), h.mem(DATA), len);
        }
    }
    let direction = if input { IN | ROUND } else { OUT };
    h.td(
        td,
        direction | if *toggle == 0 { DATA0 } else { DATA1 },
        DATA,
        len as u32,
        next,
    );
    if append {
        // A late writeback of the empty ED must not erase a new HeadP.
        fence(Ordering::Release);
        h.put(BULK_ED + 4, h.dma + next);
    } else {
        h.queue(BULK_ED, flags, td, next);
    }
    h.complete(BULK_ED, td, td)?;
    let n = h.count(td, DATA, len)?;
    if input && n != 0 {
        unsafe {
            copy_nonoverlapping(h.mem(DATA), ptr(phys), n);
        }
    }
    *toggle = ((h.get(BULK_ED + 8) >> 1) & 1) as u8;
    Ok(n)
}

/// Check without consuming the TD or acknowledging a completion interrupt.
/// A busy controller is a reason to postpone optional control traffic.
pub(super) fn bulk_in_pending(addr: u8, ep: u8) -> bool {
    let Some(host) = HOSTS.of(addr) else { return false };
    let Some(h) = host.try_lock() else { return true };
    h.running && (PERIODIC_PIPES..PIPES).any(|i| {
        h.pipes[i] == Some((addr, ep)) && !h.finished(FIRST_PIPE + i as u32 * PIPE_SIZE)
    })
}

/// Keep NAKing bulk IN endpoints armed without busy-waiting under class locks.
pub(super) fn poll_in(
    addr: u8,
    speed: UsbSpeed,
    ep: u8,
    mps: u16,
    toggle: &mut u8,
    buf: &mut [u8],
    periodic: bool,
) -> ResultHc<usize> {
    let flags = endpoint(addr, ep, speed, mps)?;
    if buf.len() < mps as usize || ep & 15 == 0 || (!periodic && speed != UsbSpeed::Full) {
        return Err("invalid OHCI receive endpoint");
    }
    let len = if periodic {
        mps as usize
    } else {
        buf.len().min(4096)
    };
    let host = HOSTS.of(addr).ok_or("no OHCI")?;
    let Some(mut h) = host.try_lock() else {
        return Ok(0);
    };
    if !h.running {
        return Err("OHCI offline");
    }
    let key = Some((addr, ep));
    let range = if periodic {
        0..PERIODIC_PIPES
    } else {
        PERIODIC_PIPES..PIPES
    };
    let i = range
        .clone()
        .find(|&i| h.pipes[i] == key)
        .or_else(|| range.into_iter().find(|&i| h.pipes[i].is_none()))
        .ok_or("OHCI receive list full")?;
    let ed = FIRST_PIPE + i as u32 * PIPE_SIZE;
    let td = ed + 16;
    let data = if periodic {
        ed + 64
    } else {
        8192 + (i - PERIODIC_PIPES) as u32 * 4096
    };
    let mut n = 0;
    if h.pipes[i].is_some() {
        if !h.ready(ed) {
            return Ok(0);
        }
        fence(Ordering::Acquire);
        if h.get(td) >> 28 != 0 {
            h.pipes[i] = None;
            return Err("OHCI receive failed");
        }
        n = h.count(td, data, len)?;
        unsafe {
            copy_nonoverlapping(h.mem(data), buf.as_mut_ptr(), n);
        }
        *toggle = ((h.get(ed + 8) >> 1) & 1) as u8;
    }
    h.pipes[i] = key;
    h.td(
        td,
        IN | ROUND | if *toggle == 0 { DATA0 } else { DATA1 },
        data,
        len as u32,
        td + 16,
    );
    h.queue(ed, flags, td, td + 16);
    if !periodic {
        h.write(COMMAND, 4);
    }
    Ok(n)
}

pub(super) fn disconnect(addr: u8) {
    let Some(host) = HOSTS.of(addr) else { return };
    let mut h = host.lock();
    for i in 0..PIPES {
        if h.pipes[i].is_some_and(|(a, _)| a == addr) {
            h.put(FIRST_PIPE + i as u32 * PIPE_SIZE, SKIP);
            h.pipes[i] = None;
        }
    }
}

impl Sockets for Mutex<Host> {
    fn look(&self, port: u8) -> Option<(bool, bool)> {
        let h = self.lock();
        if !h.running {
            return None;
        }
        let reg = PORT + 4 * u32::from(port);
        let status = h.read(reg);
        h.write(reg, status & 0x1f0000);
        Some((status & 1 != 0, status & (1 << 16) != 0))
    }
    fn reset(&self, port: u8) -> Option<UsbSpeed> {
        let h = self.lock();
        let reg = PORT + 4 * u32::from(port);
        if h.read(reg) & 1 == 0 {
            return None;
        }
        h.write(reg, 1 << 4);
        if !wait(100, || h.read(reg) & (1 << 4) == 0) || h.read(reg) & 3 != 3 {
            return None;
        }
        h.write(reg, 1 << 20);
        Some(if h.read(reg) & (1 << 9) != 0 { UsbSpeed::Low } else { UsbSpeed::Full })
    }
    fn disable(&self, port: u8) {
        self.lock().write(PORT + 4 * u32::from(port), 1); // ClearPortEnable
    }
}

pub(super) fn poll_ports() {
    roots::poll(ControllerType::Ohci, &HOSTS);
}

pub(super) fn init_controller(pci: &PciDevice) -> bool {
    let bar = pci.bars[0];
    if bar & 1 != 0 || bar & !15 == 0 {
        return false;
    }
    let base = (bar & !15) as u64
        | if bar & 6 == 4 {
            (pci.bars[1] as u64) << 32
        } else {
            0
        };
    if HOSTS.any(|h| h.lock().base == base) {
        return true;
    }
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 4);
    pci_config_write32(pci.bus, pci.device, pci.function, 4, (cmd & 0xffff) | 6);
    let Some(mmio) = virtual_mem::map_mmio(PhysAddr::new(base & !4095), 1) else {
        return false;
    };
    let mut h = Host {
        regs: mmio.as_u64() + (base & 4095),
        dma: 0,
        base,
        ports: 0,
        pipes: [None; PIPES],
        running: false,
    };
    if let Err(e) = h.start() {
        crate::serial_println!("  OHCI: init failed: {}", e);
        return false;
    }
    let ports = h.ports;
    crate::serial_println!("  OHCI: running ({} ports)", ports);
    roots::add(ControllerType::Ohci, HOSTS.add(Mutex::new(h)), ports) && {
        poll_ports();
        true
    }
}
