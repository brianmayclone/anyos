//! Polled xHCI root-port driver for control, bulk, interrupt IN and isochronous OUT.
//!
//! The registry serializes commands and synchronous transfers across controllers.
//! Each slot and endpoint keeps its own DMA context and producer cycle across
//! requests. Slot IDs are assigned by hardware, USB addresses by the USB core.
//! Class probes and removals run outside the controller lock. UAS uses one
//! stream. Supports routed USB 2 and SuperSpeed devices behind external hubs.

#[cfg(target_arch = "aarch64")]
mod arm;
#[cfg(target_arch = "aarch64")]
use arm::delay_ms;
#[cfg(target_arch = "aarch64")]
use crate::arch::hal::timer_current_ticks as get_ticks;
#[cfg(target_arch = "x86_64")]
pub(super) mod synaptics_probe;
#[cfg(target_arch = "x86_64")]
pub(crate) mod camera;
#[cfg(target_arch = "x86_64")]
pub(super) mod iso;
#[cfg(target_arch = "x86_64")]
pub(crate) mod lent;
#[cfg(target_arch = "x86_64")]
pub(crate) mod microphone;
mod poll;
mod legacy;
mod link;
#[cfg(target_arch = "x86_64")]
mod switch;
#[cfg(target_arch = "x86_64")]
pub(super) mod renew;
mod topology;
use topology::{Path, RootPort};
use poll::Receive;

use super::*;
#[cfg(target_arch = "x86_64")]
use crate::arch::x86::pit::{delay_ms, get_ticks};
#[cfg(target_arch = "x86_64")]
use crate::drivers::pci::{pci_config_read32, pci_config_write32, PciDevice};
#[cfg(target_arch = "aarch64")]
use crate::drivers::pci::PciDevice;
use crate::memory::address::PhysAddr;
use crate::memory::physmap;
#[cfg(target_arch = "x86_64")]
use crate::memory::{physical, virtual_mem};
#[cfg(target_arch = "aarch64")]
use crate::memory::physical;
use core::sync::atomic::{fence, Ordering};

// ── MMIO virtual address ──────────────────────────────────────────────────────

const XHCI_MMIO_PAGES: usize = 16; // 64 KiB
const MMIO_BYTES: u64 = XHCI_MMIO_PAGES as u64 * 4096;

// ── Capability register offsets (from MMIO base) ─────────────────────────────

const CAP_CAPLENGTH: u32 = 0x00; // u8  — length of capability registers
const CAP_HCSPARAMS1: u32 = 0x04; // u32 — MaxSlots, MaxIntrs, MaxPorts
const CAP_HCSPARAMS2: u32 = 0x08; // u32 — Scratchpad buffer count in bits [25:21] and [31:27]
const CAP_HCCPARAMS1: u32 = 0x10; // u32 — Context Size (CSZ), 64-bit addressing
const CAP_DBOFF: u32 = 0x14; // u32 — Doorbell array offset
const CAP_RTSOFF: u32 = 0x18; // u32 — Runtime register space offset

// ── Operational register offsets (from op_base = MMIO + CAPLENGTH) ────────────

const OP_USBCMD: u32 = 0x00;
const OP_USBSTS: u32 = 0x04;
const OP_PAGESIZE: u32 = 0x08;
const OP_DNCTRL: u32 = 0x14;
const OP_CRCR: u32 = 0x18; // u64
const OP_DCBAAP: u32 = 0x30; // u64
const OP_CONFIG: u32 = 0x38;
const OP_PORTSC_BASE: u32 = 0x400; // PORTSC[0] starts here; each port = 16 bytes

// USBCMD bits
const CMD_RUN: u32 = 1 << 0;
const CMD_HCRST: u32 = 1 << 1;

// USBSTS bits
const STS_HCH: u32 = 1 << 0; // Host Controller Halted
const STS_CNR: u32 = 1 << 11; // Controller Not Ready

// PORTSC bits (offset per port = OP_PORTSC_BASE + port_idx * 0x10)
const PORTSC_CCS: u32 = 1 << 0; // Current Connect Status
const PORTSC_PED: u32 = 1 << 1; // Port Enabled/Disabled
const PORTSC_PR: u32 = 1 << 4; // Port Reset
const PORTSC_PP: u32 = 1 << 9; // Port Power
const PORTSC_CSC: u32 = 1 << 17; // Connect Status Change  (W1C)
const PORTSC_PRC: u32 = 1 << 21; // Port Reset Change      (W1C)
const PORTSC_WRC: u32 = 1 << 19; // Warm Port Reset Change (W1C)
const PORTSC_PEC: u32 = 1 << 18; // Port Enable/Disable Change (W1C)
const PORTSC_SPEED_MASK: u32 = 0xF << 10; // Port Speed field
const PORTSC_SPEED_SHIFT: u32 = 10;
// PSI values (Protocol Speed ID) — stored in PORTSC[13:10]
const PSI_FULL: u32 = 1; // Full-Speed  (USB 1.x)
const PSI_LOW: u32 = 2; // Low-Speed   (USB 1.x)
const PSI_HIGH: u32 = 3; // High-Speed  (USB 2.0)
const PSI_SUPER: u32 = 4; // SuperSpeed  (USB 3.x)

// ── Runtime register offsets (from rt_base = MMIO + RTSOFF) ──────────────────

const RT_IMAN0: u32 = 0x20; // Interrupter 0 management
const RT_ERSTSZ0: u32 = 0x28; // Event Ring Segment Table Size
const RT_ERSTBA0: u32 = 0x30; // u64 — Event Ring Segment Table Base Address
const RT_ERDP0: u32 = 0x38; // u64 — Event Ring Dequeue Pointer

// ── Doorbell register array (from db_base = MMIO + DBOFF) ────────────────────
// DB[0]    = Host Controller (command ring doorbell)
// DB[slot] = Device Slot doorbell (bits[7:0] = endpoint, bits[31:16] = stream ID)

// ── TRB types ─────────────────────────────────────────────────────────────────

const TRB_NORMAL: u32 = 1;
const TRB_SETUP_STAGE: u32 = 2;
const TRB_DATA_STAGE: u32 = 3;
const TRB_STATUS_STAGE: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_DISABLE_SLOT: u32 = 10;
const TRB_ADDRESS_DEVICE: u32 = 11;
/// Of Address Device: block the SET_ADDRESS request
const TRB_BSR: u32 = 1 << 9;
const TRB_CONFIG_ENDPOINT: u32 = 12;
const TRB_EVALUATE_CONTEXT: u32 = 13;
const TRB_RESET_ENDPOINT: u32 = 14;
const TRB_SET_DEQUEUE: u32 = 16;

// Event TRB types
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;

// TRB flags
const TRB_C: u32 = 1 << 0; // Cycle bit
const TRB_ISP: u32 = 1 << 2; // Interrupt on Short Packet
const TRB_CH: u32 = 1 << 4; // Chain bit (linked TRBs)
const TRB_IOC: u32 = 1 << 5; // Interrupt On Completion
const TRB_IDT: u32 = 1 << 6; // Immediate Data (setup stage)

// Data Stage direction
const TRB_DIR_IN: u32 = 1 << 16;

// Completion codes (in event TRB status[31:24])
const CC_SUCCESS: u8 = 1;
const CC_BABBLE: u8 = 3;
const CC_TRANSACTION_ERROR: u8 = 4;
const CC_STALL: u8 = 6;
const CC_SHORT_PACKET: u8 = 13;

// ── Context sizes ─────────────────────────────────────────────────────────────

/// xHCI contexts are either 32 or 64 bytes wide, depending on CSZ in HCCPARAMS1.
const CTX_SIZE_NORMAL: usize = 32;
const CTX_SIZE_LARGE: usize = 64;

/// Number of TRBs per ring (must fit in one 4 KiB page: 256 × 16 = 4096).
const RING_SIZE: usize = 256;

// ── DMA structures ────────────────────────────────────────────────────────────

/// A single Transfer Request Block (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Trb {
    param: u64,
    status: u32,
    ctrl: u32,
}

// Hardware slot IDs and route strings are local to a controller. Class
// drivers use a single address namespace across all xHCI buses.
struct Controllers {
    hosts: Vec<XhciController>,
    // A transfer timeout can disable a slot before class teardown.
    // Keep its address reserved until the matching port is detached.
    ports: [u8; 128],
}
static XHCI_CTRL: crate::sync::spinlock::Spinlock<Controllers> =
    crate::sync::spinlock::Spinlock::new(Controllers { hosts: Vec::new(), ports: [0; 128] });

impl Controllers {
    fn owner(&self, addr: u8) -> Option<&XhciController> {
        self.hosts.iter().find(|c| c.slot(addr).is_ok())
    }

    fn owner_mut(&mut self, addr: u8) -> Option<&mut XhciController> {
        self.hosts.iter_mut().find(|c| c.slot(addr).is_ok())
    }

    fn new_address(&self) -> ResultHC<u8> {
        let preferred = next_address();
        (preferred..=127).chain(1..preferred)
            .find(|&a| self.ports[a as usize] == 0)
            .ok_or("xHCI: USB address exhausted")
    }

    /// For a slot that is given up at once
    fn spare_address(&self) -> ResultHC<u8> {
        (1..=127).rev().find(|&a| self.ports[a as usize] == 0).ok_or("xHCI: USB address exhausted")
    }

    fn stream_owner(&mut self, attachment: u64) -> Option<&mut XhciController> {
        self.hosts.iter_mut().find(|c| !c.halted && c.slots.iter()
            .any(|s| s.addr != 0 && s.attachment == attachment))
    }
}

// ── MMIO helpers ─────────────────────────────────────────────────────────────

#[inline]
fn rd32(base: u64, off: u32) -> u32 {
    unsafe { crate::arch::hal::device::read_register((base + off as u64) as *const u32) }
}

#[inline]
fn wr32(base: u64, off: u32, v: u32) {
    crate::arch::hal::device::before_mmio();
    unsafe { crate::arch::hal::device::write_register((base + off as u64) as *mut u32, v) }
}

#[inline]
fn wr64(base: u64, off: u32, v: u64) {
    crate::arch::hal::device::before_mmio();
    unsafe { crate::arch::hal::device::write_register((base + off as u64) as *mut u64, v) }
}

#[inline]
fn portsc_off(port_idx: u8) -> u32 {
    OP_PORTSC_BASE + (port_idx as u32) * 0x10
}

type ResultHC<T> = Result<T, &'static str>;

