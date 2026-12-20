//! USB CDC-ACM (Abstract Control Model) serial driver.
//!
//! Supports serial interfaces declaring CDC-ACM. Vendor-specific UARTs
//! require their own drivers.
//! Registers as `/dev/ttyUSB{N}` character device via HAL.

use super::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
use crate::memory::{address::PhysAddr, physical, physmap};
fn dma_ptr(addr: u64) -> *mut u8 {
    physmap::phys_to_virt_or_identity(PhysAddr::new(addr))
}
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

// ── CDC-ACM Constants ────────────────────────────

const SET_LINE_CODING: u8 = 0x20;
const SET_CONTROL_LINE_STATE: u8 = 0x22;

// ── Ring Buffer ──────────────────────────────────

const RX_BUF_SIZE: usize = 4096;

struct RxRingBuffer {
    buf: [u8; RX_BUF_SIZE],
    head: usize,
    tail: usize,
}

impl RxRingBuffer {
    const fn new() -> Self {
        RxRingBuffer {
            buf: [0; RX_BUF_SIZE],
            head: 0,
            tail: 0,
        }
    }

    fn push(&mut self, byte: u8) -> bool {
        let next = (self.head + 1) % RX_BUF_SIZE;
        if next == self.tail {
            return false; // full
        }
        self.buf[self.head] = byte;
        self.head = next;
        true
    }

    fn read_into(&mut self, buf: &mut [u8]) -> usize {
        let mut count = 0;
        while count < buf.len() && self.tail != self.head {
            buf[count] = self.buf[self.tail];
            self.tail = (self.tail + 1) % RX_BUF_SIZE;
            count += 1;
        }
        count
    }
}

// ── Device State ─────────────────────────────────

struct CdcAcmDevice {
    usb_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_packet: u16,
    port: u8,
    comm_iface: u8,
    ep_bulk_in: u8,
    ep_bulk_out: u8,
    max_packet_in: u16,
    max_packet_out: u16,
    toggle_in: u8,
    toggle_out: u8,
    bounce_phys: u64,
    rx_ring: RxRingBuffer,
    tty_index: u32,
}

static CDC_ACM_DEVICES: Spinlock<Vec<CdcAcmDevice>> = Spinlock::new(Vec::new());
static NEXT_TTY_INDEX: Spinlock<u32> = Spinlock::new(0);

fn alloc_tty_index() -> u32 {
    let mut idx = NEXT_TTY_INDEX.lock();
    let i = *idx;
    *idx = idx.wrapping_add(1);
    i
}

// ── CDC Control Requests ─────────────────────────

fn set_line_coding(dev: &CdcAcmDevice) -> Result<(), &'static str> {
    // Line coding: 115200 baud, 1 stop bit, no parity, 8 data bits (7 bytes)
    let payload: [u8; 7] = [
        0x00, 0xC2, 0x01, 0x00, // 115200 LE32
        0x00, // 1 stop bit
        0x00, // no parity
        0x08, // 8 data bits
    ];
    let setup = SetupPacket {
        bm_request_type: 0x21, // Host-to-device, Class, Interface
        b_request: SET_LINE_CODING,
        w_value: 0,
        w_index: dev.comm_iface as u16,
        w_length: payload.len() as u16,
    };
    match dev.controller {
        ControllerType::Xhci => super::xhci::class_control_out(dev.usb_addr, &setup, &payload),
        ControllerType::Ohci => super::ohci::class_control_out(
            dev.usb_addr, dev.speed, dev.max_packet, &setup, &payload,
        ),
        _ => Err("CDC-ACM: control OUT not supported"),
    }
}

fn set_control_line_state(dev: &CdcAcmDevice, dtr: bool, rts: bool) -> Result<(), &'static str> {
    let w_value = (dtr as u16) | ((rts as u16) << 1);
    let setup = SetupPacket {
        bm_request_type: 0x21,
        b_request: SET_CONTROL_LINE_STATE,
        w_value,
        w_index: dev.comm_iface as u16,
        w_length: 0,
    };
    super::hid_control_transfer(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.max_packet,
        &setup,
        false,
        0,
    )?;
    Ok(())
}

