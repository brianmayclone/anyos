//! EHCI (Enhanced Host Controller Interface) driver for USB 2.0.
//!
//! `queue.rs` holds the transfers for control and bulk, `interrupt.rs` those of
//! keyboards and mice. A slower device directly at a socket belongs to the
//! companion controller (UHCI or OHCI), one behind a fast hub to this driver.

mod handover;
mod interrupt;
mod memory;
mod queue;

use super::ohci::wait;
use super::roots::{self, Hosts, Sockets};
use super::*;
use crate::arch::x86::pit::{delay_ms, get_ticks};
use crate::drivers::pci::{pci_config_read32, pci_config_write32, PciDevice};
use crate::memory::address::PhysAddr;
use crate::memory::{physical, virtual_mem};
use crate::sync::mutex::Mutex;
use interrupt::Interrupts;
use memory::Memory;
use queue::{words, Queues, Speed, State};
use super::silence::{silence, Silence};

type ResultHc<T> = Result<T, &'static str>;

const EHCI_MMIO_PAGES: usize = 16; // 64 KiB

/// EHCI spec: N_PORTS is a 4-bit field → hardware maximum is 15 ports per controller.
const EHCI_MAX_PORTS: usize = 15;

// ── Capability Register Offsets ────────────────

const CAP_CAPLENGTH: u32 = 0x00; // 8-bit
const CAP_HCSPARAMS: u32 = 0x04; // 32-bit
const CAP_HCCPARAMS: u32 = 0x08; // 32-bit

// ── Operational Register Offsets (from op base) ──

const OP_USBCMD: u32 = 0x00;
const OP_USBSTS: u32 = 0x04;
const OP_USBINTR: u32 = 0x08;
const OP_FRINDEX: u32 = 0x0C;
const OP_SEGMENT: u32 = 0x10; // Upper half of all addresses
const OP_PERIODICLISTBASE: u32 = 0x14;
const OP_ASYNCLISTADDR: u32 = 0x18;
const OP_CONFIGFLAG: u32 = 0x40;
const OP_PORTSC_BASE: u32 = 0x44;

// USBCMD bits
const CMD_RUN: u32 = 1 << 0;
const CMD_HCRESET: u32 = 1 << 1;
const CMD_ASYNC_ENABLE: u32 = 1 << 5;
const CMD_PERIODIC_ENABLE: u32 = 1 << 4;
const CMD_ITC_8: u32 = 8 << 16; // Interrupt threshold = 8 microframes

// USBSTS bits
const STS_HALTED: u32 = 1 << 12;
const STS_ASYNC: u32 = 1 << 15; // The ring runs

// PORTSC bits
const PORTSC_CCS: u32 = 1 << 0; // Current Connect Status
const PORTSC_CSC: u32 = 1 << 1; // Connect Status Change
const PORTSC_PE: u32 = 1 << 2; // Port Enabled
const PORTSC_PEC: u32 = 1 << 3; // Port Enable Change
const PORTSC_PR: u32 = 1 << 8; // Port Reset
const PORTSC_PP: u32 = 1 << 12; // Port Power
const PORTSC_PO: u32 = 1 << 13; // Port Owner (1=companion)

// ── Controller State ───────────────────────────

struct EhciController {
    op_base: u64, // operational registers
    base: u64,    // physical address, to tell controllers apart
    bdf: [u8; 3],
    queues: Queues,
    interrupts: Interrupts,
    /// Setup packet at 0, data of control transfers from 64
    data: Memory,
    /// The ring did not stop, so the controller was switched off.
    broken: bool,
}

const CONTROL_DATA: u32 = 64;
const CONTROL_MAX: usize = 4096 - CONTROL_DATA as usize;

static HOSTS: Hosts<Mutex<EhciController>> = Hosts::new();

fn mmio_read32(base: u64, offset: u32) -> u32 {
    unsafe { core::ptr::read_volatile((base + offset as u64) as *const u32) }
}

fn mmio_write32(base: u64, offset: u32, val: u32) {
    unsafe { core::ptr::write_volatile((base + offset as u64) as *mut u32, val) }
}