/// The controller answered and changed nothing.
const COMMAND_REFUSED: &str = "xHCI: command failed";
const NO_ANSWER: &str = "xHCI: device does not answer";
/// Time for a device to take its new address. USB 2.0 section 9.2.6.3 grants
/// 2 ms, many need more.
const ADDRESS_MS: u32 = 10;
/// Time for a device after a reset of its port. USB 2.0 section 7.1.7.5 grants
/// 10 ms, Linux waits this long.
pub(super) const RECOVERY_MS: u32 = 50;

/// Why a device in a port does not work
#[derive(Clone, Copy)]
struct Trouble {
    reason: &'static str,
    /// What it was asked
    step: &'static str,
    /// Its answer to the first question at address zero
    hello: &'static str,
    /// The port at that moment
    status: u32,
}

/// Controller-owned memory. CPU accesses go through the higher-half direct
/// map, including when a user process issues a filesystem call.
struct Page(u64);

impl Page {
    fn new() -> ResultHC<Self> {
        let p = Self(
            physical::alloc_frame_low()
                .ok_or("no xHCI DMA frame")?
                .as_u64(),
        );
        p.clear();
        Ok(p)
    }

    fn ptr(&self) -> *mut u8 {
        physmap::phys_to_virt_or_identity(PhysAddr::new(self.0))
    }

    fn clear(&self) {
        unsafe {
            self.ptr().write_bytes(0, 4096);
        }
    }

    fn put32(&self, offset: usize, value: u32) {
        debug_assert!(offset <= 4092 && offset % 4 == 0);
        unsafe {
            (self.ptr().add(offset) as *mut u32).write_volatile(value);
        }
    }

    fn put64(&self, offset: usize, value: u64) {
        debug_assert!(offset <= 4088 && offset % 8 == 0);
        unsafe {
            (self.ptr().add(offset) as *mut u64).write_volatile(value);
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        physical::free_frame(PhysAddr::new(self.0));
    }
}

struct Ring {
    page: Page,
    enqueue: usize,
    cycle: u32,
    rx_page: Option<Page>,
    stream_contexts: Option<Page>,
    receive: Receive,
    #[cfg(target_arch = "x86_64")]
    playback: Option<alloc::boxed::Box<iso::Playback>>,
    #[cfg(target_arch = "x86_64")]
    capture: Option<alloc::boxed::Box<microphone::Input>>,
    #[cfg(target_arch = "x86_64")]
    video: Option<alloc::boxed::Box<camera::Packets>>,
    #[cfg(target_arch = "x86_64")]
    lent: Option<alloc::boxed::Box<lent::Flow>>,
}

impl Ring {
    fn new() -> ResultHC<Self> {
        Ok(Self {
            page: Page::new()?,
            enqueue: 0,
            cycle: 1,
            rx_page: None,
            stream_contexts: None,
            receive: Receive::Idle,
            #[cfg(target_arch = "x86_64")]
            playback: None,
            #[cfg(target_arch = "x86_64")]
            capture: None,
            #[cfg(target_arch = "x86_64")]
            video: None,
            #[cfg(target_arch = "x86_64")]
            lent: None,
        })
    }

    fn next_ptr(&self) -> u64 {
        self.page.0 + self.enqueue as u64 * 16
    }

    /// Keep the first TRB unavailable to hardware until the entire TD is
    /// ready. The last entry links back and toggles the producer cycle.
    fn submit(&mut self, requests: &[Trb]) -> u64 {
        debug_assert!(!requests.is_empty() && requests.len() < RING_SIZE);
        let first = self.enqueue * 16;
        let commit = requests[0].ctrl | self.cycle;
        for (i, t) in requests.iter().enumerate() {
            let at = self.enqueue * 16;
            self.page.put64(at, t.param);
            self.page.put32(at + 8, t.status);
            if i != 0 {
                self.page.put32(at + 12, t.ctrl | self.cycle);
            }
            self.enqueue += 1;
            if self.enqueue == RING_SIZE - 1 {
                let link = self.enqueue * 16;
                self.page.put64(link, self.page.0);
                self.page.put32(
                    link + 12,
                    (TRB_LINK << 10) | (1 << 1) | self.cycle | (t.ctrl & TRB_CH),
                );
                self.enqueue = 0;
                self.cycle ^= TRB_C;
            }
        }
        fence(Ordering::Release);
        crate::arch::hal::device::before_mmio();
        self.page.put32(first + 12, commit);
        self.page.0 + first as u64
    }
}

// Hardware slot IDs, USB addresses and Vec indices may all be reused.
// A one-time camera grant must outlive none of these attachments.
static NEXT_ATTACHMENT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

struct Slot {
    attachment: u64,
    id: u8,
    addr: u8,
    path: Path,
    port: u8,
    psi: u32,
    hub_ports: u8,
    think: u8,
    /// Of the control endpoint
    packet: u16,
    context: Page,
    endpoints: [Option<Ring>; 32],
}

struct XhciController {
    port_base: u8,
    base: u64,
    bar: u64,
    bdf: [u8; 3],
    op_base: u64,
    rt_base: u64,
    db_base: u64,
    n_ports: u8,
    ctx_size: usize,
    cmd: Ring,
    event: Page,
    evt_dequeue: usize,
    evt_cycle: u32,
    dcbaa: Page,
    erst: Page,
    _scratchpads: Vec<Page>,
    input: Page,
    data: Page,
    slots: Vec<Slot>,
    ports: [RootPort; 32],
    /// Warm resets of a stuck port since a device last worked there
    revived: [u8; 32],
    /// Why the last attempt on a port failed
    trouble: [Option<Trouble>; 32],
    step: &'static str,
    hello: &'static str,
    /// Bit n: port n is the USB 3 half of a connector
    super_speed: u32,
    halted: bool,
    asleep: bool,
    streams: bool,
}

impl XhciController {
    fn new(
        op_base: u64,
        rt_base: u64,
        db_base: u64,
        n_ports: u8,
        ctx_size: usize,
        scratchpads: u32,
        streams: bool,
    ) -> ResultHC<Self> {
        let dcbaa = Page::new()?;
        let mut pages = Vec::new();
        if scratchpads > 0 {
            if scratchpads > 512 {
                return Err("scratchpad count exceeds one pointer page");
            }
            let table = Page::new()?;
            for i in 0..scratchpads {
                let p = Page::new()?;
                table.put64(i as usize * 8, p.0);
                pages.push(p);
            }
            dcbaa.put64(0, table.0);
            pages.push(table);
        }
        let event = Page::new()?;
        let erst = Page::new()?;
        erst.put64(0, event.0);
        erst.put32(8, RING_SIZE as u32);
        Ok(Self {
            op_base,
            rt_base,
            db_base,
            port_base: 0,
            base: 0,
            bar: 0,
            bdf: [0; 3],
            n_ports: n_ports.min(32),
            ctx_size,
            cmd: Ring::new()?,
            event,
            evt_dequeue: 0,
            evt_cycle: 1,
            dcbaa,
            erst,
            _scratchpads: pages,
            input: Page::new()?,
            data: Page::new()?,
            slots: Vec::new(),
            ports: [RootPort::Empty; 32],
            revived: [0; 32],
            trouble: [None; 32],
            step: "",
            hello: "",
            super_speed: 0,
            halted: false,
            asleep: false,
            streams,
        })
    }

    fn slot(&self, addr: u8) -> ResultHC<usize> {
        self.slots
            .iter()
            .position(|s| s.addr == addr && addr != 0)
            .ok_or("xHCI: device disconnected")
    }

    fn doorbell(&self, id: u8, dci: u32) {
        fence(Ordering::Release);
        wr32(self.db_base, 4 * id as u32, dci);
    }

    fn next_event(&mut self) -> Option<Trb> {
        let p = unsafe { (self.event.ptr() as *const Trb).add(self.evt_dequeue) };
        let ctrl = unsafe { core::ptr::addr_of!((*p).ctrl).read_volatile() };
        if ctrl & TRB_C != self.evt_cycle {
            return None;
        }
        crate::arch::hal::device::after_read();
        fence(Ordering::Acquire);
        let event = unsafe { p.read_volatile() };
        self.evt_dequeue += 1;
        if self.evt_dequeue == RING_SIZE {
            self.evt_dequeue = 0;
            self.evt_cycle ^= TRB_C;
        }
        wr64(
            self.rt_base,
            RT_ERDP0,
            (self.event.0 + self.evt_dequeue as u64 * 16) | 8,
        );
        // This is the single event consumer, including during synchronous
        // bulk/control waits and port polling. Match all three identifiers.
        if (event.ctrl >> 10) & 63 == TRB_TRANSFER_EVENT {
            let id = (event.ctrl >> 24) as u8;
            let dci = ((event.ctrl >> 16) & 31) as usize;
            if let Some(ep) = self
                .slots
                .iter_mut()
                .find(|s| s.id == id)
                .and_then(|slot| slot.endpoints[dci].as_mut())
            {
                #[cfg(target_arch = "x86_64")]
                if let Some(playback) = &mut ep.playback {
                    playback.complete(event.param, (event.status >> 24) as u8);
                }
                #[cfg(target_arch = "x86_64")]
                if let Some(capture) = &mut ep.capture {
                    capture.complete(event.param, event.status);
                }
                #[cfg(target_arch = "x86_64")]
                if let Some(video) = &mut ep.video {
                    video.complete(event.param, event.status);
                }
                #[cfg(target_arch = "x86_64")]
                if let Some(flow) = &mut ep.lent {
                    flow.complete(event.param, event.status);
                }
                ep.receive.complete(
                    event.param,
                    (event.status & 0x00ff_ffff) as usize,
                    matches!((event.status >> 24) as u8, CC_SUCCESS | CC_SHORT_PACKET),
                );
            }
        }
        Some(event)
    }

    /// PORTSC retains connection changes independently of its event.
    /// Before TSC calibration interrupts may be masked, so retain an
    /// iteration bound as a fallback as well as a wall-clock timeout.
    fn wait_event(&mut self, accept: impl Fn(&Trb) -> bool) -> ResultHC<Trb> {
        let start = get_ticks();
        for i in 0..32_000_000 {
            if let Some(ev) = self.next_event() {
                if accept(&ev) {
                    return Ok(ev);
                }
            } else {
                core::hint::spin_loop();
            }
            if i & 0xff == 0 && get_ticks().wrapping_sub(start) >= 1000 {
                break;
            }
        }
        Err("xHCI: completion timeout")
    }

    fn command(&mut self, kind: u32, id: u8, param: u64) -> ResultHC<u8> {
        self.endpoint_command(kind, id, 0, param)
    }

    fn endpoint_command(&mut self, kind: u32, id: u8, dci: usize, param: u64) -> ResultHC<u8> {
        self.command_trb(kind, (id as u32) << 24 | (dci as u32) << 16 | kind << 10, param)
    }

