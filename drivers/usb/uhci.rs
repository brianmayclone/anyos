//! UHCI (Universal Host Controller Interface) driver — USB 1.x.
//!
//! I/O port based controller. Uses BAR4 for register access.
//! Frame list (1024 entries) provides 1ms scheduling granularity.
//! QH/TD structures in DMA memory, reached through the physical map.

mod control;
mod hci;
mod interrupt;
pub(crate) use hci::Pipes;

use super::ohci::wait;
use super::roots::{self, Hosts, Sockets};
use super::silence::{retire, silence};
use super::*;
use crate::arch::x86::pit::delay_ms;
use crate::arch::x86::port::{inl, inw, outl, outw};
use crate::drivers::pci::{pci_config_read32, pci_config_write32, PciDevice};
use crate::memory::physical;
use crate::sync::mutex::Mutex;

// ── UHCI I/O Registers (offsets from BAR4) ───────

const REG_USBCMD: u16 = 0x00;
const REG_USBSTS: u16 = 0x02;
const REG_USBINTR: u16 = 0x04;
const REG_FRNUM: u16 = 0x06;
const REG_FRBASEADD: u16 = 0x08;
const REG_PORTSC1: u16 = 0x10;
const REG_PORTSC2: u16 = 0x12;

// USBCMD bits
const CMD_RUN: u16 = 1 << 0;
const CMD_HCRESET: u16 = 1 << 1;
const CMD_GRESET: u16 = 1 << 2;
const CMD_MAXP: u16 = 1 << 7; // Max packet = 64 bytes

// USBSTS bits
const STS_HALTED: u16 = 1 << 5;
const STS_INT: u16 = 1 << 0;
const STS_ERR_INT: u16 = 1 << 1;

// PORTSC bits
const PORT_CCS: u16 = 1 << 0; // Current Connect Status
const PORT_CSC: u16 = 1 << 1; // Connect Status Change
const PORT_PE: u16 = 1 << 2; // Port Enabled
const PORT_PEC: u16 = 1 << 3; // Port Enable Change
const PORT_PR: u16 = 1 << 9; // Port Reset
const PORT_LSDA: u16 = 1 << 8; // Low-Speed Device Attached

// TD ctrl_status bits
const TD_ACTIVE: u32 = 1 << 23;
const TD_IOC: u32 = 1 << 24;
const TD_LOW_SPEED: u32 = 1 << 26;
const TD_SPD: u32 = 1 << 29;
const TD_ERR_MASK: u32 = 0x007E_0000; // error bits 22-17

// Link pointer flags
const LP_TERMINATE: u32 = 1 << 0;
const LP_QH: u32 = 1 << 1;
const LP_DEPTH: u32 = 1 << 2; // Depth-first: process linked TD in same frame

// ── DMA Structures ──────────────────────────────

/// UHCI Transfer Descriptor (32 bytes).
#[repr(C)]
struct UhciTd {
    link_ptr: u32,
    ctrl_status: u32,
    token: u32,
    buffer_ptr: u32,
    _sw: [u32; 4], // pad to 32 bytes
}

/// UHCI Queue Head (16 bytes).
#[repr(C)]
struct UhciQh {
    head_link: u32,
    element_link: u32,
    _sw: [u32; 2], // pad to 16 bytes
}

// ── Controller State ────────────────────────────

#[derive(Clone, Copy)]
struct UhciController {
    io_base: u16,
    bdf: [u8; 3],
    /// It did not let go of a transfer and was switched off.
    broken: bool,
    frame_list_phys: u64,
    qh_phys: u64,
    td_pool_phys: u64,
    data_buf_phys: u64,
    interrupt: interrupt::Slots,
}

static HOSTS: Hosts<Mutex<UhciController>> = Hosts::new();