/// Pages for the controller, which only uses addresses below 4 GiB here
fn pages(count: usize) -> Option<Memory> {
    let phys = physical::alloc_contiguous(count)?.as_u64();
    let Some(low) = u32::try_from(phys + count as u64 * 4096 - 1).ok().map(|_| phys as u32) else {
        for i in 0..count as u64 {
            physical::free_frame(PhysAddr::new(phys + i * 4096));
        }
        return None;
    };
    let at = crate::memory::physmap::phys_to_virt_or_identity(PhysAddr::new(phys));
    Some(unsafe { Memory::new(at, low) })
}

/// The way to an endpoint, as the controller wants it
fn way(address: u8, speed: UsbSpeed, endpoint: u8, max_packet: u16) -> ResultHc<[u32; 2]> {
    let route = roots::ROUTES.lock().of(address).ok_or("unknown USB address")?;
    let speed = match speed {
        UsbSpeed::Low => Speed::Low,
        UsbSpeed::Full => Speed::Full,
        _ => Speed::High,
    };
    if speed != Speed::High && route.hub == 0 {
        return Err("slow device without a fast hub");
    }
    // USB 2.0, 5.5.3: always 64 for control at high speed
    let max_packet = if speed == Speed::High && endpoint & 15 == 0 { 64 } else { max_packet & 0x7ff };
    if max_packet == 0 {
        return Err("invalid packet size");
    }
    Ok(words(address, endpoint, speed, max_packet, (route.hub, route.port)))
}

impl EhciController {
    /// Switch the ring for control and bulk on or off and wait until it is.
    fn ring(&mut self, on: bool) -> bool {
        let running = |base| mmio_read32(base, OP_USBSTS) & STS_ASYNC != 0;
        let command = mmio_read32(self.op_base, OP_USBCMD);
        let wanted = command & CMD_ASYNC_ENABLE != 0;
        // It must have reached the last state before it gets a new one.
        let mut fine = wait(50, || running(self.op_base) == wanted);
        if fine && wanted != on {
            mmio_write32(self.op_base, OP_USBCMD, command ^ CMD_ASYNC_ENABLE);
            fine = wait(50, || running(self.op_base) == on);
        }
        if !fine && !self.broken {
            self.broken = true;
            let how = self.silence();
            crate::serial_println!("  EHCI: the controller no longer answers, {:?}", how);
        }
        fine
    }

    /// The transfer goes back to its owner, so nothing may write there later.
    fn silence(&self) -> Silence {
        let op = self.op_base;
        silence(
            || {
                mmio_write32(op, OP_USBCMD, 0);
                wait(20, || mmio_read32(op, OP_USBSTS) & STS_HALTED != 0)
            },
            || {
                mmio_write32(op, OP_USBCMD, CMD_HCRESET);
                wait(250, || mmio_read32(op, OP_USBCMD) & CMD_HCRESET == 0)
            },
            || cut_off(self.bdf),
        )
    }

    fn slot(&mut self, words: [u32; 2]) -> ResultHc<usize> {
        if self.broken {
            return Err("EHCI offline");
        }
        if let Some(slot) = self.queues.find(words) {
            return Ok(slot);
        }
        if !self.ring(false) {
            return Err("EHCI offline");
        }
        let slot = self.queues.assign(words);
        if self.ring(true) { Ok(slot) } else { Err("EHCI offline") }
    }

    /// Wait for the end of the transfer. If it does not come, stop the ring
    /// and look once more, because it can have ended just then.
    fn finish(&mut self, ms: u64) -> State {
        let mut state = self.look(ms);
        // Once the first packet is there, the others may take their time.
        if state == State::Busy && self.queues.begun() {
            state = self.look(500);
        }
        if matches!(state, State::Done(..)) || !self.ring(false) {
            return state;
        }
        if state == State::Busy {
            state = self.queues.look();
        }
        if state == State::Busy && self.queues.begun() {
            state = State::Failed;
        }
        self.queues.give_up();
        self.ring(true);
        state
    }
    fn look(&mut self, ms: u64) -> State {
        let mut state = State::Busy;
        wait(ms, || {
            state = self.queues.look();
            state != State::Busy
        });
        state
    }

    fn control(&mut self, words: [u32; 2], setup: &SetupPacket, input: bool, length: u16, ms: u64) -> ResultHc<usize> {
        let slot = self.slot(words)?;
        let setup: [u8; 8] = unsafe { core::mem::transmute_copy(setup) };
        self.data.write(0, &setup);
        self.queues.control(slot, self.data.phys(0), self.data.phys(CONTROL_DATA), length, input);
        match self.finish(ms) {
            State::Done(n, _) => Ok(n),
            State::Stalled => Err("EHCI endpoint stalled"),
            state => {
                self.clear_translator(words);
                Err(if state == State::Busy { "EHCI transfer timeout" } else { "EHCI transfer error" })
            }
        }
    }