    fn command_trb(&mut self, kind: u32, ctrl: u32, param: u64) -> ResultHC<u8> {
        if self.halted {
            return Err("xHCI: halted");
        }
        let id = ctrl >> 24;
        let at = self.cmd.submit(&[Trb { param, status: 0, ctrl }]);
        self.doorbell(0, 0);
        let event =
            self.wait_event(|e| (e.ctrl >> 10) & 63 == TRB_CMD_COMPLETION && e.param == at)?;
        let cc = (event.status >> 24) as u8;
        if cc != CC_SUCCESS {
            crate::serial_println!("  xHCI: command {} slot {} completion {}", kind, id, cc);
            return Err(COMMAND_REFUSED);
        }
        Ok((event.ctrl >> 24) as u8)
    }

    /// The caller owns the transfer buffer and may reuse it immediately
    /// after return. Disable the slot before abandoning a timed out TD.
    fn disable(&mut self, idx: usize) {
        let id = self.slots[idx].id;
        self.slots[idx].addr = 0;
        if self.command(TRB_DISABLE_SLOT, id, 0).is_ok() {
            self.dcbaa.put64(id as usize * 8, 0);
            self.slots.swap_remove(idx);
        } else {
            // Keep DMA memory pinned if the controller does not respond.
            self.halted = true;
            wr32(self.op_base, OP_USBCMD, 0);
            for _ in 0..100_000 {
                if rd32(self.op_base, OP_USBSTS) & STS_HCH != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            crate::serial_println!("  xHCI: controller stopped after Disable Slot failed");
        }
    }

    fn transfer(&mut self, idx: usize, dci: usize, td: &[Trb], len: usize) -> ResultHC<usize> {
        if self.halted {
            return Err("xHCI: halted");
        }
        let slot = &mut self.slots[idx];
        let id = slot.id;
        let ring = slot.endpoints[dci]
            .as_mut()
            .ok_or("xHCI: endpoint not configured")?;
        #[cfg(target_arch = "aarch64")]
        if ring.rx_page.is_some() {
            return Err("xHCI: endpoint in use by polling driver");
        }
        #[cfg(target_arch = "x86_64")]
        if ring.rx_page.is_some() || ring.playback.is_some() || ring.capture.is_some() || ring.video.is_some() || ring.lent.is_some() {
            return Err("xHCI: endpoint in use by polling driver");
        }
        let base = ring.page.0;
        let first = ring.enqueue;
        ring.submit(td);
        let stream = u32::from(ring.stream_contexts.is_some());
        self.doorbell(id, dci as u32 | stream << 16);
        let mut bytes = len;
        // A two-TRB TD needs at most two completions. Bound even malformed
        // repeated or stale events which could otherwise renew each timeout.
        for _ in 0..RING_SIZE {
            let event = self.wait_event(|e| {
                (e.ctrl >> 10) & 63 == TRB_TRANSFER_EVENT
                    && (e.ctrl >> 24) as u8 == id
                    && ((e.ctrl >> 16) & 31) as usize == dci
                    && (base..base + 4096).contains(&e.param)
            });
            let e = match event {
                Ok(e) => e,
                Err(err) => {
                    self.disable(idx);
                    return Err(err);
                }
            };
            let offset = ((e.param - base) / 16) as usize;
            let pos = (offset + RING_SIZE - 1 - first) % (RING_SIZE - 1);
            if pos >= td.len() {
                continue;
            }
            let cc = (e.status >> 24) as u8;
            match cc {
                CC_SUCCESS if pos + 1 == td.len() => return Ok(bytes),
                CC_SUCCESS => continue,
                CC_SHORT_PACKET => {
                    let residual = (e.status & 0xff_ffff) as usize;
                    if dci == 1 {
                        // An IN data stage short packet precedes the
                        // separate Status Stage completion for EP0.
                        bytes = len.saturating_sub(residual);
                        if pos + 1 < td.len() {
                            continue;
                        }
                        return Ok(bytes);
                    }
                    let submitted: usize = td[..=pos]
                        .iter()
                        .map(|t| (t.status & 0x1ffff) as usize)
                        .sum();
                    return Ok(submitted.saturating_sub(residual));
                }
                _ => {
                    crate::serial_verbose_println!(
                        "  xHCI: slot {} endpoint {} completion {}",
                        id,
                        dci,
                        cc
                    );
                    if dci == 1 && matches!(cc, CC_STALL | CC_BABBLE | CC_TRANSACTION_ERROR) {
                        // Rejecting an optional class request halts EP0, and
                        // so does a device that did not answer. Reset
                        // the endpoint and skip the failed TD's remaining
                        // stages, preserving the producer cycle at ring wrap.
                        // A new SETUP clears the control pipe's device stall.
                        let ring = self.slots[idx].endpoints[dci].as_ref().unwrap();
                        let dequeue = ring.next_ptr() | ring.cycle as u64;
                        self.endpoint_command(TRB_RESET_ENDPOINT, id, dci, 0)?;
                        self.endpoint_command(TRB_SET_DEQUEUE, id, dci, dequeue)?;
                    }
                    return Err(match cc {
                        CC_STALL => "xHCI: endpoint stalled",
                        CC_TRANSACTION_ERROR => NO_ANSWER,
                        CC_BABBLE => "xHCI: device sent too much",
                        _ => "xHCI: transfer failed",
                    });
                }
            }
        }
        self.disable(idx);
        Err("xHCI: excessive transfer events")
    }

    /// The shared control buffer is serialized by XHCI_CTRL. Setup uses
    /// immediate data, and only the Status Stage requests completion.
    fn control(&mut self, idx: usize, setup: &SetupPacket) -> ResultHC<&[u8]> {
        let n = setup.w_length as usize;
        if n > 4096 || (n > 0 && setup.bm_request_type & DIR_DEVICE_TO_HOST == 0) {
            return Err("xHCI: unsupported control data stage");
        }
        let mut td = [Trb::default(); 3];
        td[0] = Trb {
            param: unsafe { core::ptr::read_unaligned(setup as *const _ as *const u64) },
            status: 8,
            ctrl: TRB_SETUP_STAGE << 10 | TRB_IDT | if n > 0 { 3 << 16 } else { 0 },
        };
        let mut status = 1;
        if n > 0 {
            td[1] = Trb {
                param: self.data.0,
                status: n as u32,
                ctrl: TRB_DATA_STAGE << 10 | TRB_DIR_IN | TRB_ISP,
            };
            status = 2;
        }
        td[status].ctrl = TRB_STATUS_STAGE << 10 | TRB_IOC | if n == 0 { TRB_DIR_IN } else { 0 };
        let got = self.transfer(idx, 1, &td[..=status], n)?;
        Ok(unsafe { core::slice::from_raw_parts(self.data.ptr(), got) })
    }

    fn control_out(&mut self, idx: usize, setup: &SetupPacket, data: &[u8]) -> ResultHC<usize> {
        if data.is_empty()
            || data.len() > 4096
            || data.len() != setup.w_length as usize
            || setup.bm_request_type & DIR_DEVICE_TO_HOST != 0
        {
            return Err("xHCI: invalid control OUT stage");
        }
        // Class SET_CUR has an OUT data stage and an IN status stage.
        // Keep the entire sequence under the same controller lock.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), self.data.ptr(), data.len());
        }
        let td = [
            Trb {
                param: unsafe { core::ptr::read_unaligned(setup as *const _ as *const u64) },
                status: 8,
                ctrl: TRB_SETUP_STAGE << 10 | TRB_IDT | 2 << 16,
            },
            Trb {
                param: self.data.0,
                status: data.len() as u32,
                ctrl: TRB_DATA_STAGE << 10,
            },
            Trb {
                ctrl: TRB_STATUS_STAGE << 10 | TRB_IOC | TRB_DIR_IN,
                ..Trb::default()
            },
        ];
        self.transfer(idx, 1, &td, data.len())
    }

    fn configuration(&mut self, idx: usize, number: u8) -> ResultHC<Vec<u8>> {
        let kind = DESC_CONFIG | u16::from(number);
        let head = self.descriptor(idx, kind, 9)?;
        let total = u16::from_le_bytes([head[2], head[3]]);
        if head[0] != 9 || !(9..=4096).contains(&total) || head[5] == 0 {
            return Err("xHCI: invalid configuration");
        }
        let header: [u8; 9] = head[..9].try_into().unwrap();
        let data = self.descriptor(idx, kind, total)?;
        if data[..9] != header {
            return Err("xHCI: inconsistent configuration");
        }
        Ok(data.to_vec())
    }

    fn descriptor(&mut self, idx: usize, kind: u16, n: u16) -> ResultHC<&[u8]> {
        let data = self.control(
            idx,
            &SetupPacket {
                bm_request_type: DIR_DEVICE_TO_HOST,
                b_request: REQ_GET_DESCRIPTOR,
                w_value: kind,
                w_index: 0,
                w_length: n,
            },
        )?;
        if data.len() < n as usize || data.len() < 2 || data[1] != (kind >> 8) as u8 {
            return Err("xHCI: invalid USB descriptor");
        }
        Ok(data)
    }

    /// Input context entry zero contains Drop/Add flags. Slot is at
    /// entry one and endpoint contexts are indexed by DCI + 1.
    fn slot_input(&self, idx: usize, psi: u32, highest: usize, flags: u32) {
        self.input.put32(4, flags | 1);
        let slot = &self.slots[idx];
        for (i, word) in slot.path.context(psi, highest, slot.hub_ports, slot.think).iter().enumerate() {
            self.input.put32(self.ctx_size + i * 4, *word);
        }
    }

    fn endpoint_input(&self, idx: usize, dci: usize, kind: u32, mps: u16) {
        let p = (dci + 1) * self.ctx_size;
        let ring = self.slots[idx].endpoints[dci].as_ref().unwrap();
        self.input
            .put32(p + 4, ((mps as u32) << 16) | (kind << 3) | (3 << 1));
        self.input.put64(p + 8, ring.next_ptr() | ring.cycle as u64);
        self.input
            .put32(p + 16, if dci == 1 { 8 } else { mps as u32 });
    }