impl UhciController {
    /// Take the transfer out. True if it was out already.
    fn park(&self) -> bool {
        unsafe {
            let link = &raw mut (*crate::memory::physmap::ptr::<UhciQh>(self.qh_phys)).element_link;
            let before = core::ptr::read_volatile(link);
            core::ptr::write_volatile(link, LP_TERMINATE);
            before == LP_TERMINATE
        }
    }
    /// Give up a transfer that has not ended. Its buffer goes back to the
    /// caller, so the controller must be done with it.
    fn give_up(&mut self) {
        let io = self.io_base;
        let frame = || {
            let now = reg_read16(io, REG_FRNUM);
            wait(10, || reg_read16(io, REG_FRNUM) != now)
        };
        if retire(|| self.park(), frame) {
            return;
        }
        self.broken = true;
        let how = silence(
            || {
                reg_write16(io, REG_USBCMD, 0);
                wait(20, || reg_read16(io, REG_USBSTS) & STS_HALTED != 0)
            },
            || {
                reg_write16(io, REG_USBCMD, CMD_HCRESET);
                wait(20, || reg_read16(io, REG_USBCMD) & CMD_HCRESET == 0)
            },
            || cut_off(self.bdf),
        );
        crate::serial_println!("  UHCI: the controller no longer answers, {:?}", how);
    }
}

/// The poll thread is the sole owner of these asynchronous queues.
pub(crate) fn bluetooth_pipes(address: u8) -> Option<Pipes> {
    let host = HOSTS.of(address)?;
    let ctrl = host.try_lock()?;
    Some(Pipes::new(ctrl.qh_phys, ctrl.data_buf_phys))
}

fn reg_read16(base: u16, offset: u16) -> u16 {
    unsafe { inw(base + offset) }
}

fn reg_write16(base: u16, offset: u16, val: u16) {
    unsafe { outw(base + offset, val) }
}

fn reg_read32(base: u16, offset: u16) -> u32 {
    unsafe { inl(base + offset) }
}

fn reg_write32(base: u16, offset: u16, val: u32) {
    unsafe { outl(base + offset, val) }
}

// ── Token Builder ───────────────────────────────

fn make_token(pid: u8, dev_addr: u8, endpoint: u8, toggle: u8, max_len: u16) -> u32 {
    let max_len_field = if max_len == 0 {
        0x7FF
    } else {
        (max_len - 1) as u32 & 0x7FF
    };
    (max_len_field << 21)
        | ((toggle as u32 & 1) << 19)
        | ((endpoint as u32 & 0xF) << 15)
        | ((dev_addr as u32 & 0x7F) << 8)
        | (pid as u32)
}

// ── Control Transfer ────────────────────────────