    /// The translator of a hub can still hold half of a transfer that was
    /// given up, and would refuse the next one (USB 2.0, 11.17.5 and 11.24.2.3).
    fn clear_translator(&mut self, failed: [u32; 2]) {
        let (hub, endpoint) = ((failed[1] >> 16 & 127) as u8, failed[0] >> 8 & 15);
        if hub == 0 {
            return;
        }
        let kind = if endpoint == 0 { 0 } else { 2 << 11 };
        // Both directions for bulk, one of them is not in use.
        for input in 0..=u32::from(endpoint != 0) {
            let setup = SetupPacket {
                bm_request_type: 0x23,
                b_request: 8, // CLEAR_TT_BUFFER
                w_value: (endpoint | (failed[0] & 127) << 4 | kind | input << 15) as u16,
                w_index: 1, // hubs use one translator for all ports unless told otherwise
                w_length: 0,
            };
            let _ = self.control(words(hub, 0, Speed::High, 64, (0, 0)), &setup, false, 0, 100);
        }
    }
}

/// Bulk transfer. `endpoint` has bit 7 set for data from the device, `toggle`
/// is kept by the caller. Returns the number of bytes, also of a short answer.
pub fn bulk_transfer(
    address: u8,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> ResultHc<usize> {
    bulk(address, speed, endpoint, max_packet, toggle, data_phys, len, 5000)
}

/// Ask a bulk endpoint that has nothing to say most of the time. Zero bytes
/// after a millisecond without an answer.
pub(super) fn poll_bulk(
    address: u8,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> ResultHc<usize> {
    match bulk(address, speed, endpoint, max_packet, toggle, data_phys, len, 1) {
        Err(NOTHING) => Ok(0),
        other => other,
    }
}
const NOTHING: &str = "EHCI bulk transfer timeout";

fn bulk(
    address: u8,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
    ms: u64,
) -> ResultHc<usize> {
    if len == 0 {
        return Ok(0);
    }
    if endpoint & 15 == 0 || data_phys + len as u64 > 1 << 32 {
        return Err("invalid EHCI bulk transfer");
    }
    let words = way(address, speed, endpoint, max_packet)?;
    let host = HOSTS.of(address).ok_or("EHCI not initialized")?;
    let mut h = host.lock();
    let slot = h.slot(words)?;
    if !h.queues.bulk(slot, data_phys as u32, len, endpoint & 0x80 != 0, max_packet & 0x7ff, *toggle) {
        return Err("EHCI bulk transfer too long");
    }
    match h.finish(ms) {
        State::Done(n, next) => {
            *toggle = next;
            Ok(n)
        }
        State::Stalled => Err("EHCI endpoint stalled"),
        State::Busy => {
            h.clear_translator(words);
            Err(NOTHING)
        }
        State::Failed => {
            h.clear_translator(words);
            Err("EHCI bulk transfer error")
        }
    }
}

/// One look at an interrupt endpoint, never waits. Zero bytes if the device
/// has nothing new.
pub(super) fn poll_in(
    address: u8,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    out: &mut [u8],
) -> ResultHc<usize> {
    let words = way(address, speed, endpoint, max_packet)?;
    let host = HOSTS.of(address).ok_or("EHCI not initialized")?;
    let Some(mut h) = host.try_lock() else { return Ok(0) };
    if h.broken {
        return Err("EHCI offline");
    }
    h.interrupts.poll(get_ticks(), words, max_packet & 0x7ff, toggle, out)
}

// ── Port Reset + Scan ──────────────────────────

fn reset_port(op_base: u64, port_idx: u8) -> Option<UsbSpeed> {
    let port_offset = OP_PORTSC_BASE + (port_idx as u32) * 4;

    // Check connection
    let portsc = mmio_read32(op_base, port_offset);
    if portsc & PORTSC_CCS == 0 {
        return None;
    }

    // Clear status change bits
    mmio_write32(op_base, port_offset, portsc | PORTSC_CSC | PORTSC_PEC);

    // Port reset: set PR, wait, clear PR
    let portsc = mmio_read32(op_base, port_offset);
    mmio_write32(op_base, port_offset, (portsc | PORTSC_PR) & !PORTSC_PE);
    delay_ms(50);

    let portsc = mmio_read32(op_base, port_offset);
    mmio_write32(op_base, port_offset, portsc & !PORTSC_PR);
    delay_ms(10);

    // Check if port enabled (high-speed handshake succeeded)
    let portsc = mmio_read32(op_base, port_offset);
    // The reset itself can look like a change.
    mmio_write32(op_base, port_offset, portsc | PORTSC_CSC | PORTSC_PEC);
    if portsc & PORTSC_PE != 0 {
        // High-speed device
        Some(UsbSpeed::High)
    } else {
        // Not high-speed — release to companion controller
        let portsc = mmio_read32(op_base, port_offset);
        mmio_write32(op_base, port_offset, portsc | PORTSC_PO);
        crate::serial_verbose_println!(
            "  EHCI: port {} — not high-speed, released to companion",
            port_idx + 1
        );
        None
    }
}

impl Sockets for Mutex<EhciController> {
    fn look(&self, port: u8) -> Option<(bool, bool)> {
        let (op_base, broken) = {
            let h = self.lock();
            (h.op_base, h.broken)
        };
        if broken {
            // Its devices are gone.
            return Some((false, false));
        }
        let offset = OP_PORTSC_BASE + u32::from(port) * 4;
        let status = mmio_read32(op_base, offset);
        if status & (PORTSC_CSC | PORTSC_PEC) != 0 {
            mmio_write32(op_base, offset, status);
        }
        // The companion has it until the device is unplugged.
        let ours = status & PORTSC_PO == 0;
        Some((ours && status & PORTSC_CCS != 0, status & PORTSC_CSC != 0))
    }
    fn reset(&self, port: u8) -> Option<UsbSpeed> {
        let op_base = self.lock().op_base;
        reset_port(op_base, port)
    }
    fn disable(&self, port: u8) {
        let (op_base, offset) = (self.lock().op_base, OP_PORTSC_BASE + u32::from(port) * 4);
        let status = mmio_read32(op_base, offset);
        mmio_write32(op_base, offset, status & !(PORTSC_PE | PORTSC_CSC | PORTSC_PEC));
    }
}

// ── Controller Init ────────────────────────────

pub fn init_controller(pci: &PciDevice) -> bool {
    let bar0 = pci.bars[0];
    if bar0 == 0 {
        crate::serial_verbose_println!("  EHCI: BAR0 is zero, cannot initialize");
        return false;
    }
    let base = (bar0 & !0xf) as u64
        | if bar0 & 6 == 4 {
            (pci.bars[1] as u64) << 32
        } else {
            0
        };
    if HOSTS.any(|h| h.lock().base == base) {
        return true;
    }
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x06);
    let Some(mmio) = virtual_mem::map_mmio(PhysAddr::new(base & !4095), EHCI_MMIO_PAGES) else {
        return false;
    };
    let mmio_base = mmio.as_u64() + (base & 4095);
    let caplength = (mmio_read32(mmio_base, CAP_CAPLENGTH) & 0xff) as u64;
    let op_base = mmio_base + caplength;

    // Read structural parameters
    let hcsparams = mmio_read32(mmio_base, CAP_HCSPARAMS);
    let n_ports = ((hcsparams & 0x0F) as u8).min(EHCI_MAX_PORTS as u8);

    crate::serial_verbose_println!("  EHCI: CAPLENGTH={}, {} port(s)", caplength, n_ports);

    let hccparams = mmio_read32(mmio_base, CAP_HCCPARAMS);
    let given = handover::take_over(
        (hccparams >> 8) as u8,
        |at| pci_config_read32(pci.bus, pci.device, pci.function, at),
        |at, value| pci_config_write32(pci.bus, pci.device, pci.function, at, value),
        || delay_ms(10),
    );
    if !given {
        crate::serial_println!("  EHCI: the firmware did not let go, going on without it");
    }

    // Stop controller
    let usbcmd = mmio_read32(op_base, OP_USBCMD);
    mmio_write32(op_base, OP_USBCMD, usbcmd & !CMD_RUN);

    // Wait for halt
    for _ in 0..100 {
        if mmio_read32(op_base, OP_USBSTS) & STS_HALTED != 0 {
            break;
        }
        delay_ms(1);
    }

    // HC reset
    mmio_write32(op_base, OP_USBCMD, CMD_HCRESET);
    for _ in 0..100 {
        if mmio_read32(op_base, OP_USBCMD) & CMD_HCRESET == 0 {
            break;
        }
        delay_ms(1);
    }

    // Clear status
    mmio_write32(op_base, OP_USBSTS, 0x3F);

    let (Some(ring), Some(list), Some(data)) = (pages(1), pages(interrupt::PAGES), pages(1)) else {
        crate::serial_println!("  EHCI: no memory below 4 GiB");
        return false;
    };
    let (queues, interrupts) = (Queues::new(ring), Interrupts::new(list));
    if hccparams & 1 != 0 {
        mmio_write32(op_base, OP_SEGMENT, 0);
    }
    mmio_write32(op_base, OP_PERIODICLISTBASE, interrupts.frame_list());
    mmio_write32(op_base, OP_ASYNCLISTADDR, queues.start());

    // Set frame index to 0
    mmio_write32(op_base, OP_FRINDEX, 0);

    // Disable interrupts (we poll)
    mmio_write32(op_base, OP_USBINTR, 0);

    // Set CONFIGFLAG = 1 (route all ports to EHCI)
    mmio_write32(op_base, OP_CONFIGFLAG, 1);

    // Start with both lists
    mmio_write32(op_base, OP_USBCMD, CMD_RUN | CMD_ASYNC_ENABLE | CMD_PERIODIC_ENABLE | CMD_ITC_8);

    // Wait for controller to start
    delay_ms(10);

    let sts = mmio_read32(op_base, OP_USBSTS);
    if sts & STS_HALTED != 0 {
        crate::serial_verbose_println!("  EHCI: controller failed to start (STS={:#010x})", sts);
        return false;
    }

    // Some controllers switch the power of each socket (HCSPARAMS, PPC).
    if hcsparams & (1 << 4) != 0 {
        for port in 0..u32::from(n_ports) {
            let offset = OP_PORTSC_BASE + port * 4;
            let status = mmio_read32(op_base, offset) & !(PORTSC_CSC | PORTSC_PEC);
            mmio_write32(op_base, offset, status | PORTSC_PP);
        }
    }

    // Allow ports to settle after CONFIGFLAG
    delay_ms(100);

    crate::serial_verbose_println!("  EHCI: controller running");

    let ctrl = EhciController {
        op_base,
        base,
        bdf: [pci.bus, pci.device, pci.function],
        queues,
        interrupts,
        data,
        broken: false,
    };

    // Class probes issue control and bulk requests. Publish the controller
    // before probing and use the same path for cold-plug and hot-plug.
    roots::add(ControllerType::Ehci, HOSTS.add(Mutex::new(ctrl)), n_ports) && {
        poll_ports();
        true
    }
}

pub fn poll_ports() {
    roots::poll(ControllerType::Ehci, &HOSTS);
}

/// Control transfer. Returns the data of the device.
pub fn hid_control_transfer(
    address: u8,
    speed: UsbSpeed,
    max_packet: u16,
    setup: &SetupPacket,
    data_in: bool,
    data_len: u16,
) -> ResultHc<Vec<u8>> {
    if usize::from(data_len) > CONTROL_MAX || (!data_in && data_len != 0) {
        return Err("unsupported control data");
    }
    let words = way(address, speed, 0, max_packet)?;
    let host = HOSTS.of(address).ok_or("EHCI not initialized")?;
    let mut h = host.lock();
    let count = h.control(words, setup, data_in, data_len, 500)?;
    let mut data = alloc::vec![0; count];
    h.data.read(CONTROL_DATA, &mut data);
    Ok(data)
}

pub(super) fn class_control_out(
    address: u8,
    speed: UsbSpeed,
    max_packet: u16,
    setup: &SetupPacket,
    payload: &[u8],
) -> ResultHc<()> {
    if payload.len() != usize::from(setup.w_length) || setup.bm_request_type & 0x80 != 0 || payload.len() > CONTROL_MAX {
        return Err("invalid control OUT");
    }
    let words = way(address, speed, 0, max_packet)?;
    let host = HOSTS.of(address).ok_or("EHCI not initialized")?;
    let mut h = host.lock();
    h.data.write(CONTROL_DATA, payload);
    let count = h.control(words, setup, false, setup.w_length, 500)?;
    if count == payload.len() { Ok(()) } else { Err("short control OUT") }
}