    fn configure_endpoints(
        &mut self,
        idx: usize,
        psi: u32,
        interfaces: &[UsbInterface],
        #[cfg(target_arch = "x86_64")]
        uas: Option<super::uas::Pipes>,
    ) -> ResultHC<()> {
        self.input.clear();
        let mut flags = 0u32;
        let mut highest = 1;
        for ep in interfaces.iter().flat_map(|i| &i.endpoints) {
            let interrupt = ep.attributes & 3 == 3 && ep.address & 0x80 != 0;
            if ep.attributes & 3 != 2 && !interrupt {
                continue;
            }
            let dci = endpoint_dci(ep.address)?;
            let mps = ep.max_packet_size & 0x7ff;
            if mps == 0 || mps > 1024 {
                return Err("xHCI: invalid bulk packet size");
            }
            if flags & (1 << dci) != 0 {
                continue;
            }
            if interrupt {
                let Some(interval) = poll::interval(psi >= PSI_HIGH, ep.interval) else {
                    continue;
                };
                // One transaction per service interval for low-bandwidth
                // input. Composite devices may have unrelated high-bandwidth
                // endpoints. Do not configure those with incorrect parameters.
                if ep.max_packet_size & !0x7ff != 0
                    || (psi == PSI_LOW && mps > 8)
                    || (psi == PSI_FULL && mps > 64)
                {
                    continue;
                }
                self.slots[idx].endpoints[dci] = Some(Ring::new()?);
                self.endpoint_input(idx, dci, 7, mps);
                let offset = (dci + 1) * self.ctx_size;
                self.input.put32(offset, interval << 16);
                self.input.put32(offset + 16, (mps as u32) * 0x10001);
            } else {
                self.slots[idx].endpoints[dci] = Some(Ring::new()?);
                self.endpoint_input(idx, dci, if dci & 1 == 1 { 6 } else { 2 }, mps);
                #[cfg(target_arch = "x86_64")]
                if self.streams && uas.is_some_and(|p| ep.address != p.command) {
                    // Linear primary array (MaxPStreams=1), context zero
                    // reserved. Only stream 1 has a transfer ring (SCT=1).
                    let contexts = Page::new()?;
                    let ring = self.slots[idx].endpoints[dci].as_mut().unwrap();
                    contexts.put64(16, ring.next_ptr() | 2 | ring.cycle as u64);
                    let p = (dci + 1) * self.ctx_size;
                    self.input.put32(p, (1 << 15) | (1 << 10));
                    self.input.put64(p + 8, contexts.0);
                    ring.stream_contexts = Some(contexts);
                }
            }
            flags |= 1 << dci;
            highest = highest.max(dci);
        }
        if flags != 0 {
            self.slot_input(idx, psi, highest, flags);
            self.command(TRB_CONFIG_ENDPOINT, self.slots[idx].id, self.input.0)?;
        }
        Ok(())
    }

    /// A slot for a new device. `silent` leaves the device at address zero.
    /// `known` is the packet size that it already named.
    fn address(&mut self, path: Path, psi: u32, addr: u8, silent: bool, known: Option<u16>) -> ResultHC<(usize, UsbSpeed, u16)> {
        self.step = "address";
        let (speed, initial) = match psi {
            PSI_LOW => (UsbSpeed::Low, 8),
            // Some devices send their whole description, however little was
            // asked for. That is an error with a size below the real one.
            PSI_FULL => (UsbSpeed::Full, known.unwrap_or(64)),
            PSI_HIGH => (UsbSpeed::High, 64),
            PSI_SUPER..=15 => (UsbSpeed::Super, 512),
            _ => return Err("xHCI: unknown port speed"),
        };
        // USB class drivers identify attachments by an 8-bit port.
        // Root ports occupy 1..=128. Each external device gets a separate
        // key in 129..=255, independent of the route used in the slot.
        let port = if path.depth == 0 { self.port_base + path.root + 1 } else { 128 + addr };
        let context = Page::new()?;
        let mut endpoints = core::array::from_fn(|_| None);
        endpoints[1] = Some(Ring::new()?);
        let id = self.command(TRB_ENABLE_SLOT, 0, 0)?;
        if id == 0 {
            return Err("xHCI: invalid slot ID");
        }
        let idx = self.slots.len();
        self.slots.push(Slot {
            attachment: NEXT_ATTACHMENT.fetch_add(1, Ordering::Relaxed),
            id,
            addr,
            path,
            port,
            psi,
            hub_ports: 0,
            think: 0,
            packet: initial,
            context,
            endpoints,
        });
        self.dcbaa.put64(id as usize * 8, self.slots[idx].context.0);

        // Address Device with BSR clear performs SET_ADDRESS on the bus.
        // Our USB address is only a key for looking up this hardware slot.
        self.input.clear();
        self.slot_input(idx, psi, 1, 1 << 1);
        self.endpoint_input(idx, 1, 4, initial);
        let block = if silent { TRB_BSR } else { 0 };
        self.command_trb(TRB_ADDRESS_DEVICE, (id as u32) << 24 | TRB_ADDRESS_DEVICE << 10 | block, self.input.0)?;
        Ok((idx, speed, initial))
    }

    /// Windows and Linux first ask for 64 bytes of the description at address
    /// zero, whatever its real length, and then reset the port again. Many
    /// devices were never tried with anything else. Returns the packet size of
    /// the control endpoint. The caller resets the port in any case.
    fn greet(&mut self, path: Path, psi: u32, addr: u8) -> ResultHC<u16> {
        if self.halted || self.slots.iter().any(|s| s.path == path) {
            return Err("xHCI: unavailable route");
        }
        let result = self.first_question(path, psi, addr);
        self.hello = result.err().unwrap_or("answered");
        self.drop_slot(path);
        result
    }

    fn first_question(&mut self, path: Path, psi: u32, addr: u8) -> ResultHC<u16> {
        let (idx, ..) = self.address(path, psi, addr, true, None)?;
        let setup = SetupPacket {
            bm_request_type: DIR_DEVICE_TO_HOST,
            b_request: REQ_GET_DESCRIPTOR,
            w_value: DESC_DEVICE,
            w_index: 0,
            w_length: 64,
        };
        let mut last = NO_ANSWER;
        for _ in 0..3 {
            match self.control(idx, &setup).map(|d| link::packet_size(psi, d)) {
                Ok(Some(size)) => return Ok(size),
                Ok(None) => last = "xHCI: invalid USB descriptor",
                Err(error) => last = error,
            }
            // A timeout takes the slot away.
            if !self.slots.iter().any(|s| s.path == path && s.addr != 0) {
                break;
            }
            delay_ms(ADDRESS_MS);
        }
        Err(last)
    }

    fn drop_slot(&mut self, path: Path) {
        if let Some(idx) = self.slots.iter().position(|s| s.path == path && s.addr != 0) {
            self.disable(idx);
        }
    }

    /// Ask again while it does not answer. It may still be busy with its address.
    fn patient_descriptor(&mut self, idx: usize, length: u16) -> ResultHC<Vec<u8>> {
        for _ in 0..2 {
            match self.descriptor(idx, DESC_DEVICE, length) {
                Err(NO_ANSWER) => delay_ms(ADDRESS_MS),
                other => return other.map(<[u8]>::to_vec),
            }
        }
        self.descriptor(idx, DESC_DEVICE, length).map(<[u8]>::to_vec)
    }

    fn enumerate(&mut self, path: Path, psi: u32, addr: u8, known: Option<u16>) -> ResultHC<UsbDevice> {
        let (idx, speed, initial) = self.address(path, psi, addr, false, known)?;
        let (id, port) = (self.slots[idx].id, self.slots[idx].port);
        delay_ms(ADDRESS_MS);

        let mps = match known {
            Some(_) => initial,
            None => {
                self.step = "packet size";
                let head = self.patient_descriptor(idx, 8)?;
                link::packet_size(psi, &head).ok_or("xHCI: invalid control packet size")?
            }
        };
        if mps != initial {
            self.input.clear();
            self.input.put32(4, 1 << 1);
            self.endpoint_input(idx, 1, 4, mps);
            self.command(TRB_EVALUATE_CONTEXT, id, self.input.0)?;
        }
        self.slots[idx].packet = mps;
        self.step = "description";
        let raw = self.patient_descriptor(idx, 18)?;
        let desc = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const DeviceDescriptor) };
        self.step = "configuration";
        #[cfg(target_arch = "aarch64")]
        let config_raw = self.configuration(idx, 0)?;
        #[cfg(target_arch = "x86_64")]
        let mut config_raw = self.configuration(idx, 0)?;
        let mut interfaces = parse_config(&config_raw);
        #[cfg(target_arch = "aarch64")]
        interfaces.retain(|i| i.alternate == 0 &&
            (i.class == 3 || (i.class == 8 && i.protocol == 0x50)));
        // Some USB network functions put RNDIS first and CDC Ethernet in a
        // second configuration. Never turn a network function into a UART.
        // Leave composites with other usable functions on the default.
        // The adapters of most docks (Realtek RTL8153 and RTL8156) start with
        // a mode only their vendor's driver understands and offer CDC second.
        #[cfg(target_arch = "x86_64")]
        let vendor_only = interfaces.iter().all(|i| i.class == 255)
            && !interfaces.iter().any(|i| super::cdc_ecm::known_adapter(desc.id_vendor, desc.id_product, i));
        #[cfg(target_arch = "x86_64")]
        if vendor_only || interfaces.iter().any(|i| {
            matches!(
                (i.class, i.subclass, i.protocol),
                (2, 2, 255) | (0xe0, 1, 3)
            )
        }) && interfaces.iter().all(|i| {
            matches!(
                (i.class, i.subclass, i.protocol),
                (2, 2, 255) | (0xe0, 1, 3) | (10, _, _)
            )
        }) {
            for number in 1..desc.b_num_configurations.min(8) {
                let candidate = self.configuration(idx, number)?;
                let choices = parse_config(&candidate);
                if choices.iter().any(|i| {
                    i.alternate == 0
                        && i.class == 2
                        && match i.subclass {
                            6 => super::cdc_ecm::layout::select(&candidate, i.number).is_some(),
                            13 => super::cdc_ecm::layout::ncm(&candidate, i.number).is_some(),
                            _ => false,
                        }
                }) {
                    interfaces = choices;
                    config_raw = candidate;
                    break;
                }
            }
        }
        let value = config_raw[5] as u16;
        #[cfg(target_arch = "x86_64")]
        let uas = if speed == UsbSpeed::Super {
            super::uas::layout(&config_raw, true)
        } else {
            None
        };
        self.step = "endpoints";
        #[cfg(target_arch = "aarch64")]
        self.configure_endpoints(idx, psi, &interfaces)?;
        #[cfg(target_arch = "x86_64")]
        self.configure_endpoints(idx, psi, &interfaces, uas)?;
        self.step = "start";
        self.control(
            idx,
            &SetupPacket {
                bm_request_type: DIR_HOST_TO_DEVICE,
                b_request: REQ_SET_CONFIGURATION,
                w_value: value,
                w_index: 0,
                w_length: 0,
            },
        )?;
        let mut class = desc.b_device_class;
        let mut subclass = desc.b_device_sub_class;
        let mut protocol = desc.b_device_protocol;
        if let Some(iface) = interfaces.first() {
            if class == 0 {
                class = iface.class;
            }
            if subclass == 0 {
                subclass = iface.subclass;
            }
            if protocol == 0 {
                protocol = iface.protocol;
            }
        }
        crate::serial_verbose_println!(
            "  xHCI: port {} {} slot {} device {}",
            port,
            speed_name(speed),
            id,
            addr
        );
        Ok(UsbDevice {
            address: addr,
            speed,
            port,
            controller: ControllerType::Xhci,
            max_packet_size: mps,
            vendor_id: desc.id_vendor,
            product_id: desc.id_product,
            usb_version: desc.bcd_usb,
            device_revision: desc.bcd_device,
            device_class: [
                desc.b_device_class,
                desc.b_device_sub_class,
                desc.b_device_protocol,
            ],
            ep0_descriptor_size: desc.b_max_packet_size0,
            class,
            subclass,
            protocol,
            num_configs: desc.b_num_configurations,
            interfaces,
            config_raw,
        })
    }
}

