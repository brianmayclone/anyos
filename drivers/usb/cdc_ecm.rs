//! USB CDC-ECM (Ethernet Networking Control Model) driver.
//!
//! Supports USB Ethernet adapters using Communication Device Class with
//! ECM subclass (class 0x02, subclass 0x06). Registers as a `NetworkDriver`
//! so the network stack can transmit/receive Ethernet frames.

use super::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
pub(super) mod layout;
use crate::memory::{address::PhysAddr, physical, physmap};

fn dma_ptr(phys: u64) -> *mut u8 {
    physmap::phys_to_virt_or_identity(PhysAddr::new(phys))
}
use crate::sync::spinlock::Spinlock;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

// ── CDC-ECM Constants ──────────────────────────────

/// SET_ETHERNET_PACKET_FILTER — CDC class request.
const SET_ETHERNET_PACKET_FILTER: u8 = 0x43;

/// Packet filter bits (USB CDC spec Table 62).
const PACKET_TYPE_ALL_MULTICAST: u16 = 0x02;
const PACKET_TYPE_DIRECTED: u16 = 0x04;
const PACKET_TYPE_BROADCAST: u16 = 0x08;

// ── Device State ─────────────────────────────────

const MAX_RX_QUEUE: usize = 64;
const DRIVER: &str = "USB CDC-ECM Ethernet";

struct CdcEcmDevice {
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
    rx_bounce_phys: u64,
    tx_bounce_phys: u64,
    mac: [u8; 6],
    rx_queue: VecDeque<Vec<u8>>,
}

static CDC_ECM_DEVICES: Spinlock<Vec<CdcEcmDevice>> = Spinlock::new(Vec::new());

// ── Config Descriptor Parsing ───────────────────

/// Parse a 12-character hex MAC string ("AABBCCDDEEFF") into [u8; 6].
fn parse_mac_string(s: &str) -> Option<[u8; 6]> {
    if s.len() != 12 {
        return None;
    }
    let mut mac = [0u8; 6];
    let bytes = s.as_bytes();
    for i in 0..6 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        mac[i] = (hi << 4) | lo;
    }
    Some(mac)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

// ── Probe ────────────────────────────────────────

/// Called when a CDC Communication Interface (class=0x02, subclass=0x06) is detected.
pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    crate::serial_verbose_println!(
        "  CDC-ECM: probing (addr={}, iface={})",
        dev.address,
        iface.number
    );

    let Some(function) = layout::select(&dev.config_raw, iface.number) else {
        return false;
    };
    let mac_str_idx = function.mac_index;
    // 2. Read MAC address string descriptor
    let mac = match super::get_string_descriptor(
        dev.address,
        dev.controller,
        dev.speed,
        dev.max_packet_size,
        mac_str_idx,
    ) {
        Ok(s) => match parse_mac_string(&s) {
            Some(m) => {
                crate::serial_verbose_println!(
                    "  CDC-ECM: MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                    m[0],
                    m[1],
                    m[2],
                    m[3],
                    m[4],
                    m[5]
                );
                m
            }
            None => {
                crate::serial_verbose_println!("  CDC-ECM: bad MAC string '{}'", s);
                return false;
            }
        },
        Err(e) => {
            crate::serial_verbose_println!("  CDC-ECM: failed to read MAC string: {}", e);
            return false;
        }
    };

    // 3. Find the companion Data Interface (class 0x0A)
    let data_iface =
        match dev.interfaces.iter().find(|i| {
            i.class == 0x0A && i.number == function.data && i.alternate == function.alternate
        }) {
            Some(di) => di,
            None => {
                crate::serial_verbose_println!("  CDC-ECM: no Data Interface (class 0x0A) found");
                return false;
            }
        };

    // 4. Find bulk IN and bulk OUT endpoints on the Data Interface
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
                "  CDC-ECM: bulk IN ep={:#04x} (max={}), bulk OUT ep={:#04x} (max={})",
                i.address,
                i.max_packet_size,
                o.address,
                o.max_packet_size
            );
            (i, o)
        }
        _ => {
            crate::serial_verbose_println!("  CDC-ECM: missing bulk endpoints on Data Interface");
            return false;
        }
    };

    if mac == [0; 6] || mac[0] & 1 != 0 {
        return false;
    }
    if function.alternate != 0 {
        let request = SetupPacket {
            bm_request_type: 1,
            b_request: 11, // SET_INTERFACE
            w_value: function.alternate.into(),
            w_index: function.data.into(),
            w_length: 0,
        };
        if super::hid_control_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            &request,
            false,
            0,
        )
        .is_err()
        {
            return false;
        }
    }
    // 5. Allocate two DMA bounce pages (RX and TX)
    let rx_bounce_phys = match physical::alloc_frame_low() {
        Some(f) => f.as_u64(),
        None => {
            crate::serial_verbose_println!("  CDC-ECM: failed to allocate RX DMA page");
            return false;
        }
    };
    let tx_bounce_phys = match physical::alloc_frame_low() {
        Some(f) => f.as_u64(),
        None => {
            physical::free_frame(PhysAddr::new(rx_bounce_phys));
            crate::serial_verbose_println!("  CDC-ECM: failed to allocate TX DMA page");
            return false;
        }
    };
    unsafe {
        core::ptr::write_bytes(dma_ptr(rx_bounce_phys), 0, 4096);
        core::ptr::write_bytes(dma_ptr(tx_bounce_phys), 0, 4096);
    }

    // 6. SET_ETHERNET_PACKET_FILTER — enable directed + broadcast
    let setup = SetupPacket {
        bm_request_type: 0x21, // Host-to-device, Class, Interface
        b_request: SET_ETHERNET_PACKET_FILTER,
        w_value: PACKET_TYPE_DIRECTED | PACKET_TYPE_BROADCAST | PACKET_TYPE_ALL_MULTICAST,
        w_index: iface.number as u16,
        w_length: 0,
    };
    let _ = super::hid_control_transfer(
        dev.address,
        dev.controller,
        dev.speed,
        dev.max_packet_size,
        &setup,
        false,
        0,
    );

    let ecm_dev = CdcEcmDevice {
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
        rx_bounce_phys,
        tx_bounce_phys,
        mac,
        rx_queue: VecDeque::new(),
    };

    crate::serial_verbose_println!("  CDC-ECM: registered USB Ethernet (addr={})", dev.address);

    CDC_ECM_DEVICES.lock().push(ecm_dev);

    // 7. Register as NetworkDriver (if no other driver is registered)
    if !crate::drivers::network::is_available() {
        crate::drivers::network::register(alloc::boxed::Box::new(CdcEcmNetworkDriver));
    } else {
        crate::serial_verbose_println!("  CDC-ECM: NetworkDriver already registered, skipping");
    }
    true
}