/// Execute a control transfer. Returns number of bytes received in `data_buf`.
fn control_transfer(
    ctrl: &mut UhciController,
    dev_addr: u8,
    speed: UsbSpeed,
    setup: &SetupPacket,
    data_in: bool,
    data_len: u16,
    max_packet: u16,
) -> Result<usize, &'static str> {
    if ctrl.broken {
        return Err("UHCI offline");
    }
    let td_base = ctrl.td_pool_phys;
    let data_buf = ctrl.data_buf_phys;

    // Keep the 120-entry TD pool bounded and leave the upper half of the
    // data page to the independent asynchronous control queue.
    if !matches!(max_packet, 8 | 16 | 32 | 64)
        || data_len.div_ceil(max_packet) > 118
        || 64 + data_len as u64 > hci::COMMAND_TD
    {
        return Err("invalid UHCI control transfer size");
    }
    let active = match speed {
        UsbSpeed::Low => TD_ACTIVE | TD_LOW_SPEED,
        _ => TD_ACTIVE,
    };
    // TD 0 = Setup, TD 1..N = Data, TD N+1 = Status

    let setup_bytes: [u8; 8] = unsafe { core::mem::transmute_copy(setup) };

    // Copy setup packet to data buffer (first 8 bytes)
    let setup_buf_phys = data_buf;
    unsafe {
        let ptr = crate::memory::physmap::ptr::<[u8; 8]>(setup_buf_phys);
        core::ptr::write_volatile(ptr, setup_bytes);
    }

    // Data buffer starts at offset 64
    let data_phys = data_buf + 64;

    // If data_out, copy data is handled by caller before calling this function
    // For data_in, we'll read after transfer completes

    // Clear any pending status bits before starting
    reg_write16(ctrl.io_base, REG_USBSTS, 0xFFFF);

    let mut td_count = 0u32;

    // Setup TD
    let setup_td = td_base;
    let next_td_phys = td_base + 32;
    unsafe {
        let td = crate::memory::physmap::ptr::<UhciTd>(setup_td);
        (*td).link_ptr = next_td_phys as u32 | LP_DEPTH;
        (*td).ctrl_status = active | (3 << 27); // Active, 3 error retries
        (*td).token = make_token(PID_SETUP, dev_addr, 0, 0, 8);
        (*td).buffer_ptr = setup_buf_phys as u32;
    }
    td_count += 1;

    // Data TDs
    let mut remaining = data_len;
    let mut offset = 0u16;
    let mut toggle = 1u8;
    let pid = if data_in { PID_IN } else { PID_OUT };

    while remaining > 0 {
        let chunk = remaining.min(max_packet);
        let this_td = td_base + (td_count as u64) * 32;
        let next = if remaining <= chunk {
            td_base + ((td_count + 1) as u64) * 32 // status TD
        } else {
            td_base + ((td_count + 1) as u64) * 32
        };

        unsafe {
            let td = crate::memory::physmap::ptr::<UhciTd>(this_td);
            (*td).link_ptr = next as u32 | LP_DEPTH;
            (*td).ctrl_status = active | (3 << 27);
            if data_in {
                (*td).ctrl_status |= TD_SPD;
            }
            (*td).token = make_token(pid, dev_addr, 0, toggle, chunk);
            (*td).buffer_ptr = (data_phys + offset as u64) as u32;
        }

        toggle ^= 1;
        offset += chunk;
        remaining -= chunk;
        td_count += 1;
    }

    // Status TD: PID is opposite of data direction.
    // For IN transfers (data_in=true): status = OUT
    // For OUT transfers (data_in=false) or no-data (SET_ADDRESS): status = IN
    let status_pid = if data_in { PID_OUT } else { PID_IN };
    let status_td = td_base + (td_count as u64) * 32;
    unsafe {
        let td = crate::memory::physmap::ptr::<UhciTd>(status_td);
        (*td).link_ptr = LP_TERMINATE;
        (*td).ctrl_status = active | TD_IOC | (3 << 27);
        (*td).token = make_token(status_pid, dev_addr, 0, 1, 0); // zero-length status
        (*td).buffer_ptr = 0;
    }

    // Point QH to first TD
    unsafe {
        let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
        (*qh).element_link = setup_td as u32;
    }

    // Wait for completion (poll status TD)
    let timeout = 500u32; // ms
    let start = crate::arch::x86::pit::get_ticks();
    let status_of = |td: u64| unsafe {
        core::ptr::read_volatile(&raw const (*crate::memory::physmap::ptr::<UhciTd>(td)).ctrl_status)
    };
    let mut total = None;

    loop {
        if total.is_none() {
            let sizes = (0..data_len).step_by(max_packet.into()).map(|at| (data_len - at).min(max_packet));
            let data = sizes.zip(1..).map(|(size, i)| (status_of(td_base + i * 32), size));
            match control::stage(status_of(setup_td), data) {
                control::Stage::Busy => {}
                control::Stage::Failed => {
                    ctrl.park();
                    return Err("USB transfer error");
                }
                control::Stage::Whole(n) => total = Some(n),
                control::Stage::Short(n) => {
                    // The queue stands still, so it may be moved on.
                    unsafe {
                        let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
                        core::ptr::write_volatile(&raw mut (*qh).element_link, status_td as u32);
                    }
                    total = Some(n);
                }
            }
        }
        let status_ctrl = status_of(status_td);
        if total.is_some() && status_ctrl & TD_ACTIVE == 0 {
            // Check for errors
            if status_ctrl & TD_ERR_MASK & !TD_NAK != 0 {
                ctrl.park();
                return Err("USB transfer error");
            }
            break;
        }

        if crate::arch::x86::pit::get_ticks().wrapping_sub(start) > timeout {
            ctrl.give_up();
            return Err("USB transfer timeout");
        }

        core::hint::spin_loop();
    }

    // Deactivate QH
    unsafe {
        let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
        (*qh).element_link = LP_TERMINATE;
    }

    Ok(total.unwrap_or(0))
}