/// Update the configured hub before addressing any of its children.
pub(super) fn configure_hub(addr: u8, ports: u8, think: u8) -> ResultHC<u8> {
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(addr).ok_or("xHCI not initialized")?;
    let idx = ctrl.slot(addr)?;
    let slot = &mut ctrl.slots[idx];
    let depth = slot.path.depth;
    if depth >= 5 || ports == 0 || ports > 15 {
        return Err("xHCI: unsupported hub topology");
    }
    slot.hub_ports = ports;
    slot.think = if slot.psi == PSI_HIGH { think } else { 0 };
    let (id, psi) = (slot.id, slot.psi);
    let highest = slot.endpoints.iter().rposition(Option::is_some).unwrap_or(1);
    ctrl.input.clear();
    ctrl.slot_input(idx, psi, highest, 0);
    ctrl.command(TRB_CONFIG_ENDPOINT, id, ctrl.input.0)?;
    Ok(depth)
}

/// The first question to a device behind a hub, see `greet`.
pub(super) fn greet_downstream(parent: u8, port: u8, speed: UsbSpeed) -> ResultHC<u16> {
    let mut guard = XHCI_CTRL.lock();
    let addr = guard.spare_address()?;
    let ctrl = guard.owner_mut(parent).ok_or("xHCI not initialized")?;
    let (path, psi) = ctrl.child(parent, port, speed)?;
    ctrl.greet(path, psi, addr)
}

pub(super) fn downstream(parent: u8, port: u8, speed: UsbSpeed, known: Option<u16>) -> ResultHC<UsbDevice> {
    let mut guard = XHCI_CTRL.lock();
    let addr = guard.new_address()?;
    let ctrl = guard.owner_mut(parent).ok_or("xHCI not initialized")?;
    let (path, psi) = ctrl.child(parent, port, speed)?;
    let dev = ctrl.attach(path, psi, addr, known)?;
    guard.ports[addr as usize] = dev.port;
    Ok(dev)
}

impl XhciController {
    fn child(&self, parent: u8, port: u8, speed: UsbSpeed) -> ResultHC<(Path, u32)> {
        let hub = &self.slots[self.slot(parent)?];
        if port > hub.hub_ports || (hub.psi >= PSI_SUPER) != (speed == UsbSpeed::Super) {
            return Err("xHCI: invalid downstream port or speed");
        }
        let tt = (hub.psi == PSI_HIGH && matches!(speed, UsbSpeed::Low | UsbSpeed::Full))
            .then_some(hub.id);
        let path = hub.path.child(port, tt).ok_or("xHCI: invalid route")?;
        let psi = match speed {
            UsbSpeed::Low => PSI_LOW,
            UsbSpeed::Full => PSI_FULL,
            UsbSpeed::High => PSI_HIGH,
            UsbSpeed::Super => PSI_SUPER,
        };
        Ok((path, psi))
    }

    fn attach(&mut self, path: Path, psi: u32, addr: u8, known: Option<u16>) -> ResultHC<UsbDevice> {
        if self.halted || self.slots.iter().any(|s| s.path == path) {
            return Err("xHCI: unavailable route");
        }
        let result = self.enumerate(path, psi, addr, known);
        if result.is_err() {
            self.drop_slot(path);
        }
        result
    }
}

pub(super) fn detach(port: u8) {
    let mut guard = XHCI_CTRL.lock();
    if let Some(key) = guard.ports.iter_mut().find(|p| **p == port) {
        *key = 0;
    }
    for ctrl in &mut guard.hosts {
        if let Some(idx) = ctrl.slots.iter().position(|s| s.port == port && s.addr != 0) {
            ctrl.disable(idx);
            break;
        }
    }
}

fn endpoint_dci(address: u8) -> ResultHC<usize> {
    if address & 15 == 0 || address & 0x70 != 0 {
        return Err("xHCI: invalid endpoint address");
    }
    Ok(((address & 15) * 2 + (address >> 7)) as usize)
}

/// Arm one IN TD, then return immediately on each poll until its completion.
/// No DMA ever targets a caller's stack. Disable Slot retires the endpoint's
/// private page and ring together, even across disconnect during a NAK.
pub(crate) fn poll_in(dev: u8, endpoint: u8, buf: &mut [u8]) -> ResultHC<usize> {
    let len = buf.len();
    poll_input(dev, endpoint, len, buf, true).map(|n| n.unwrap_or(0))
}
/// Like `poll_in`, but asks for the next input only when called again.
pub(crate) fn poll_once(dev: u8, endpoint: u8, len: usize, buf: &mut [u8]) -> ResultHC<Option<usize>> {
    poll_input(dev, endpoint, len, buf, false)
}
fn poll_input(
    dev: u8, endpoint: u8, len: usize, buf: &mut [u8], again: bool,
) -> ResultHC<Option<usize>> {
    let dci = endpoint_dci(endpoint)?;
    if dci & 1 == 0 || len == 0 || len > buf.len() || buf.len() > 4096 {
        return Err("xHCI: invalid input request");
    }
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(dev).ok_or("xHCI not initialized")?;
    if ctrl.halted {
        return Err("xHCI: halted");
    }
    for _ in 0..RING_SIZE {
        if ctrl.next_event().is_none() {
            break;
        }
    }
    let idx = ctrl.slot(dev)?;
    let id = ctrl.slots[idx].id;
    let ring = ctrl.slots[idx].endpoints[dci]
        .as_mut()
        .ok_or("xHCI: no endpoint")?;
    #[cfg(target_arch = "x86_64")]
    if ring.capture.is_some() || ring.video.is_some() || ring.stream_contexts.is_some() {
        return Err("xHCI: private endpoint");
    }
    if ring.rx_page.is_none() {
        ring.rx_page = Some(Page::new()?);
    }
    let page = ring.rx_page.as_ref().unwrap();
    let n = match ring.receive {
        Receive::Idle => None,
        Receive::Waiting { .. } => return Ok(None),
        Receive::Failed => return Err("xHCI: input transfer failed"),
        Receive::Ready(n) => {
            if n > buf.len() {
                return Err("xHCI: short input buffer");
            }
            unsafe {
                core::ptr::copy_nonoverlapping(page.ptr(), buf.as_mut_ptr(), n);
            }
            Some(n)
        }
    };
    if n.is_some() && !again {
        ring.receive = Receive::Idle;
        return Ok(n);
    }
    let at = ring.submit(&[Trb {
        param: page.0,
        status: len as u32,
        ctrl: TRB_NORMAL << 10 | TRB_ISP | TRB_IOC,
    }]);
    ring.receive = Receive::Waiting {
        trb: at,
        bytes: len,
    };
    ctrl.doorbell(id, dci as u32);
    Ok(n)
}

/// Only bind a SuperSpeed UAS interface after Configure Endpoint installed
/// stream contexts for every status and data endpoint.
#[cfg(target_arch = "x86_64")]
pub(super) fn uas_streams_ready(addr: u8, pipes: super::uas::Pipes) -> bool {
    let guard = XHCI_CTRL.lock();
    let Some(ctrl) = guard.owner(addr) else {
        return false;
    };
    let Ok(idx) = ctrl.slot(addr) else {
        return false;
    };
    [pipes.status, pipes.input, pipes.output].iter().all(|&ep| {
        endpoint_dci(ep)
            .ok()
            .and_then(|dci| ctrl.slots[idx].endpoints[dci].as_ref())
            .is_some_and(|ring| ring.stream_contexts.is_some())
    })
}