// ── Read/Write ───────────────────────────────────

/// Read available data from a CDC-ACM device's RX buffer.
pub fn read_data(tty_index: u32, buf: &mut [u8]) -> Result<usize, &'static str> {
    let mut devs = CDC_ACM_DEVICES.lock();
    let dev = devs
        .iter_mut()
        .find(|d| d.tty_index == tty_index)
        .ok_or("CDC-ACM device not found")?;
    Ok(dev.rx_ring.read_into(buf))
}

/// Write data to a CDC-ACM device via bulk OUT.
pub fn write_data(tty_index: u32, data: &[u8]) -> Result<usize, &'static str> {
    let mut devs = CDC_ACM_DEVICES.lock();
    let dev = devs
        .iter_mut()
        .find(|d| d.tty_index == tty_index)
        .ok_or("CDC-ACM device not found")?;

    let to_send = data.len().min(4096);
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), dma_ptr(dev.bounce_phys), to_send);
    }
    super::bulk_transfer(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_bulk_out,
        dev.max_packet_out,
        &mut dev.toggle_out,
        dev.bounce_phys,
        to_send,
    )
}

// ── Probe ────────────────────────────────────────

/// Called when a CDC Communication Interface (class=0x02, subclass=0x02) is detected.
pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    crate::serial_verbose_println!(
        "  CDC-ACM: probing (addr={}, iface={})",
        dev.address,
        iface.number
    );

    // Find the companion Data Interface (class 0x0A)
    let Some(function) = super::cdc_ecm::layout::serial(&dev.config_raw, iface.number) else {
        return false;
    };
    let data_iface =
        match dev.interfaces.iter().find(|i| {
            i.class == 0x0A && i.number == function.data && i.alternate == function.alternate
        }) {
            Some(di) => di,
            None => {
                crate::serial_verbose_println!("  CDC-ACM: no Data Interface (class 0x0A) found");
                return false;
            }
        };

    // Find bulk IN and bulk OUT endpoints on the Data Interface
    let bulk_in = data_iface
        .endpoints
        .iter()
        .find(|ep| (ep.attributes & 0x03) == 2 && (ep.address & 0x80) != 0);
    let bulk_out = data_iface
        .endpoints
        .iter()
        .find(|ep| (ep.attributes & 0x03) == 2 && (ep.address & 0x80) == 0);

    let (ep_in, ep_out) = match (bulk_in, bulk_out) {
        (Some(i), Some(o)) => {
            crate::serial_verbose_println!(
                "  CDC-ACM: bulk IN ep={:#04x} (max={}), bulk OUT ep={:#04x} (max={})",
                i.address,
                i.max_packet_size,
                o.address,
                o.max_packet_size
            );
            (i, o)
        }
        _ => {
            crate::serial_verbose_println!("  CDC-ACM: missing bulk endpoints on Data Interface");
            return false;
        }
    };

    if function.alternate != 0 {
        let setup = SetupPacket {
            bm_request_type: 1,
            b_request: 11,
            w_value: function.alternate.into(),
            w_index: function.data.into(),
            w_length: 0,
        };
        if super::hid_control_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            &setup,
            false,
            0,
        )
        .is_err()
        {
            return false;
        }
    }
    // Allocate DMA bounce buffer
    let bounce_phys = match physical::alloc_frame_low() {
        Some(f) => f.as_u64(),
        None => {
            crate::serial_verbose_println!("  CDC-ACM: failed to allocate DMA page");
            return false;
        }
    };
    unsafe {
        core::ptr::write_bytes(dma_ptr(bounce_phys), 0, 4096);
    }

    let tty_index = alloc_tty_index();

    let acm_dev = CdcAcmDevice {
        usb_addr: dev.address,
        controller: dev.controller,
        speed: dev.speed,
        max_packet: dev.max_packet_size,
        port: dev.port,
        comm_iface: iface.number,
        ep_bulk_in: ep_in.address,
        ep_bulk_out: ep_out.address,
        max_packet_in: ep_in.max_packet_size,
        max_packet_out: ep_out.max_packet_size,
        toggle_in: 0,
        toggle_out: 0,
        bounce_phys,
        rx_ring: RxRingBuffer::new(),
        tty_index,
    };

    // Send initial CDC control requests
    // Only send optional PSTN requests when bmCapabilities advertises
    // them. Unsupported requests could stall EP0 on a composite device.
    if function.line_control {
        if (matches!(dev.controller, ControllerType::Xhci | ControllerType::Ohci)
            && set_line_coding(&acm_dev).is_err())
            || set_control_line_state(&acm_dev, true, true).is_err()
        {
            physical::free_frame(PhysAddr::new(acm_dev.bounce_phys));
            return false;
        }
    }

    crate::serial_verbose_println!("  CDC-ACM: registered as /dev/ttyUSB{}", tty_index);

    // Register as HAL character device
    let path = alloc::format!("/dev/ttyUSB{}", tty_index);
    crate::drivers::hal::register_device(
        &path,
        alloc::boxed::Box::new(CdcAcmHalDriver { tty_index }),
        None,
    );

    CDC_ACM_DEVICES.lock().push(acm_dev);
    true
}