/// Read data from data buffer after a control transfer.
fn read_transfer_data(ctrl: &UhciController, buf: &mut [u8], len: usize) {
    let data_phys = ctrl.data_buf_phys + 64;
    let to_copy = len.min(buf.len());
    unsafe {
        let src = crate::memory::physmap::ptr::<u8>(data_phys);
        core::ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), to_copy);
    }
}

// ── Bulk Transfer ───────────────────────────────

/// Execute a bulk transfer on a non-zero endpoint.
/// `endpoint`: endpoint address (bit 7 = direction: 0x80=IN, 0x00=OUT)
/// `toggle`: pointer to caller's data toggle state (0 or 1), updated on return
/// `data_phys`: physical address of DMA-accessible buffer
/// `len`: number of bytes to transfer
/// Returns number of bytes actually transferred.
fn bulk_transfer_inner(
    ctrl: &mut UhciController,
    dev_addr: u8,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> Result<usize, &'static str> {
    if len == 0 {
        return Ok(0);
    }
    if ctrl.broken {
        return Err("UHCI offline");
    }
    let max_pkt = (max_packet as usize).max(1);

    let td_base = ctrl.td_pool_phys;
    let ep_num = endpoint & 0x0F;
    let is_in = (endpoint & 0x80) != 0;
    let pid = if is_in { PID_IN } else { PID_OUT };

    // Max TDs we can fit: (4096 - 256) / 32 = 120
    let max_tds: usize = 120;
    let num_tds = ((len + max_pkt - 1) / max_pkt).min(max_tds);
    let transfer_len = (num_tds * max_pkt).min(len);

    // Clear pending status
    reg_write16(ctrl.io_base, REG_USBSTS, 0xFFFF);

    // Build TD chain
    for i in 0..num_tds {
        let this_td = td_base + (i as u64) * 32;
        let offset = i * max_pkt;
        let chunk = if i == num_tds - 1 {
            len - offset // last TD gets exact remaining bytes
        } else {
            max_pkt
        };
        let chunk = chunk.min(max_pkt);

        let next_link = if i + 1 < num_tds {
            (td_base + ((i + 1) as u64) * 32) as u32 | LP_DEPTH
        } else {
            LP_TERMINATE
        };

        let mut status = TD_ACTIVE | (3 << 27); // 3 error retries
        if is_in {
            status |= TD_SPD;
        } // short packet detect for IN
        if i + 1 == num_tds {
            status |= TD_IOC;
        } // interrupt on last TD

        unsafe {
            let td = crate::memory::physmap::ptr::<UhciTd>(this_td);
            (*td).link_ptr = next_link;
            (*td).ctrl_status = status;
            (*td).token = make_token(pid, dev_addr, ep_num, *toggle, chunk as u16);
            (*td).buffer_ptr = (data_phys + offset as u64) as u32;
        }
        *toggle ^= 1;
    }

    // Point QH to first TD
    unsafe {
        let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
        (*qh).element_link = td_base as u32;
    }

    // Poll last TD for completion
    let last_td = td_base + ((num_tds - 1) as u64) * 32;
    let timeout = 5000u32; // 5 seconds (USB storage can be slow)
    let start = crate::arch::x86::pit::get_ticks();

    loop {
        let status = unsafe {
            let td = crate::memory::physmap::ptr::<UhciTd>(last_td);
            core::ptr::read_volatile(&(*td).ctrl_status)
        };

        if status & TD_ACTIVE == 0 {
            if status & TD_ERR_MASK != 0 {
                // Deactivate QH
                unsafe {
                    let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
                    (*qh).element_link = LP_TERMINATE;
                }
                return Err("USB bulk transfer error");
            }
            break;
        }

        // Check for short packet on earlier TDs (IN only) — host may have stopped early
        if is_in {
            let qh_elem = unsafe {
                let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
                core::ptr::read_volatile(&(*qh).element_link)
            };
            if qh_elem & LP_TERMINATE != 0 {
                break; // QH stopped processing — short packet terminated the chain
            }
        }

        if crate::arch::x86::pit::get_ticks().wrapping_sub(start) > timeout {
            ctrl.give_up();
            return Err("USB bulk transfer timeout");
        }

        core::hint::spin_loop();
    }

    // Deactivate QH
    unsafe {
        let qh = crate::memory::physmap::ptr::<UhciQh>(ctrl.qh_phys);
        (*qh).element_link = LP_TERMINATE;
    }

    // Calculate actual bytes transferred from TD actual-length fields
    let mut total = 0usize;
    for i in 0..num_tds {
        let td_phys = td_base + (i as u64) * 32;
        let ctrl_status = unsafe {
            let td = crate::memory::physmap::ptr::<UhciTd>(td_phys);
            core::ptr::read_volatile(&(*td).ctrl_status)
        };
        if ctrl_status & TD_ACTIVE != 0 {
            break; // This TD and all following were not executed
        }
        let actual = ((ctrl_status + 1) & 0x7FF) as usize;
        total += actual;
        // Short packet: device sent less than max_packet — stop counting
        if actual < max_pkt {
            break;
        }
    }

    Ok(total)
}