/// xHCI tracks data toggles in its endpoint contexts. A bulk request
/// crossing a 64 KiB DMA boundary must use two chained Normal TRBs.
pub fn bulk_transfer(
    dev_addr: u8,
    _speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    _toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> ResultHC<usize> {
    bulk_for_slot(
        None, dev_addr, _speed, endpoint, max_packet, _toggle, data_phys, len,
    )
}

fn bulk_for_slot(
    expected: Option<u64>,
    dev_addr: u8,
    _speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    _toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> ResultHC<usize> {
    let dci = endpoint_dci(endpoint)?;
    if len == 0 {
        return Ok(0);
    }
    if max_packet == 0 || len > 65536 || data_phys.checked_add(len as u64).is_none() {
        return Err("xHCI: invalid bulk transfer size");
    }
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(dev_addr).ok_or("xHCI not initialized")?;
    let idx = ctrl.slot(dev_addr)?;
    if expected.is_some_and(|s| s != ctrl.slots[idx].attachment) {
        return Err("xHCI: attachment changed");
    }
    let first = len.min(65536 - (data_phys & 0xffff) as usize);
    let common = TRB_NORMAL << 10 | if endpoint & 0x80 != 0 { TRB_ISP } else { 0 };
    let mut td = [Trb {
        param: data_phys,
        status: first as u32,
        ctrl: common | TRB_IOC,
    }; 2];
    let mut count = 1;
    if first < len {
        let packets = len.div_ceil(max_packet as usize) - first / max_packet as usize;
        td[0].status |= (packets.min(31) as u32) << 17;
        td[0].ctrl = common | TRB_CH;
        td[1].param += first as u64;
        td[1].status = (len - first) as u32;
        count = 2;
    }
    ctrl.transfer(idx, dci, &td[..count], len)
}

/// Transfer between physical memory and a bulk endpoint without holding the
/// controller meanwhile. A radio that writes its firmware and a slow drive
/// need seconds, and the lock keeps interrupts of this processor off.
/// After `limit` milliseconds without an end the device is given up.
pub(crate) fn patient_transfer(addr: u8, ep: u8, phys: u64, len: usize, limit: u64) -> ResultHC<usize> {
    let mut done = 0;
    while done < len {
        // One request must not cross 64 KiB.
        let at = phys + done as u64;
        let part = (len - done).min(65536 - (at & 0xffff) as usize);
        let got = patient_part(addr, ep, at, part, limit)?;
        done += got;
        if got < part {
            break;
        }
    }
    Ok(done)
}

fn patient_part(addr: u8, ep: u8, phys: u64, len: usize, limit: u64) -> ResultHC<usize> {
    let dci = endpoint_dci(ep)?;
    let attachment = {
        let mut guard = XHCI_CTRL.lock();
        let ctrl = guard.owner_mut(addr).ok_or("xHCI unavailable")?;
        if ctrl.halted {
            return Err("xHCI halted");
        }
        let idx = ctrl.slot(addr)?;
        let slot = &mut ctrl.slots[idx];
        let (id, attachment) = (slot.id, slot.attachment);
        let ring = slot.endpoints[dci].as_mut().ok_or("missing bulk endpoint")?;
        #[cfg(target_arch = "aarch64")]
        if ring.rx_page.is_some() || !matches!(ring.receive, Receive::Idle) {
            return Err("bulk endpoint unavailable");
        }
        #[cfg(target_arch = "x86_64")]
        if ring.rx_page.is_some() || ring.playback.is_some() || ring.capture.is_some() || ring.video.is_some()
            || !matches!(ring.receive, Receive::Idle)
        {
            return Err("bulk endpoint unavailable");
        }
        let stream = u32::from(ring.stream_contexts.is_some());
        let trb = ring.submit(&[Trb {
            param: phys,
            status: len as u32,
            ctrl: TRB_NORMAL << 10 | TRB_IOC | if ep & 0x80 != 0 { TRB_ISP } else { 0 },
        }]);
        ring.receive = Receive::Waiting { trb, bytes: len };
        ctrl.doorbell(id, dci as u32 | stream << 16);
        attachment
    };
    #[cfg(target_arch = "aarch64")]
    let now = crate::arch::hal::timer_current_ticks64;
    #[cfg(target_arch = "x86_64")]
    let now = || crate::arch::x86::pit::elapsed_100ns() / 10_000;
    let start = now();
    // During the start of the system and with interrupts off nobody can sleep.
    let sleeps = crate::task::scheduler::current_tid() != 0 && crate::arch::hal::interrupts_enabled();
    let limit = if sleeps { limit } else { limit.min(5000) };
    loop {
        {
            let mut guard = XHCI_CTRL.lock();
            let ctrl = guard.owner_mut(addr).ok_or("xHCI unavailable")?;
            for _ in 0..RING_SIZE {
                if ctrl.next_event().is_none() {
                    break;
                }
            }
            let idx = ctrl.slot(addr)?;
            if ctrl.slots[idx].attachment != attachment {
                return Err("xHCI: attachment changed");
            }
            let id = ctrl.slots[idx].id;
            let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or("missing bulk endpoint")?;
            match ring.receive {
                Receive::Ready(n) => {
                    ring.receive = Receive::Idle;
                    return Ok(n);
                }
                Receive::Failed => {
                    // The endpoint stands still. Skip the request, so that the
                    // next one runs once the device is ready again.
                    ring.receive = Receive::Idle;
                    let dequeue = ring.next_ptr() | ring.cycle as u64;
                    if ring.stream_contexts.is_none() {
                        ctrl.endpoint_command(TRB_RESET_ENDPOINT, id, dci, 0)?;
                        ctrl.endpoint_command(TRB_SET_DEQUEUE, id, dci, dequeue)?;
                    }
                    return Err("xHCI: bulk transfer failed");
                }
                _ => {}
            }
            // The controller may still use the memory. Take the device away.
            if now().saturating_sub(start) >= limit || ctrl.halted {
                crate::serial_println!("  xHCI: no answer from slot {} for {} ms, given up", id, limit);
                ctrl.disable(idx);
                return Err("xHCI: completion timeout");
            }
        }
        if sleeps && now().saturating_sub(start) >= 2 {
            crate::task::scheduler::sleep_until(get_ticks().wrapping_add(1));
        } else {
            (0..100).for_each(|_| core::hint::spin_loop());
        }
    }
}

/// Submit one packet on an exclusively owned bulk OUT endpoint.
/// Use the same per-endpoint DMA and completion tracking as poll_in.
/// Never block keyboard polling while the radio NAKs.
#[cfg(target_arch = "x86_64")]
pub(crate) fn class_bulk_out(addr: u8, ep: u8, bytes: &[u8]) -> ResultHC<()> {
    if ep & 0x80 != 0 || bytes.is_empty() || bytes.len() > 1024 {
        return Err("invalid class OUT packet");
    }
    let dci = endpoint_dci(ep)?;
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(addr).ok_or("xHCI unavailable")?;
    if ctrl.halted {
        return Err("xHCI halted");
    }
    let idx = ctrl.slot(addr)?;
    let slot = &mut ctrl.slots[idx];
    let id = slot.id;
    let ring = slot.endpoints[dci].as_mut().ok_or("missing class OUT endpoint")?;
    if ring.playback.is_some() || ring.stream_contexts.is_some()
        || !matches!(ring.receive, Receive::Idle | Receive::Ready(_))
    {
        return Err("class OUT endpoint unavailable");
    }
    if ring.rx_page.is_none() {
        ring.rx_page = Some(Page::new()?);
    }
    let page = ring.rx_page.as_ref().unwrap();
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), page.ptr(), bytes.len()) };
    let trb = ring.submit(&[Trb {
        param: page.0,
        status: bytes.len() as u32,
        ctrl: TRB_NORMAL << 10 | TRB_IOC,
    }]);
    ring.receive = Receive::Waiting { trb, bytes: bytes.len() };
    ctrl.doorbell(id, dci as u32);
    Ok(())
}

pub(crate) fn class_control_out(addr: u8, setup: &SetupPacket, data: &[u8]) -> ResultHC<()> {
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(addr).ok_or("xHCI not initialized")?;
    let idx = ctrl.slot(addr)?;
    if ctrl.control_out(idx, setup, data)? != data.len() {
        return Err("xHCI: short class write");
    }
    Ok(())
}

pub fn hid_control_transfer(
    dev_addr: u8,
    _speed: UsbSpeed,
    _max_packet: u16,
    setup: &SetupPacket,
    data_in: bool,
    data_len: u16,
) -> ResultHC<Vec<u8>> {
    if setup.w_length != data_len || (data_len != 0 && !data_in) {
        return Err("xHCI: control length mismatch");
    }
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(dev_addr).ok_or("xHCI not initialized")?;
    let idx = ctrl.slot(dev_addr)?;
    Ok(ctrl.control(idx, setup)?.to_vec())
}
/// Translate ACPI's controller-local port numbers into the USB device
/// registry. Suppress ambiguous or out-of-range firmware associations.
pub(crate) fn connector_base(bdf: [u8; 3], ports: &[u8]) -> u8 {
    let registry = XHCI_CTRL.lock();
    let Some(ctrl) = registry.hosts.iter().find(|c| c.bdf == bdf && !c.halted) else {
        return 0;
    };
    if ports.iter().any(|&port| port > ctrl.n_ports) {
        return 0;
    }
    ctrl.port_base + 1
}

/// The firmware may use the controller for its own keyboard support.
/// `bytes` is the size of the mapped registers.
fn take_from_firmware(mmio_base: u64, hccparams1: u32, bytes: u64) -> bool {
    // ── BIOS hand-off (XHCI_USBLEGSUP) ───────────────────────────
    // Walk the xHCI Extended Capability list looking for USBLEGSUP (ID=1)
    let xecp = ((hccparams1 >> 16) & 0xFFFF) as u32;
    if xecp != 0 {
        let mut cap_ptr = mmio_base + (xecp * 4) as u64;
        for _ in 0..32 {
            if cap_ptr + 4 > mmio_base + bytes {
                crate::serial_println!("  xHCI: capability outside MMIO window");
                return false;
            }
            let cap = rd32(cap_ptr, 0);
            let cap_id = cap & 0xFF;
            if cap_id == 0 {
                break;
            }
            if cap_id == 1 {
                // The firmware must not go on using the ports behind our back.
                let suppress_smi = cap_ptr + 8 <= mmio_base + bytes;
                if cap & legacy::BIOS_OWNED != 0 {
                    crate::serial_verbose_println!("  xHCI: requesting BIOS hand-off");
                    wr32(cap_ptr, 0, cap | legacy::OS_OWNED);
                    for _ in 0..200 {
                        let v = rd32(cap_ptr, 0);
                        if v & legacy::BIOS_OWNED == 0 {
                            break;
                        }
                        delay_ms(10);
                    }
                    if rd32(cap_ptr, 0) & legacy::BIOS_OWNED != 0 {
                        crate::serial_println!("  xHCI: BIOS hand-off timeout");
                        return false;
                    }
                }
                if suppress_smi {
                    let mut support = rd32(cap_ptr, 0);
                    if support & (legacy::BIOS_OWNED | legacy::OS_OWNED) == 0 {
                        // BIOS already ceded ownership. Claim the OS semaphore
                        // before touching the legacy SMI enable register.
                        wr32(cap_ptr, 0, support | legacy::OS_OWNED);
                        support = rd32(cap_ptr, 0);
                    }
                    let before = rd32(cap_ptr, 4);
                    if let Some(value) = legacy::disable_smi(support, before) {
                        wr32(cap_ptr, 4, value);
                        let after = rd32(cap_ptr, 4);
                        crate::serial_verbose_println!(
                            "  xHCI: legacy SMI before={:08x} after={:08x} disabled={}",
                            before, after, legacy::smi_disabled(after)
                        );
                    } else {
                        crate::serial_println!("  xHCI: legacy SMI suppression skipped (ownership or register)");
                    }
                }
                break;
            }
            let next = (cap >> 8) & 0xFF;
            if next == 0 {
                break;
            }
            cap_ptr += (next * 4) as u64;
        }
    }
    true
}

/// The ports of all USB 3 protocols (xHCI 7.2)
fn super_speed_ports(mmio_base: u64, hccparams1: u32, bytes: u64) -> u32 {
    let mut at = hccparams1 >> 16 << 2;
    let mut ports = 0;
    for _ in 0..32 {
        if at == 0 || u64::from(at) + 12 > bytes {
            break;
        }
        let head = rd32(mmio_base, at);
        ports |= link::usb3_ports(head, rd32(mmio_base, at + 8));
        let next = head >> 8 & 0xff;
        at = if next == 0 { 0 } else { at + next * 4 };
    }
    ports
}

