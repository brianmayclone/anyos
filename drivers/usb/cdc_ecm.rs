//! USB CDC Ethernet with ECM, NCM and Remote NDIS framing.
//!
//! Supports USB Ethernet adapters using Communication Device Class with
//! subclasses 0x06 and 0x0d. Registers as a `NetworkDriver`
//! so the network stack can transmit/receive Ethernet frames.

use super::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
pub(super) mod layout;
mod ncm;
mod refresh;
use refresh::Refresh;
mod rndis;
mod vendor;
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

const RNDIS_DRIVER: &str = "USB RNDIS Ethernet";
const AX_GE_DRIVER: &str = "USB AX88179 Ethernet";
const LAN_DRIVER: &str = "USB LAN95xx Ethernet";
const AX_DRIVER: &str = "USB AX88772 Ethernet";
const NCM_DRIVER: &str = "USB CDC-NCM Ethernet";

fn in_use() -> bool {
    let all = [DRIVER, NCM_DRIVER, RNDIS_DRIVER, AX_DRIVER, AX_GE_DRIVER, LAN_DRIVER];
    all.into_iter().any(crate::drivers::network::serves)
}

struct CdcEcmDevice {
    vendor: Option<vendor::Link>,
    ncm: Option<ncm::Transport>,
    rndis: Option<rndis::Transport>,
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

/// Negotiate before enabling the data alternate. The default format is NTB16
/// without CRC. Only issue optional requests when the device advertises them.
fn negotiate(dev: &UsbDevice, iface: u8, caps: u8) -> Option<ncm::Transport> {
    let request = |code, len| SetupPacket {
        bm_request_type: if code == 0x80 { 0xa1 } else { 0x21 },
        b_request: code,
        w_value: 0,
        w_index: iface as u16,
        w_length: len,
    };
    let control = |code, len| {
        super::hid_control_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            &request(code, len),
            len > 0,
            len,
        )
        .ok()
    };
    let transport = ncm::Transport::parameters(&control(0x80, 28)?)?;
    if transport.formats & 2 != 0 {
        control(0x84, 0)?;
    } // SET_NTB_FORMAT
    if caps & 0x10 != 0 {
        control(0x8a, 0)?;
    } // SET_CRC_MODE
    let size = (transport.input as u32).to_le_bytes();
    let setup = request(0x86, 4); // SET_NTB_INPUT_SIZE
    super::class_control_out(dev.address, dev.controller, dev.speed, dev.max_packet_size, &setup, &size)
        .ok()?;
    Some(transport)
}

fn remote_ndis(dev: &UsbDevice, iface: u8) -> Option<rndis::Transport> {
    rndis::Transport::negotiate(|bytes| {
        let setup = SetupPacket {
            bm_request_type: 0x21,
            b_request: 0,
            w_value: 0,
            w_index: iface.into(),
            w_length: bytes.len() as u16,
        };
        super::class_control_out(dev.address, dev.controller, dev.speed, dev.max_packet_size, &setup, bytes)
            .ok()?;
        let get = SetupPacket {
            bm_request_type: 0xa1,
            b_request: 1,
            w_value: 0,
            w_index: iface.into(),
            w_length: 1024,
        };
        // Responses may be preceded by an empty response or a link indication.
        for _ in 0..8 {
            let reply = super::hid_control_transfer(
                dev.address,
                dev.controller,
                dev.speed,
                dev.max_packet_size,
                &get,
                true,
                1024,
            )
            .ok()?;
            if !reply.is_empty() && reply != [0] && !reply.starts_with(&[7, 0, 0, 0]) {
                return Some(reply);
            }
        }
        None
    })
}

/// The adapter has a driver for its vendor's own mode.
pub(super) fn known_adapter(vendor: u16, product: u16, iface: &UsbInterface) -> bool {
    vendor::Chip::known(vendor, product, iface).is_some()
}

pub(super) fn vendor_matches(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    vendor::Chip::detect(dev, iface).is_some()
}

pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    crate::serial_verbose_println!(
        "  USB CDC: probing (addr={}, iface={})",
        dev.address,
        iface.number
    );

    let chip = vendor::Chip::detect(dev, iface);
    let is_vendor = chip.is_some();
    if iface.class == 255 && !is_vendor {
        return false;
    }
    let is_rndis = matches!(
        (iface.class, iface.subclass, iface.protocol),
        (2, 2, 255) | (0xe0, 1, 3)
    );
    let function = match iface.subclass {
        _ if is_vendor => Some(layout::Function {
            line_control: false,
            mac_index: 0,
            ncm_capabilities: None,
            data: 0,
            alternate: 0,
        }),
        _ if is_rndis => layout::rndis(&dev.config_raw, iface.number),
        6 => layout::select(&dev.config_raw, iface.number),
        13 => layout::ncm(&dev.config_raw, iface.number),
        _ => None,
    };
    let Some(function) = function else {
        return false;
    };
    let mac_str_idx = function.mac_index;
    // 2. Read MAC address string descriptor
    let rndis = if is_rndis {
        let Some(transport) = remote_ndis(dev, iface.number) else {
            return false;
        };
        Some(transport)
    } else {
        None
    };
    let mut vendor = None;
    let mac = if let Some(chip) = chip {
        let Some((mac, link)) = vendor::Bus::initialize(dev, chip) else {
            return false;
        };
        vendor = Some(link);
        mac
    } else if let Some(t) = &rndis {
        t.mac
    } else {
        match super::get_string_descriptor(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            mac_str_idx,
        ) {
            Ok(s) => match parse_mac_string(&s) {
                Some(m) => {
                    crate::serial_verbose_println!(
                        "  USB CDC: MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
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
                    crate::serial_verbose_println!("  USB CDC: bad MAC string '{}'", s);
                    return false;
                }
            },
            Err(e) => {
                crate::serial_verbose_println!("  USB CDC: failed to read MAC string: {}", e);
                return false;
            }
        }
    };

    // 3. Find the companion Data Interface (class 0x0A)
    let data_iface = match dev.interfaces.iter().find(|i| {
        i.class == (if is_vendor { 255 } else { 0x0A })
            && i.number == function.data
            && i.alternate == function.alternate
    }) {
        Some(di) => di,
        None => {
            crate::serial_verbose_println!("  USB CDC: no Data Interface (class 0x0A) found");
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
                "  USB CDC: bulk IN ep={:#04x} (max={}), bulk OUT ep={:#04x} (max={})",
                i.address,
                i.max_packet_size,
                o.address,
                o.max_packet_size
            );
            (i, o)
        }
        _ => {
            crate::serial_verbose_println!("  USB CDC: missing bulk endpoints on Data Interface");
            return false;
        }
    };

    if mac == [0; 6] || mac[0] & 1 != 0 {
        return false;
    }
    let ncm = if let Some(caps) = function.ncm_capabilities {
        let Some(transport) = negotiate(dev, iface.number, caps) else {
            crate::serial_verbose_println!("  CDC-NCM: NTB16 negotiation failed");
            return false;
        };
        Some(transport)
    } else {
        None
    };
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
            crate::serial_verbose_println!("  USB CDC: failed to allocate RX DMA page");
            return false;
        }
    };
    let tx_bounce_phys = match physical::alloc_frame_low() {
        Some(f) => f.as_u64(),
        None => {
            physical::free_frame(PhysAddr::new(rx_bounce_phys));
            crate::serial_verbose_println!("  USB CDC: failed to allocate TX DMA page");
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
    if !is_vendor && !is_rndis && function.ncm_capabilities.map_or(true, |caps| caps & 1 != 0) {
        let result = super::hid_control_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            &setup,
            false,
            0,
        );
        if ncm.is_some() && result.is_err() {
            physical::free_frame(PhysAddr::new(rx_bounce_phys));
            physical::free_frame(PhysAddr::new(tx_bounce_phys));
            return false;
        }
    }

    let ecm_dev = CdcEcmDevice {
        vendor,
        rndis,
        ncm,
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

    let name = if let Some(link) = &ecm_dev.vendor {
        link.name()
    } else if ecm_dev.rndis.is_some() {
        "RNDIS"
    } else if ecm_dev.ncm.is_some() {
        "CDC-NCM"
    } else {
        "CDC-ECM"
    };
    crate::serial_verbose_println!("  {}: registered USB Ethernet (addr={})", name, dev.address);

    CDC_ECM_DEVICES.lock().push(ecm_dev);

    // 7. Register as NetworkDriver
    crate::drivers::network::register(alloc::boxed::Box::new(CdcEcmNetworkDriver));
    true
}

// ── Transmit / Receive ──────────────────────────

/// Transmit an Ethernet frame via the first CDC Ethernet device.
fn ecm_transmit(data: &[u8]) -> bool {
    let mut devs = CDC_ECM_DEVICES.lock();
    let dev = match devs.first_mut() {
        Some(d) => d,
        None => return false,
    };

    if !(14..=4096).contains(&data.len()) || data.get(6..12) != Some(dev.mac.as_slice()) {
        return false;
    }
    if let Some(link) = &mut dev.vendor {
        // Never submit synchronous USB transfers while the network registry
        // and protocol stack are locked. The USB poller is the sole writer.
        if link.media == 0 || link.pending.len() >= 64 || data.len() > 1514 {
            return false;
        }
        let mut frame = alloc::vec![0;data.len()+8];
        let Some(n) = link.encode(data, dev.max_packet_out as usize, &mut frame) else {
            return false;
        };
        frame.truncate(n);
        link.pending.push_back(frame);
        return true;
    }
    let tx = unsafe { core::slice::from_raw_parts_mut(dma_ptr(dev.tx_bounce_phys), 4096) };
    let to_send = if let Some(t) = &dev.rndis {
        let Some(n) = t.encode(data, dev.max_packet_out as usize, tx) else {
            return false;
        };
        n
    } else if let Some(ncm) = &mut dev.ncm {
        let Some(n) = ncm.encode(data, dev.max_packet_out as usize, tx) else {
            return false;
        };
        n
    } else {
        tx[..data.len()].copy_from_slice(data);
        data.len()
    };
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
    if !in_use() {
        return None;
    }
    CDC_ECM_DEVICES.lock().first_mut()?.rx_queue.pop_front()
}

/// Get the MAC address of the first CDC Ethernet device.
fn ecm_get_mac() -> [u8; 6] {
    let devs = CDC_ECM_DEVICES.lock();
    devs.first().map(|d| d.mac).unwrap_or([0; 6])
}

// ── Polling ──────────────────────────────────────

/// Only the first ECM function supplies both RX and TX to the network
/// stack. Do not mix frames from other USB ports into a PCI adapter.
/// Let a pending OHCI receive finish before the next PHY control sequence.
/// The OHCI controller of QEMU has one buffer for all endpoints and writes a
/// control request over a receive that waits in it. Real ones do not.
fn refresh_vendor() -> Refresh {
    use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
    let (bus, old, tag) = {
        let mut devs = CDC_ECM_DEVICES.lock();
        let Some(dev) = devs.first_mut() else {
            return Refresh::Later;
        };
        let Some(link) = dev.vendor.as_mut() else {
            return Refresh::Later;
        };
        if link.checking {
            return Refresh::Later;
        }
        let decision = refresh::schedule(link.last, timer_current_ticks(), timer_frequency_hz(), || {
            dev.controller == ControllerType::Ohci
                && super::ohci::bulk_in_pending(dev.usb_addr, dev.ep_bulk_in)
        });
        if decision != Refresh::Now {
            return decision;
        }
        link.checking = true;
        (link.bus, link.media, dev.rx_bounce_phys)
    };
    let media = bus.refresh(old).unwrap_or(0);
    let mut devs = CDC_ECM_DEVICES.lock();
    if let Some(link) = devs
        .first_mut()
        .filter(|d| d.rx_bounce_phys == tag)
        .and_then(|d| d.vendor.as_mut())
        .filter(|link| link.checking)
    {
        if media == 0 {
            link.pending.clear();
        }
        link.media = media;
        link.last = timer_current_ticks();
        link.checking = false;
    }
    Refresh::Now
}

fn send_vendor_queue() {
    // Borrow the TX page across a bounded USB submission. On detach the
    // submitter retains ownership until the controller releases the buffer.
    let start = crate::arch::hal::timer_current_ticks();
    for index in 0..4 {
        if index != 0 && crate::arch::hal::timer_current_ticks() != start {
            break;
        }
        let (addr, host, speed, ep, mps, mut toggle, page, n) = {
            let mut devs = CDC_ECM_DEVICES.lock();
            let Some(dev) = devs.first_mut() else {
                return;
            };
            let Some(link) = dev.vendor.as_mut() else {
                return;
            };
            if link.media == 0 || dev.tx_bounce_phys == 0 {
                return;
            }
            let Some(frame) = link.pending.pop_front() else {
                return;
            };
            let page = core::mem::take(&mut dev.tx_bounce_phys);
            unsafe {
                core::ptr::copy_nonoverlapping(frame.as_ptr(), dma_ptr(page), frame.len());
            }
            (
                dev.usb_addr,
                dev.controller,
                dev.speed,
                dev.ep_bulk_out,
                dev.max_packet_out,
                dev.toggle_out,
                page,
                frame.len(),
            )
        };
        let success = super::bulk_transfer(addr, host, speed, ep, mps, &mut toggle, page, n)
            .is_ok_and(|done| done == n);
        let mut devs = CDC_ECM_DEVICES.lock();
        if let Some(dev) = devs
            .iter_mut()
            .find(|d| d.usb_addr == addr && d.controller == host && d.tx_bounce_phys == 0)
        {
            dev.tx_bounce_phys = page;
            dev.toggle_out = toggle;
            if !success {
                return;
            }
        } else {
            drop(devs);
            physical::free_frame(PhysAddr::new(page));
            return;
        }
    }
}

/// Request brief 1 ms polling only for an active USB Ethernet data path.
pub fn poll_all() -> bool {
    if !in_use() {
        return false;
    }
    let refresh = refresh_vendor();
    send_vendor_queue();
    let mut devs = CDC_ECM_DEVICES.lock();
    if let Some(dev) = devs.first_mut() {
        let pending = dev
            .vendor
            .as_ref()
            .is_some_and(|link| !link.pending.is_empty());
        // Leave the pipe alone until the next link check. Polling it here
        // could rearm a transfer that finished just after refresh_vendor.
        match refresh {
            Refresh::Drain => return true,
            Refresh::Wait => return pending,
            Refresh::Later | Refresh::Now => {}
        }
        // Try to receive up to one frame per poll cycle
        let limit = dev.ncm.as_ref().map_or(4096, |ncm| ncm.input);
        let rx = unsafe { core::slice::from_raw_parts_mut(dma_ptr(dev.rx_bounce_phys), limit) };
        let transfer = if dev.controller == ControllerType::Xhci {
            super::xhci::poll_in(dev.usb_addr, dev.ep_bulk_in, rx)
        } else if dev.controller == ControllerType::Ohci {
            super::ohci::poll_in(
                dev.usb_addr,
                dev.speed,
                dev.ep_bulk_in,
                dev.max_packet_in,
                &mut dev.toggle_in,
                rx,
                false,
            )
        } else if dev.controller == ControllerType::Ehci {
            super::ehci::poll_bulk(dev.usb_addr, dev.speed, dev.ep_bulk_in, dev.max_packet_in,
                &mut dev.toggle_in, dev.rx_bounce_phys, limit)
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
        if let Ok(n @ 14..) = transfer {
            let Some(data) = rx.get(..n) else {
                return pending;
            };
            let mut queue = |frame: &[u8]| {
                if dev.rx_queue.len() < MAX_RX_QUEUE {
                    dev.rx_queue.push_back(frame.to_vec());
                }
            };
            if let Some(link) = &dev.vendor {
                return link.decode(data, queue).is_some() || pending;
            } else if dev.rndis.is_some() {
                let _ = rndis::Transport::decode(data, queue);
            } else if let Some(ncm) = &dev.ncm {
                let _ = ncm.decode(data, queue);
            } else {
                queue(data);
            }
        }
        return pending;
    }
    false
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
        if dev.tx_bounce_phys != 0 {
            physical::free_frame(PhysAddr::new(dev.tx_bounce_phys));
        }
        let name = if let Some(link) = &dev.vendor {
            link.name()
        } else if dev.rndis.is_some() {
            "RNDIS"
        } else if dev.ncm.is_some() {
            "CDC-NCM"
        } else {
            "CDC-ECM"
        };
        crate::serial_verbose_println!("  {}: USB Ethernet removed (addr={})", name, dev.usb_addr);
    }
}

// ── NetworkDriver Trait ─────────────────────────

use crate::drivers::network::NetworkDriver;

struct CdcEcmNetworkDriver;

impl NetworkDriver for CdcEcmNetworkDriver {
    fn name(&self) -> &str {
        let devs = CDC_ECM_DEVICES.lock();
        match devs.first() {
            Some(CdcEcmDevice {
                vendor: Some(link), ..
            }) => link.driver(),
            Some(dev) if dev.rndis.is_some() => RNDIS_DRIVER,
            Some(dev) if dev.ncm.is_some() => NCM_DRIVER,
            _ => DRIVER,
        }
    }

    fn transmit(&mut self, data: &[u8]) -> bool {
        ecm_transmit(data)
    }

    fn get_mac(&self) -> [u8; 6] {
        ecm_get_mac()
    }

    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if let Some(dev) = CDC_ECM_DEVICES.lock().first_mut() {
            out.extend(dev.rx_queue.drain(..));
        }
    }

    fn link_up(&self) -> bool {
        CDC_ECM_DEVICES
            .lock()
            .first()
            .is_some_and(|d| d.vendor.as_ref().is_none_or(|link| link.media != 0))
    }
}