/// Public bulk transfer. Locks the controller internally.
pub fn bulk_transfer(
    dev_addr: u8,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> Result<usize, &'static str> {
    let host = HOSTS.of(dev_addr).ok_or("UHCI not initialized")?;
    let mut ctrl = host.lock();
    bulk_transfer_inner(&mut ctrl, dev_addr, endpoint, max_packet, toggle, data_phys, len)
}

fn reset_port(io_base: u16, port_reg: u16) -> bool {
    // Set port reset
    let val = reg_read16(io_base, port_reg);
    reg_write16(io_base, port_reg, val | PORT_PR);
    delay_ms(50);

    // Clear port reset
    let val = reg_read16(io_base, port_reg);
    reg_write16(io_base, port_reg, val & !PORT_PR);
    delay_ms(10);

    // The reset itself can look like a change.
    let val = reg_read16(io_base, port_reg);
    reg_write16(io_base, port_reg, val | PORT_CSC | PORT_PEC);

    // Enable port
    let val = reg_read16(io_base, port_reg);
    if val & PORT_PE == 0 {
        reg_write16(io_base, port_reg, val | PORT_PE);
        delay_ms(10);
    }

    let val = reg_read16(io_base, port_reg);
    val & PORT_PE != 0
}

impl Sockets for Mutex<UhciController> {
    fn look(&self, port: u8) -> Option<(bool, bool)> {
        let (io_base, broken) = {
            let h = self.lock();
            (h.io_base, h.broken)
        };
        if broken {
            // Its devices are gone.
            return Some((false, false));
        }
        let register = REG_PORTSC1 + 2 * u16::from(port);
        let status = reg_read16(io_base, register);
        if status & (PORT_CSC | PORT_PEC) != 0 {
            reg_write16(io_base, register, status);
        }
        Some((status & PORT_CCS != 0, status & PORT_CSC != 0))
    }
    fn reset(&self, port: u8) -> Option<UsbSpeed> {
        let (io_base, register) = (self.lock().io_base, REG_PORTSC1 + 2 * u16::from(port));
        if !reset_port(io_base, register) {
            return None;
        }
        let low = reg_read16(io_base, register) & PORT_LSDA != 0;
        Some(if low { UsbSpeed::Low } else { UsbSpeed::Full })
    }
    fn disable(&self, port: u8) {
        let (io_base, register) = (self.lock().io_base, REG_PORTSC1 + 2 * u16::from(port));
        let status = reg_read16(io_base, register);
        reg_write16(io_base, register, status & !(PORT_PE | PORT_CSC | PORT_PEC));
    }
}