/// Stop the controller and forget all devices.
fn reset(op_base: u64) -> bool {
    // ── Stop controller ───────────────────────────────────────────
    let usbcmd = rd32(op_base, OP_USBCMD);
    wr32(op_base, OP_USBCMD, usbcmd & !CMD_RUN);
    for _ in 0..100 {
        if rd32(op_base, OP_USBSTS) & STS_HCH != 0 {
            break;
        }
        delay_ms(1);
    }

    if rd32(op_base, OP_USBSTS) & STS_HCH == 0 {
        crate::serial_println!("  xHCI: halt timeout");
        return false;
    }
    // ── HC reset ──────────────────────────────────────────────────
    wr32(op_base, OP_USBCMD, CMD_HCRST);
    // Intel controllers must not be read for 1 ms after this.
    delay_ms(2);
    for _ in 0..200 {
        if rd32(op_base, OP_USBCMD) & CMD_HCRST == 0 && rd32(op_base, OP_USBSTS) & STS_CNR == 0 {
            break;
        }
        delay_ms(1);
    }
    crate::serial_verbose_println!("  xHCI: reset complete");

    if rd32(op_base, OP_USBCMD) & CMD_HCRST != 0
        || rd32(op_base, OP_USBSTS) & STS_CNR != 0
        || rd32(op_base, OP_PAGESIZE) & 1 == 0
    {
        crate::serial_println!("  xHCI: reset timeout or no 4K page support");
        return false;
    }
    true
}

impl XhciController {
    /// Give the controller its memory and start it.
    fn run(&self, max_slots: u8, hccparams1: u32) -> bool {
        let (op_base, rt_base, n_ports) = (self.op_base, self.rt_base, self.n_ports);
        fence(Ordering::Release);
        wr32(op_base, OP_CONFIG, max_slots.min(32) as u32);
        wr64(op_base, OP_DCBAAP, self.dcbaa.0);
        wr64(op_base, OP_CRCR, self.cmd.page.0 | 1);
        wr32(rt_base, RT_IMAN0, 0);
        wr32(rt_base, RT_ERSTSZ0, 1);
        wr64(rt_base, RT_ERDP0, self.event.0);
        wr64(rt_base, RT_ERSTBA0, self.erst.0);
        wr32(op_base, OP_DNCTRL, 0);
        wr32(op_base, OP_USBCMD, CMD_RUN);
        for _ in 0..100 {
            if rd32(op_base, OP_USBSTS) & STS_HCH == 0 {
                break;
            }
            delay_ms(1);
        }
        if rd32(op_base, OP_USBSTS) & STS_HCH != 0 {
            wr32(op_base, OP_USBCMD, 0);
            crate::serial_println!("  xHCI: controller failed to start");
            return false;
        }
        crate::serial_verbose_println!("  xHCI: controller running");
        // After firmware handoff, switchable ports may still be unpowered.
        // CCS can stay clear indefinitely in that state. Never echo PED or
        // write-one-to-clear change bits when enabling port power.
        if hccparams1 & (1 << 3) != 0 {
            let mut powered = false;
            for port in 0..n_ports {
                let off = portsc_off(port);
                if rd32(op_base, off) & PORTSC_PP == 0 {
                    wr32(op_base, off, PORTSC_PP);
                    powered = true;
                }
            }
            if powered {
                delay_ms(100);
            }
        }
        true
    }
}

/// Take the sockets that this controller shares with EHCI. Only for one that
/// runs, otherwise their devices would be gone.
#[cfg(target_arch = "x86_64")]
fn take_sockets([bus, device, function]: [u8; 3]) {
    let all = crate::drivers::pci::devices();
    let Some(own) = all.iter().find(|d| (d.bus, d.device, d.function) == (bus, device, function)) else { return };
    let others = all.iter().map(|d| (d.vendor_id, [d.class_code, d.subclass, d.prog_if]));
    if !switch::shared(own.vendor_id, own.subsystem, others) {
        return;
    }
    let taken = switch::take(
        |at| pci_config_read32(bus, device, function, at),
        |at, value| pci_config_write32(bus, device, function, at, value),
    );
    if taken {
        crate::serial_println!("  xHCI: took over the sockets of EHCI");
        // The devices are new for this controller.
        delay_ms(100);
    }
}

/// The computer goes to sleep. Transfers fail from here on, and the devices
/// are found again after waking.
#[cfg(target_arch = "x86_64")]
pub(crate) fn power_off() -> bool {
    for ctrl in XHCI_CTRL.lock().hosts.iter_mut().filter(|c| !c.halted) {
        (ctrl.halted, ctrl.asleep) = (true, true);
        let command = rd32(ctrl.op_base, OP_USBCMD);
        wr32(ctrl.op_base, OP_USBCMD, command & !CMD_RUN);
        for _ in 0..100 {
            if rd32(ctrl.op_base, OP_USBSTS) & STS_HCH != 0 {
                break;
            }
            delay_ms(1);
        }
    }
    true
}
#[cfg(target_arch = "x86_64")]
pub(crate) fn power_back() {
    let sleeping: Vec<_> = XHCI_CTRL.lock().hosts.iter().enumerate()
        .filter(|(_, c)| c.asleep)
        .map(|(i, c)| (i, c.base, c.op_base, c.rt_base, c.db_base, c.n_ports, c.ctx_size, c.streams))
        .collect();
    for (index, base, op, rt, db, ports, ctx, streams) in sleeping {
        let (slots, buffers) = (rd32(base, CAP_HCSPARAMS1) as u8, rd32(base, CAP_HCSPARAMS2));
        let hccparams1 = rd32(base, CAP_HCCPARAMS1);
        let buffers = (buffers >> 21 & 31) << 5 | buffers >> 27 & 31;
        let fresh = (take_from_firmware(base, hccparams1, MMIO_BYTES) && reset(op))
            .then(|| XhciController::new(op, rt, db, ports, ctx, buffers, streams).ok())
            .flatten()
            .filter(|c| c.run(slots, hccparams1));
        let Some(mut fresh) = fresh else {
            crate::serial_println!("  xHCI: controller did not come back");
            continue;
        };
        let mut guard = XHCI_CTRL.lock();
        let old = &mut guard.hosts[index];
        fresh.base = base;
        fresh.super_speed = old.super_speed;
        (fresh.bar, fresh.bdf, fresh.port_base) = (old.bar, old.bdf, old.port_base);
        // The poll thread sees new connections on ports that it knows as
        // occupied. It removes the old devices and adds what is there now.
        fresh.ports = old.ports;
        let bdf = fresh.bdf;
        let old = core::mem::replace(old, fresh);
        drop(guard);
        drop(old);
        take_sockets(bdf);
    }
}

pub fn init_controller(pci: &PciDevice) -> bool {
    // BAR0 = MMIO base (64-bit BAR possible)
    #[cfg(target_arch = "aarch64")]
    let Some((phys_base, bytes)) = arm::window(pci) else { return false };
    #[cfg(target_arch = "x86_64")]
    let bar0 = pci.bars[0] as u64;
    #[cfg(target_arch = "x86_64")]
    let bar1 = pci.bars[1] as u64;
    #[cfg(target_arch = "x86_64")]
    let phys_base = if bar0 & 0x4 != 0 {
        // 64-bit BAR
        (bar1 << 32) | (bar0 & !0xF)
    } else {
        bar0 & !0xF
    };

    if phys_base == 0 {
        crate::serial_verbose_println!("  xHCI: BAR0 is zero, cannot initialize");
        return false;
    }

    crate::serial_verbose_println!(
        "  xHCI: controller at phys {:#012x}, IRQ {}",
        phys_base,
        pci.interrupt_line,
    );

    // PCI probes are serialized during boot. A repeated HAL probe must
    // never reset an active controller with live DMA contexts.
    if XHCI_CTRL.lock().hosts.iter().any(|c| c.bar == phys_base) {
        return true;
    }
    // Enable bus mastering + memory space
    #[cfg(target_arch = "aarch64")]
    let Some(mmio_base) = arm::map(pci, phys_base, bytes) else {
        crate::serial_println!("  xHCI: PCI register mapping failed");
        return false;
    };
    #[cfg(target_arch = "x86_64")]
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    #[cfg(target_arch = "x86_64")]
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x06);

    // A fixed address here previously replaced the LAPIC mapping, so
    // starting the first AP failed as soon as an xHCI device was present.
    #[cfg(target_arch = "x86_64")]
    let Some(mmio) = virtual_mem::map_mmio(PhysAddr::new(phys_base), XHCI_MMIO_PAGES) else {
        crate::serial_println!("  xHCI: MMIO allocation failed");
        return false;
    };
    #[cfg(target_arch = "x86_64")]
    let mmio_base = mmio.as_u64();
    let cap_header = rd32(mmio_base, CAP_CAPLENGTH);
    let caplength = cap_header & 0xff;
    let hciversion = cap_header >> 16;
    let hcsparams1 = rd32(mmio_base, CAP_HCSPARAMS1);
    let hcsparams2 = rd32(mmio_base, CAP_HCSPARAMS2);
    let hccparams1 = rd32(mmio_base, CAP_HCCPARAMS1);
    let dboff = rd32(mmio_base, CAP_DBOFF) & !0x3;
    let rtsoff = rd32(mmio_base, CAP_RTSOFF) & !0x1F;

    let max_slots = (hcsparams1 & 0xFF) as u8;
    let n_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
    let ctx_size = if hccparams1 & (1 << 2) != 0 {
        CTX_SIZE_LARGE
    } else {
        CTX_SIZE_NORMAL
    };

    // Max scratchpad buffers
    let sp_hi = (hcsparams2 >> 21) & 0x1F;
    let sp_lo = (hcsparams2 >> 27) & 0x1F;
    let n_scratchpad = (sp_hi << 5) | sp_lo;

    crate::serial_verbose_println!(
        "  xHCI: v{:#06x}, {} ports, {} max slots, ctx={}B, dboff={:#x}, rtsoff={:#x}",
        hciversion,
        n_ports,
        max_slots,
        ctx_size,
        dboff,
        rtsoff,
    );

    if max_slots == 0
        || n_ports == 0
        || caplength < 0x20
        || dboff as usize + 4 * (max_slots as usize + 1) > XHCI_MMIO_PAGES * 4096
        || rtsoff as usize + 0x40 > XHCI_MMIO_PAGES * 4096
    {
        crate::serial_println!("  xHCI: invalid controller capabilities");
        return false;
    }
    #[cfg(target_arch = "aarch64")]
    if !arm::valid_layout(bytes, caplength, n_ports, max_slots, dboff, rtsoff) {
        crate::serial_println!("  xHCI: invalid BAR0 register layout");
        return false;
    }
    let op_base = mmio_base + caplength as u64;
    let rt_base = mmio_base + rtsoff as u64;
    let db_base = mmio_base + dboff as u64;

    #[cfg(target_arch = "x86_64")]
    let bytes = MMIO_BYTES;
    if !take_from_firmware(mmio_base, hccparams1, bytes) {
        return false;
    }

    // Reserve controller-local root numbers without changing the root
    // index written to the hardware slot context.
    let port_base = XHCI_CTRL.lock().hosts.iter().map(|c| c.n_ports as usize).sum::<usize>();
    if port_base + n_ports.min(32) as usize > 128 {
        crate::serial_println!("  xHCI: root port registry full");
        return false;
    }

    if !reset(op_base) {
        return false;
    }
    let mut ctrl = match XhciController::new(
        op_base,
        rt_base,
        db_base,
        n_ports,
        ctx_size,
        n_scratchpad,
        hccparams1 & (15 << 12) != 0,
    ) {
        Ok(c) => c,
        Err(e) => {
            crate::serial_println!("  xHCI: {}", e);
            return false;
        }
    };
    if !ctrl.run(max_slots, hccparams1) {
        return false;
    }
    ctrl.base = mmio_base;
    ctrl.super_speed = super_speed_ports(mmio_base, hccparams1, bytes);
    ctrl.bar = phys_base;
    ctrl.bdf = [pci.bus, pci.device, pci.function];
    ctrl.port_base = port_base as u8;
    let index = {
        let mut registry = XHCI_CTRL.lock();
        registry.hosts.push(ctrl);
        registry.hosts.len() - 1
    };
    #[cfg(target_arch = "aarch64")]
    arm::enable_irq(pci, op_base, rt_base);
    #[cfg(target_arch = "x86_64")]
    take_sockets([pci.bus, pci.device, pci.function]);
    poll_controller(index, true);
    true
}