// ── Polling ──────────────────────────────────────

/// Poll all CDC-ACM devices for incoming data on bulk IN.
pub fn poll_all() {
    let mut devs = CDC_ACM_DEVICES.lock();
    for dev in devs.iter_mut() {
        let limit = usize::from(dev.max_packet_in);
        if !(1..=1024).contains(&limit) {
            continue;
        }
        let result = if dev.controller == ControllerType::Xhci {
            let buffer = unsafe { core::slice::from_raw_parts_mut(dma_ptr(dev.bounce_phys), 4096) };
            super::xhci::poll_in(dev.usb_addr, dev.ep_bulk_in, buffer)
        } else if dev.controller == ControllerType::Ohci {
            let buffer = unsafe { core::slice::from_raw_parts_mut(dma_ptr(dev.bounce_phys), limit) };
            super::ohci::poll_in(dev.usb_addr, dev.speed, dev.ep_bulk_in, dev.max_packet_in,
                &mut dev.toggle_in, buffer, false)
        } else {
            super::bulk_transfer(
                dev.usb_addr,
                dev.controller,
                dev.speed,
                dev.ep_bulk_in,
                dev.max_packet_in,
                &mut dev.toggle_in,
                dev.bounce_phys,
                limit,
            )
        };
        if let Ok(n @ 1..=4096) = result {
            let bytes = unsafe { core::slice::from_raw_parts(dma_ptr(dev.bounce_phys), n) };
            for &byte in bytes {
                dev.rx_ring.push(byte);
            }
        }
    }
}

/// Disconnect handler for hot-unplug.
pub fn disconnect(port: u8, controller: ControllerType) {
    let mut devs = CDC_ACM_DEVICES.lock();
    while let Some(idx) = devs
        .iter()
        .position(|d| d.port == port && d.controller == controller)
    {
        let dev = devs.remove(idx);
        physical::free_frame(PhysAddr::new(dev.bounce_phys));
        crate::serial_verbose_println!("  CDC-ACM: /dev/ttyUSB{} removed", dev.tty_index);
    }
}

// ── HAL Integration ──────────────────────────────

use crate::drivers::hal::{Driver, DriverError, DriverType};

struct CdcAcmHalDriver {
    tty_index: u32,
}

impl Driver for CdcAcmHalDriver {
    fn name(&self) -> &str {
        "USB CDC-ACM Serial"
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Char
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }

    fn read(&self, _offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
        read_data(self.tty_index, buf).map_err(|_| DriverError::IoError)
    }

    fn write(&self, _offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
        write_data(self.tty_index, buf).map_err(|_| DriverError::IoError)
    }

    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}