// ── Controller Init ─────────────────────────────

pub fn init_controller(pci: &PciDevice) -> bool {
    // BAR4 = I/O base for UHCI
    let bar4 = pci.bars[4];
    if bar4 == 0 {
        crate::serial_verbose_println!("  UHCI: BAR4 is zero, cannot initialize");
        return false;
    }
    let io_base = (bar4 & 0xFFFC) as u16;
    if HOSTS.any(|h| h.lock().io_base == io_base) {
        return true;
    }

    crate::serial_verbose_println!(
        "  UHCI: controller at I/O {:#06x}, IRQ {}",
        io_base,
        pci.interrupt_line
    );

    // Enable bus mastering + I/O space
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x05);

    // Disable BIOS legacy support (PCI config offset 0xC0 = LEGSUP)
    pci_config_write32(pci.bus, pci.device, pci.function, 0xC0, 0x8F00);

    // Stop controller
    reg_write16(io_base, REG_USBCMD, 0);
    delay_ms(1);

    // Wait for halt
    for _ in 0..100 {
        if reg_read16(io_base, REG_USBSTS) & STS_HALTED != 0 {
            break;
        }
        delay_ms(1);
    }

    // Global reset
    reg_write16(io_base, REG_USBCMD, CMD_GRESET);
    delay_ms(50);
    reg_write16(io_base, REG_USBCMD, 0);
    delay_ms(10);

    // HC reset
    reg_write16(io_base, REG_USBCMD, CMD_HCRESET);
    for _ in 0..100 {
        if reg_read16(io_base, REG_USBCMD) & CMD_HCRESET == 0 {
            break;
        }
        delay_ms(1);
    }

    // Clear status
    reg_write16(io_base, REG_USBSTS, 0xFFFF);

    // Allocate frame list (1 page = 4 KiB = 1024 entries)
    let frame_list_phys = match physical::alloc_contiguous(1) {
        Some(p) => p.as_u64(),
        None => {
            crate::serial_verbose_println!("  UHCI: failed to allocate frame list");
            return false;
        }
    };

    // Allocate QH + TD pool (1 page for QH + TDs)
    let qh_page_phys = match physical::alloc_contiguous(1) {
        Some(p) => p.as_u64(),
        None => {
            crate::serial_verbose_println!("  UHCI: failed to allocate QH/TD pool");
            return false;
        }
    };

    // Allocate data buffer (1 page)
    let data_buf_phys = match physical::alloc_contiguous(1) {
        Some(p) => p.as_u64(),
        None => {
            crate::serial_verbose_println!("  UHCI: failed to allocate data buffer");
            return false;
        }
    };

    let Some(interrupt_page) = physical::alloc_contiguous(1) else {
        crate::serial_verbose_println!("  UHCI: failed to allocate interrupt queues");
        return false;
    };
    let interrupt = unsafe { interrupt::Slots::new(interrupt_page.as_u64()) };

    // QH at start of page, TDs at +256
    let qh_phys = qh_page_phys;
    let td_pool_phys = qh_page_phys + 256;

    // Initialize QH
    unsafe {
        let qh = crate::memory::physmap::ptr::<UhciQh>(qh_phys);
        (*qh).element_link = LP_TERMINATE;
        Pipes::new(qh_phys, data_buf_phys).initialize(interrupt.link());
    }

    // Initialize frame list: all entries point to QH
    unsafe {
        let fl = crate::memory::physmap::ptr::<u32>(frame_list_phys);
        for i in 0..1024 {
            *fl.add(i) = (qh_phys as u32) | LP_QH;
        }
    }

    // Zero data buffer
    unsafe {
        let ptr = crate::memory::physmap::ptr::<u8>(data_buf_phys);
        core::ptr::write_bytes(ptr, 0, 4096);
    }

    // Set frame list base
    reg_write32(io_base, REG_FRBASEADD, frame_list_phys as u32);

    // Set frame number to 0
    reg_write16(io_base, REG_FRNUM, 0);

    // Disable interrupts (we poll)
    reg_write16(io_base, REG_USBINTR, 0);

    // Start controller: run + max packet 64
    reg_write16(io_base, REG_USBCMD, CMD_RUN | CMD_MAXP);

    // Wait for controller to start
    delay_ms(10);

    let sts = reg_read16(io_base, REG_USBSTS);
    if sts & STS_HALTED != 0 {
        crate::serial_verbose_println!("  UHCI: controller failed to start (STS={:#06x})", sts);
        return false;
    }

    crate::serial_verbose_println!("  UHCI: controller running");

    let ctrl = UhciController {
        io_base,
        bdf: [pci.bus, pci.device, pci.function],
        broken: false,
        frame_list_phys,
        qh_phys,
        td_pool_phys,
        data_buf_phys,
        interrupt,
    };
    roots::add(ControllerType::Uhci, HOSTS.add(Mutex::new(ctrl)), 2) && {
        poll_ports();
        true
    }
}