/// Called initially during boot and afterwards by the single USB poll
/// thread. Debounce and reset waits deliberately do not hold the spinlock.
pub fn poll_ports() {
    #[cfg(target_arch = "aarch64")]
    arm::report_irq();
    let count = XHCI_CTRL.lock().hosts.len();
    for index in 0..count {
        poll_controller(index, false);
    }
}

/// Returns the port's state afterwards. The reset itself may drop and renew
/// the connection, which is no new device.
fn reset_port(op: u64, off: u32, warm: bool) -> u32 {
    wr32(op, off, PORTSC_PP | if warm { link::WARM_RESET } else { PORTSC_PR });
    for _ in 0..200 {
        delay_ms(1);
        let status = rd32(op, off);
        // A warm reset takes at least 80 ms and keeps PR set until it ends.
        if status & PORTSC_PR == 0 && status & PORTSC_PED != 0 && (!warm || status & PORTSC_WRC != 0) {
            break;
        }
    }
    delay_ms(RECOVERY_MS);
    let status = rd32(op, off);
    let done = status & (PORTSC_CSC | PORTSC_WRC | PORTSC_PRC | PORTSC_PEC);
    if done != 0 {
        wr32(op, off, PORTSC_PP | done);
    }
    status
}

/// Ports where a device does not work, for the message on the boot screen.
pub(crate) fn troubled(out: &mut dyn core::fmt::Write) -> core::fmt::Result {
    let guard = XHCI_CTRL.lock();
    for host in &guard.hosts {
        if host.halted {
            writeln!(out, "USB controller stopped")?;
        }
        for port in 0..host.n_ports {
            let status = rd32(host.op_base, portsc_off(port));
            let reason = host.trouble[port as usize];
            let number = host.port_base + port + 1;
            if let Some(t) = reason {
                writeln!(out, "USB port {}: {} ({}), first {}, status {:08x} then {:08x}", number,
                    t.reason.trim_start_matches("xHCI: "), t.step, t.hello.trim_start_matches("xHCI: "), t.status, status)?;
            } else if status & PORTSC_CCS != 0 && !matches!(host.ports[port as usize], RootPort::Bound) {
                writeln!(out, "USB port {}: no device found, status {:08x}", number, status)?;
            }
        }
        // 5 waits for a device, 0 has one, 4 is switched off.
        write!(out, "USB 3 links from port {}:", host.port_base as u32 + host.super_speed.trailing_zeros().min(32) + 1)?;
        for port in (0..host.n_ports).filter(|p| host.super_speed & 1 << p != 0) {
            write!(out, " {}", link::state(rd32(host.op_base, portsc_off(port))))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

/// Start over on ports where a device did not work. For the installer, which
/// has nothing else to do than to wait for its stick.
pub(crate) fn try_again() {
    for host in &mut XHCI_CTRL.lock().hosts {
        host.ports.iter_mut().for_each(RootPort::try_again);
        host.revived = [0; 32];
    }
}

fn poll_controller(index: usize, boot: bool) {
    let (op, ports, base, super_speed) = {
        let mut guard = XHCI_CTRL.lock();
        let Some(ctrl) = guard.hosts.get_mut(index) else {
            return;
        };
        if ctrl.halted {
            return;
        }
        for _ in 0..RING_SIZE {
            if ctrl.next_event().is_none() {
                break;
            }
        }
        (ctrl.op_base, ctrl.n_ports, ctrl.port_base, ctrl.super_speed)
    };
    for port in 0..ports {
        let off = portsc_off(port);
        let mut state = rd32(op, off);
        let usb3 = super_speed & 1 << port != 0;
        let blind = |state| usb3 && (link::switched_off(state) || link::endless_training(state));
        if link::stuck(state) || blind(state) {
            let again = {
                let mut guard = XHCI_CTRL.lock();
                let host = &mut guard.hosts[index];
                let count = &mut host.revived[port as usize];
                let again = *count < 5 && !matches!(host.ports[port as usize], RootPort::Bound);
                *count += again as u8;
                again
            };
            if again && blind(state) {
                // Such a port sees no device at all, and a USB 3 stick in it
                // falls back to its slow half.
                if link::switched_off(state) {
                    crate::serial_println!("  xHCI: port {} was switched off", base + port + 1);
                    wr32(op, off, PORTSC_PP | link::DETECT);
                }
                delay_ms(200);
                state = rd32(op, off);
            }
            if again && (link::stuck(state) || blind(state)) {
                crate::serial_println!("  xHCI: port {} link {} is stuck, warm reset", base + port + 1, link::state(state));
                state = reset_port(op, off, true);
            }
        }
        let connected = state & PORTSC_CCS != 0;
        // PED is write-one-to-disable. Do not copy it back when clearing
        // change bits, particularly on already enabled SuperSpeed ports.
        let changes = state & (PORTSC_CSC | PORTSC_WRC | PORTSC_PRC | PORTSC_PEC);
        if changes != 0 {
            wr32(op, off, PORTSC_PP | changes);
        }
        let (unplug, enumerate, attempts) = {
            let mut guard = XHCI_CTRL.lock();
            let host = &mut guard.hosts[index];
            if !connected {
                host.trouble[port as usize] = None;
            }
            let entry = &mut host.ports[port as usize];
            let (unplug, enumerate) = entry.scan(
                boot, connected, changes & PORTSC_CSC != 0, state & PORTSC_PED != 0,
            );
            (unplug, enumerate, entry.attempts())
        };
        let number = base + port + 1;
        if unplug {
            // Tells a pulled device from one that dropped off by itself.
            let why = if !connected {
                "device is gone"
            } else if changes & PORTSC_CSC != 0 {
                "connection was interrupted"
            } else {
                "port switched itself off"
            };
            crate::serial_println!("  xHCI: disconnect port {}: {}, status {:08x}", number, why, state);
            #[cfg(target_arch = "x86_64")]
            super::hub::disconnect(number, ControllerType::Xhci);
            detach(number);
            #[cfg(target_arch = "x86_64")]
            super::cdc_acm::disconnect(number, ControllerType::Xhci);
            #[cfg(target_arch = "x86_64")]
            super::cdc_ecm::disconnect(number, ControllerType::Xhci);
            super::storage::disconnect(number, ControllerType::Xhci);
            super::remove_device(number, ControllerType::Xhci);
        }
        if !enumerate {
            continue;
        }
        if boot {
            delay_ms(100);
        }
        let mut status = rd32(op, off);
        if status & PORTSC_CCS == 0 {
            continue;
        }
        let speed = (status & PORTSC_SPEED_MASK) >> PORTSC_SPEED_SHIFT;
        match link::reset(status, status & PORTSC_PED != 0, speed >= PSI_SUPER, attempts) {
            link::Reset::None => {}
            kind => status = reset_port(op, off, kind == link::Reset::Warm),
        }
        if status & (PORTSC_PR | PORTSC_PED | PORTSC_CCS) != (PORTSC_PED | PORTSC_CCS) {
            crate::serial_println!("  xHCI: port {} reset failed, status {:08x}", number, status);
            XHCI_CTRL.lock().hosts[index].trouble[port as usize] =
                Some(Trouble { reason: "no connection after the reset", step: "reset", hello: "not asked", status });
            continue;
        }
        let mut psi = (status & PORTSC_SPEED_MASK) >> PORTSC_SPEED_SHIFT;
        let path = Path { root: port, ..Path::default() };
        let mut known = None;
        XHCI_CTRL.lock().hosts[index].hello = "not asked";
        if link::greets(psi >= PSI_SUPER, attempts) {
            let mut guard = XHCI_CTRL.lock();
            if let Ok(addr) = guard.spare_address() {
                known = guard.hosts[index].greet(path, psi, addr).ok();
            }
            drop(guard);
            status = reset_port(op, off, false);
            let speed = (status & PORTSC_SPEED_MASK) >> PORTSC_SPEED_SHIFT;
            if speed != psi {
                (psi, known) = (speed, None);
            }
        }
        let result = {
            let mut guard = XHCI_CTRL.lock();
            guard.new_address().and_then(|addr| {
                let dev = guard.hosts[index].attach(path, psi, addr, known)?;
                let host = &mut guard.hosts[index];
                host.ports[port as usize] = RootPort::Bound;
                host.revived[port as usize] = 0;
                host.trouble[port as usize] = None;
                guard.ports[addr as usize] = dev.port;
                Ok(dev)
            })
        };
        // Probes immediately submit control and bulk requests. They must
        // observe the installed slot and acquire XHCI_CTRL themselves.
        match result {
            Ok(dev) => super::register_device(dev),
            Err(err) => {
                let now = rd32(op, off);
                let mut guard = XHCI_CTRL.lock();
                let host = &mut guard.hosts[index];
                let (step, hello) = (host.step, host.hello);
                host.trouble[port as usize] = Some(Trouble { reason: err, step, hello, status: now });
                drop(guard);
                crate::serial_println!("  xHCI: port {} enumeration failed: {} ({}), first {}, status {:08x}",
                    number, err, step, hello, now);
                // It must not stay enabled at address zero.
                if !usb3 && now & PORTSC_PED != 0 {
                    wr32(op, off, PORTSC_PP | PORTSC_PED);
                }
            }
        }
    }
}