// ── Transmit / Receive ──────────────────────────

/// Transmit an Ethernet frame via the first CDC-ECM device.
fn ecm_transmit(data: &[u8]) -> bool {
    let mut devs = CDC_ECM_DEVICES.lock();
    let dev = match devs.first_mut() {
        Some(d) => d,
        None => return false,
    };

    let to_send = data.len();
    if !(14..=4096).contains(&to_send) {
        return false;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), dma_ptr(dev.tx_bounce_phys), to_send);
    }
    super::bulk_transfer(
        dev.usb_addr,
        dev.controller,
        dev.speed,
        dev.ep_bulk_out,
        dev.max_packet_out,
        &mut dev.toggle_out,
        dev.tx_bounce_phys,
        to_send,
    )
    .is_ok_and(|n| n == to_send)
}

/// Receive the next queued Ethernet frame (called from net::poll integration).
pub fn recv_packet() -> Option<Vec<u8>> {
    if !crate::drivers::network::is_primary_driver(DRIVER) {
        return None;
    }
    CDC_ECM_DEVICES.lock().first_mut()?.rx_queue.pop_front()
}

/// Get the MAC address of the first CDC-ECM device.
fn ecm_get_mac() -> [u8; 6] {
    let devs = CDC_ECM_DEVICES.lock();
    devs.first().map(|d| d.mac).unwrap_or([0; 6])
}

// ── Polling ──────────────────────────────────────

/// Only the first ECM function supplies both RX and TX to the network
/// stack. Do not mix frames from other USB ports into a PCI adapter.
pub fn poll_all() {
    if !crate::drivers::network::is_primary_driver(DRIVER) {
        return;
    }
    let mut devs = CDC_ECM_DEVICES.lock();
    if let Some(dev) = devs.first_mut() {
        // Try to receive up to one frame per poll cycle
        let rx = unsafe { core::slice::from_raw_parts_mut(dma_ptr(dev.rx_bounce_phys), 4096) };
        let transfer = if dev.controller == ControllerType::Xhci {
            super::xhci::poll_in(dev.usb_addr, dev.ep_bulk_in, rx)
        } else if dev.controller == ControllerType::Ohci {
            super::ohci::poll_in(dev.usb_addr, dev.speed, dev.ep_bulk_in, dev.max_packet_in,
                &mut dev.toggle_in, rx, false)
        } else {
            super::bulk_transfer(
                dev.usb_addr,
                dev.controller,
                dev.speed,
                dev.ep_bulk_in,
                dev.max_packet_in,
                &mut dev.toggle_in,
                dev.rx_bounce_phys,
                4096,
            )
        };
        if let Ok(n @ 14..=4096) = transfer {
            if dev.rx_queue.len() < MAX_RX_QUEUE {
                dev.rx_queue.push_back(rx[..n].to_vec());
            }
        }
    }
}

/// Disconnect handler for hot-unplug.
pub fn disconnect(port: u8, controller: ControllerType) {
    let mut devs = CDC_ECM_DEVICES.lock();
    while let Some(idx) = devs
        .iter()
        .position(|d| d.port == port && d.controller == controller)
    {
        let dev = devs.remove(idx);
        physical::free_frame(PhysAddr::new(dev.rx_bounce_phys));
        physical::free_frame(PhysAddr::new(dev.tx_bounce_phys));
        crate::serial_verbose_println!("  CDC-ECM: USB Ethernet removed (addr={})", dev.usb_addr);
    }
}

// ── NetworkDriver Trait ─────────────────────────

use crate::drivers::network::NetworkDriver;

struct CdcEcmNetworkDriver;

impl NetworkDriver for CdcEcmNetworkDriver {
    fn name(&self) -> &str {
        DRIVER
    }

    fn transmit(&mut self, data: &[u8]) -> bool {
        ecm_transmit(data)
    }

    fn get_mac(&self) -> [u8; 6] {
        ecm_get_mac()
    }

    fn link_up(&self) -> bool {
        !CDC_ECM_DEVICES.lock().is_empty()
    }
}