/// Poll UHCI ports for hot-plug events. Called periodically from the USB poll thread.
pub fn poll_ports() {
    roots::poll(ControllerType::Uhci, &HOSTS);
}

// ── NAK bit (not a real error — device has no data yet) ────────────
const TD_NAK: u32 = 1 << 19;

/// Look for data of an interrupt IN endpoint. Returns `Ok(n)` with the number
/// of bytes received, or `Ok(0)` if the device had none since the last call.
/// The endpoint stays queued in between, so this never waits.
/// The caller must track and provide the `data_toggle`.
pub fn interrupt_in_transfer(
    dev_addr: u8,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    buf_out: &mut [u8],
) -> Result<usize, &'static str> {
    let host = HOSTS.of(dev_addr).ok_or("UHCI not initialized")?;
    let Some(mut ctrl) = host.try_lock() else { return Ok(0) };
    if ctrl.broken {
        return Err("UHCI offline");
    }
    let now = crate::arch::x86::pit::get_ticks();
    let low = speed == UsbSpeed::Low;
    ctrl.interrupt.poll(now, dev_addr, low, endpoint, max_packet, toggle, buf_out)
}

/// Public control transfer for HID polling. Locks the controller internally.
/// Returns the data read from the device on success.
pub fn hid_control_transfer(
    dev_addr: u8,
    speed: UsbSpeed,
    setup: &SetupPacket,
    data_in: bool,
    data_len: u16,
    max_packet: u16,
) -> Result<alloc::vec::Vec<u8>, &'static str> {
    let host = HOSTS.of(dev_addr).ok_or("UHCI not initialized")?;
    let mut ctrl = host.lock();
    let bytes = control_transfer(&mut ctrl, dev_addr, speed, setup, data_in, data_len, max_packet)?;
    if data_in && bytes > 0 {
        let mut buf = alloc::vec![0u8; bytes];
        read_transfer_data(&ctrl, &mut buf, bytes);
        Ok(buf)
    } else {
        Ok(alloc::vec::Vec::new())
    }
}
