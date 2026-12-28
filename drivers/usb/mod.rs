//! USB subsystem — host controller drivers and class drivers.
//!
//! Supports UHCI and OHCI (USB 1.x), EHCI (USB 2.0, MMIO based),
//! and xHCI (USB 3.x/2.0/1.x, MMIO based).
//! Class drivers: HID, Mass Storage, Hub, CDC-ACM, CDC-ECM, CDC-NCM, UAC1/UAC2 playback.

mod class;
#[cfg(target_arch = "x86_64")]
pub mod audio;
#[cfg(target_arch = "x86_64")]
pub mod cdc_acm;
#[cfg(target_arch = "x86_64")]
pub mod cdc_ecm;
#[cfg(target_arch = "x86_64")]
pub mod digitizer;
#[cfg(target_arch = "x86_64")]
pub mod ehci;
pub mod hid;
#[cfg(target_arch = "x86_64")]
pub(crate) mod gamepad;
#[cfg(target_arch = "x86_64")]
pub(crate) mod guest;
#[cfg(target_arch = "x86_64")]
pub mod hub;
#[cfg(target_arch = "x86_64")]
pub mod media;
#[cfg(target_arch = "x86_64")]
pub mod ohci;
#[cfg(target_arch = "x86_64")]
mod roots;
#[cfg(target_arch = "x86_64")]
mod route;
pub mod storage;
#[cfg(target_arch = "x86_64")]
mod synaptics;
mod uas;
#[cfg(target_arch = "x86_64")]
pub mod uhci;
pub mod xhci;

use crate::drivers::pci::PciDevice;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

// ── USB Speed ────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UsbSpeed {
    Low,   // 1.5 Mbps  (USB 1.0)
    Full,  // 12 Mbps   (USB 1.1)
    High,  // 480 Mbps  (USB 2.0)
    Super, // 5+ Gbps   (USB 3.x)
}

// ── USB Controller Type ──────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControllerType {
    Uhci,
    Ohci,
    Ehci,
    Xhci,
}

// ── USB Device ───────────────────────────────────

#[derive(Debug, Clone)]
pub struct UsbDevice {
    pub address: u8,
    pub speed: UsbSpeed,
    pub port: u8,
    pub controller: ControllerType,
    pub max_packet_size: u16,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Raw device descriptor identity (class can be zero for composites).
    pub usb_version: u16,
    pub device_revision: u16,
    pub device_class: [u8; 3],
    /// Raw bMaxPacketSize0 from the full device descriptor.
    pub ep0_descriptor_size: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub num_configs: u8,
    pub interfaces: Vec<UsbInterface>,
    /// Raw configuration descriptor bytes (for class-specific descriptor parsing).
    pub config_raw: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct UsbInterface {
    /// Outcome of the actual default-interface probe, exported by sysinfo 13.
    binding: u8,
    #[cfg(target_arch = "x86_64")]
    sensor_query: Option<synaptics::Query>,
    pub alternate: u8,
    pub number: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub endpoints: Vec<UsbEndpoint>,
}

#[derive(Debug, Clone, Copy)]
pub struct UsbEndpoint {
    pub address: u8,    // bit7 = direction (1=IN, 0=OUT), bits3-0 = endpoint number
    pub attributes: u8, // bits1-0 = transfer type (0=control, 1=iso, 2=bulk, 3=interrupt)
    pub max_packet_size: u16,
    pub interval: u8,
}

// ── Global Device List ───────────────────────────

static USB_DEVICES: Spinlock<Vec<UsbDevice>> = Spinlock::new(Vec::new());

/// A device of any controller uses this address.
fn address_taken(address: u8) -> bool {
    USB_DEVICES.lock().iter().any(|d| d.address == address)
}

/// For xHCI, which looks for a free one itself from here on.
fn next_address() -> u8 {
    #[cfg(target_arch = "x86_64")]
    let free = roots::ROUTES.lock().free(address_taken);
    // Only the older controllers reserve addresses.
    #[cfg(target_arch = "aarch64")]
    let free = (1..=127).find(|&address| !address_taken(address));
    free.unwrap_or(1)
}

pub fn register_device(mut dev: UsbDevice) {
    crate::serial_verbose_println!(
        "  USB: device {} — {:04x}:{:04x} class={:02x}:{:02x} proto={:02x} ({}) [{}]",
        dev.address,
        dev.vendor_id,
        dev.product_id,
        dev.class,
        dev.subclass,
        dev.protocol,
        class_name(dev.class),
        speed_name(dev.speed),
    );
    for iface in &dev.interfaces {
        crate::serial_verbose_println!(
            "    Interface {}: class={:02x}:{:02x} proto={:02x} ({}) endpoints={}",
            iface.number,
            iface.class,
            iface.subclass,
            iface.protocol,
            class_name(iface.class),
            iface.endpoints.len(),
        );
    }

    // Probe the default alternate only. The driver owns SET_INTERFACE
    // and may examine the other settings in dev.interfaces itself.
    use class::Class;
    for i in 0..dev.interfaces.len() {
        let iface = &dev.interfaces[i];
        if iface.alternate != 0 {
            continue;
        }
        let bound = match Class::identify(iface.class, iface.subclass, iface.protocol) {
            #[cfg(target_arch = "x86_64")]
            Class::Serial => cdc_acm::probe(&dev, iface),
            #[cfg(target_arch = "x86_64")]
            Class::Ethernet | Class::Ncm | Class::Rndis => cdc_ecm::probe(&dev, iface),
            Class::Hid => hid::probe(&dev, iface),
            Class::Storage | Class::Uas => storage::probe(&dev, iface),
            #[cfg(target_arch = "x86_64")]
            Class::Hub => hub::probe(&dev, iface),
            #[cfg(target_arch = "x86_64")]
            Class::Bluetooth => crate::drivers::bluetooth::usb_transport::probe(&dev, iface),
            #[cfg(target_arch = "x86_64")]
            Class::Vendor if synaptics::matches(&dev, iface) => {
                // Pending is not a successful bind. The USB worker finishes
                // the one-shot version request outside enumeration.
                let query = synaptics::prepare(&dev);
                dev.interfaces[i].sensor_query = query;
                dev.interfaces[i].binding = if query.is_some() { 0 } else { 2 };
                continue;
            }
            #[cfg(target_arch = "x86_64")]
            Class::Vendor if cdc_ecm::vendor_matches(&dev, iface) => cdc_ecm::probe(&dev, iface),
            #[cfg(target_arch = "x86_64")]
            Class::Vendor => {
                crate::drivers::network::rtl8188eu::probe(&dev, iface);
                false
            }
            Class::Audio if iface.subclass == 3 => false, // MIDI streaming
            // On-demand and companion interfaces are not independently
            // probed. A descriptor alone cannot establish their state.
            Class::Audio | Class::Camera | Class::Printer => continue,
            Class::Other if iface.class == 0x0a => continue,
            // A DFU runtime interface is idle until a firmware updater
            // requests the device to enter firmware download mode.
            Class::Other if dfu_runtime(&dev, iface) => continue,
            #[cfg(target_arch = "aarch64")]
            Class::Serial | Class::Ethernet | Class::Ncm | Class::Rndis | Class::Hub | Class::Bluetooth | Class::Vendor => false,
            Class::Other => false,
        };
        dev.interfaces[i].binding = if bound { 1 } else { 2 };
    }

    // The default SCO voice alternate has no bandwidth. Resolve it after
    // probing all interfaces so descriptor order cannot affect recognition.
    // Its state is detected, since we only support HCI/ACL audio currently.
    #[cfg(target_arch = "x86_64")]
    for i in 0..dev.interfaces.len() {
        if crate::drivers::bluetooth::usb_transport::idle_sco_companion(&dev, &dev.interfaces[i]) {
            dev.interfaces[i].binding = 0;
        }
    }

    #[cfg(target_arch = "x86_64")]
    if let Some((number, opened)) = audio::probe(&dev) {
        for iface in &mut dev.interfaces {
            if iface.number == number && iface.class == 1 && iface.subclass == 2 {
                iface.binding = if opened { 1 } else { 3 };
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    let change = super::hotplug::UsbChange::from_device(&dev, true);
    let mut devices = USB_DEVICES.lock();
    #[cfg(target_arch = "x86_64")]
    if dev.interfaces.iter().any(|i| i.sensor_query.is_some()) {
        synaptics::wake();
    }
    #[cfg(target_arch = "x86_64")]
    let added = dev.clone();
    devices.push(dev);
    #[cfg(target_arch = "x86_64")]
    super::hotplug::publish(change);
    drop(devices);
    #[cfg(target_arch = "x86_64")]
    super::nt::usb::arrived(&added);
}

/// Validate the USB DFU runtime interface's functional descriptor. Runtime
/// interfaces have no endpoints of their own and use EP0 for update requests.
/// No update request is issued during enumeration.
fn dfu_runtime(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    if iface.alternate != 0
        || (iface.class, iface.subclass, iface.protocol) != (0xfe, 1, 1)
        || !iface.endpoints.is_empty()
    {
        return false;
    }
    let mut descriptors = dev.config_raw.as_slice();
    let mut current = false;
    while descriptors.len() >= 2 {
        let length = descriptors[0] as usize;
        if length < 2 || length > descriptors.len() {
            return false;
        }
        let descriptor = &descriptors[..length];
        if descriptor[1] == 4 {
            current = length >= 9
                && descriptor[2] == iface.number
                && descriptor[3] == 0
                && descriptor[4] == 0
                && descriptor[5..8] == [0xfe, 1, 1];
        } else if current && descriptor[1] == 0x21 && length >= 9 {
            // Reject zero transfer size or a malformed version field.
            let size = u16::from_le_bytes([descriptor[5], descriptor[6]]);
            let version = u16::from_le_bytes([descriptor[7], descriptor[8]]);
            return size != 0 && matches!(version, 0x0100 | 0x0110);
        }
        descriptors = &descriptors[length..];
    }
    false
}

/// Snapshot only sanitized stream descriptors. Hot-unplug removes the
/// backing device from USB_DEVICES, so no stale handles are retained.
#[cfg(target_arch = "x86_64")]
pub fn media_devices(out: &mut [u8]) -> usize {
    let mut used = 0;
    for dev in USB_DEVICES.lock().iter() {
        let mut n = media::discover(&dev.config_raw, &mut out[used..]) * media::RECORD;
        if dev.controller == ControllerType::Xhci
            && dev.interfaces.iter().any(|i| i.class == 1 && i.protocol == 0x20)
            && crate::drivers::audio::with_audio(|d| d.usb_port()) == Some(Some(dev.port))
        {
            n += audio::format::active_uac2(
                &dev.config_raw,
                dev.speed == UsbSpeed::High,
                &mut out[used + n..],
            );
        }
        for row in out[used..used + n].chunks_exact_mut(media::RECORD) {
            row[16..18].copy_from_slice(&dev.vendor_id.to_le_bytes());
            row[18..20].copy_from_slice(&dev.product_id.to_le_bytes());
            row[20] = dev.address;
            row[21] = dev.port;
        }
        used += n;
        if out.len() - used < media::RECORD { break; }
    }
    used
}

/// Bounded, pointer-free inventory. Each record describes a default USB
/// interface, including those with no suitable driver. Never touch hardware
/// or allocate while holding the registry lock.
pub(crate) const EXTENDED_INTERFACE_ROW: usize = 200;

#[cfg(target_arch = "x86_64")]
pub(crate) fn interface_inventory(out: &mut [u8], extended: bool) -> usize {
    // The HCI transport is asynchronous. Descriptor acceptance alone does
    // not establish a working controller. Avoid nesting registry locks.
    use crate::drivers::bluetooth::{hci::State, usb_transport};
    let (hci, local) = usb_transport::status();
    let devices = USB_DEVICES.lock();
    let stride = if extended { EXTENDED_INTERFACE_ROW } else { 32 };
    let mut rows = out.chunks_exact_mut(stride);
    let mut count = 0;
    for dev in devices.iter() {
        for iface in dev.interfaces.iter().filter(|i| i.alternate == 0) {
            let Some(row) = rows.next() else { return count };
            let kind = class::Class::identify(iface.class, iface.subclass, iface.protocol);
            let name = if kind == class::Class::Vendor && synaptics::matches(dev, iface) {
                "Synaptics FP sensor"
            } else if kind == class::Class::Other && dfu_runtime(dev, iface) {
                "USB DFU runtime"
            } else {
                kind.name()
            }.as_bytes();
            row.fill(0);
            row[..2].copy_from_slice(&dev.vendor_id.to_le_bytes());
            row[2..4].copy_from_slice(&dev.product_id.to_le_bytes());
            row[4..11].copy_from_slice(&[dev.address, dev.port, iface.number,
                iface.class, iface.subclass, iface.protocol, match dev.controller {
                    ControllerType::Uhci => 1,
                    ControllerType::Ehci => 2,
                    ControllerType::Xhci => 3,
                    ControllerType::Ohci => 4,
                }]);
            row[11] = if kind == class::Class::Bluetooth && iface.binding == 1 {
                match (hci, local) {
                    (State::Failed, _) => 3,
                    (_, Some(_)) => 1,
                    _ => 0,
                }
            } else {
                iface.binding
            };
            row[12..12 + name.len()].copy_from_slice(name);
            if extended {
                row[32..34].copy_from_slice(&dev.usb_version.to_le_bytes());
                row[34..36].copy_from_slice(&dev.device_revision.to_le_bytes());
                row[36..39].copy_from_slice(&dev.device_class);
                row[39] = match dev.speed {
                    UsbSpeed::Low => 1,
                    UsbSpeed::Full => 2,
                    UsbSpeed::High => 3,
                    UsbSpeed::Super => 4,
                };
                row[40] = dev.num_configs;
                row[41] = dev.config_raw.get(5).copied().unwrap_or(0);
                // SuperSpeed uses an exponent, while earlier USB versions
                // encode packet size directly in the descriptor.
                let ep0_size = match dev.speed {
                    UsbSpeed::Super => 1u16.checked_shl(u32::from(dev.ep0_descriptor_size)).unwrap_or(0),
                    _ => u16::from(dev.ep0_descriptor_size),
                };
                row[42..44].copy_from_slice(&ep0_size.to_le_bytes());
                row[44] = dev.interfaces.iter()
                    .filter(|i| i.alternate == 0).count().min(255) as u8;
                row[45] = dev.interfaces.iter()
                    .filter(|i| i.number == iface.number).count().min(255) as u8;
                row[46] = iface.endpoints.len().min(255) as u8;
                // A USB alternate setting can address at most 30 non-control
                // endpoints (number 1..15 in each direction).
                let exported = iface.endpoints.len().min(30);
                row[47] = exported as u8;
                for (dst, ep) in row[48..].chunks_exact_mut(5)
                    .zip(iface.endpoints.iter().take(exported))
                {
                    dst[0] = ep.address;
                    dst[1] = ep.attributes;
                    dst[2..4].copy_from_slice(&ep.max_packet_size.to_le_bytes());
                    dst[4] = ep.interval;
                }
            }
            count += 1;
        }
    }
    count
}

pub fn devices() -> Vec<UsbDevice> {
    USB_DEVICES.lock().clone()
}

/// Remove a device by port and controller type (for hot-unplug).
pub fn remove_device(port: u8, controller: ControllerType) {
    #[cfg(target_arch = "x86_64")]
    guest::gone(port, controller);
    let mut devs = USB_DEVICES.lock();
    if let Some(pos) = devs
        .iter()
        .position(|d| d.port == port && d.controller == controller)
    {
        let dev = devs.remove(pos);
        #[cfg(target_arch = "x86_64")]
        super::hotplug::publish(super::hotplug::UsbChange::from_device(&dev, false));
        drop(devs);
        #[cfg(target_arch = "x86_64")]
        gamepad::disconnect(&dev);
        hid::disconnect(&dev);
        #[cfg(target_arch = "x86_64")]
        if controller == ControllerType::Ohci { ohci::disconnect(dev.address); }
        #[cfg(target_arch = "x86_64")]
        if controller != ControllerType::Xhci { roots::ROUTES.lock().forget(dev.address); }
        #[cfg(target_arch = "x86_64")]
        audio::disconnect(&dev);
        #[cfg(target_arch = "x86_64")]
        crate::drivers::bluetooth::usb_transport::disconnect(&dev);
        #[cfg(target_arch = "x86_64")]
        super::nt::usb::gone(&dev);
        crate::serial_verbose_println!(
            "  USB: removed device {} (port {}, {:04x}:{:04x})",
            dev.address,
            port,
            dev.vendor_id,
            dev.product_id,
        );
    }
}

/// Poll all USB controllers for hot-plug events.
pub fn poll_all_controllers() {
    #[cfg(target_arch = "x86_64")]
    uhci::poll_ports();
    #[cfg(target_arch = "x86_64")]
    ohci::poll_ports();
    #[cfg(target_arch = "x86_64")]
    ehci::poll_ports();
    xhci::poll_ports();
}

mod poll_schedule;

/// The shared USB worker always sleeps between bounded network batches.
/// Service other devices first whenever their own deadline is due.
pub extern "C" fn poll_thread() {
    #[cfg(target_arch = "aarch64")]
    use crate::arch::hal::timer_current_ticks as get_ticks;
    #[cfg(target_arch = "x86_64")]
    use crate::arch::x86::pit::{get_ticks, TICK_HZ};
    #[cfg(target_arch = "x86_64")]
    const _: () = assert!(TICK_HZ == 1000);
    let mut schedule = poll_schedule::Schedule::new(get_ticks());
    loop {
        let (classes, ports) = schedule.due(get_ticks());
        if classes {
            hid::poll_all();
            #[cfg(target_arch = "x86_64")]
            gamepad::poll();
            #[cfg(target_arch = "x86_64")]
            guest::poll();
            #[cfg(target_arch = "x86_64")]
            cdc_acm::poll_all();
            #[cfg(target_arch = "x86_64")]
            synaptics::poll();
            #[cfg(target_arch = "x86_64")]
            crate::drivers::bluetooth::usb_transport::poll();
        }
        if ports {
            poll_all_controllers();
        }
        #[cfg(target_arch = "x86_64")]
        if classes || ports {
            hub::poll_all(ports);
        }
        #[cfg(target_arch = "aarch64")]
        let activity = false;
        #[cfg(target_arch = "x86_64")]
        let activity = cdc_ecm::poll_all();
        let now = get_ticks();
        let wait = schedule.sleep_ms(now, activity);
        crate::task::scheduler::sleep_until(now.wrapping_add(wait));
    }
}

/// Perform a control transfer to a USB device (for HID GET_REPORT / SET_PROTOCOL).
/// Dispatches to the correct controller driver based on `controller` type.
pub fn hid_control_transfer(
    addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_packet: u16,
    setup: &SetupPacket,
    data_in: bool,
    data_len: u16,
) -> Result<Vec<u8>, &'static str> {
    match controller {
        #[cfg(target_arch = "aarch64")]
        ControllerType::Ohci | ControllerType::Ehci | ControllerType::Uhci => Err("unsupported USB controller"),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Uhci => {
            uhci::hid_control_transfer(addr, speed, setup, data_in, data_len, max_packet)
        }
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ohci => ohci::control(addr, speed, max_packet, setup, data_in, data_len),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ehci => {
            ehci::hid_control_transfer(addr, speed, max_packet, setup, data_in, data_len)
        }
        ControllerType::Xhci => {
            xhci::hid_control_transfer(addr, speed, max_packet, setup, data_in, data_len)
        }
    }
}

/// Perform a bulk transfer to/from a USB device.
/// Dispatches to the correct controller driver based on controller type.
/// `endpoint`: bit 7 = direction (0x80=IN), bits 3-0 = endpoint number.
/// `toggle`: caller's data toggle state, updated on return.
/// `data_phys`: physical address of DMA-accessible buffer.
pub fn bulk_transfer(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    data_phys: u64,
    len: usize,
) -> Result<usize, &'static str> {
    match controller {
        #[cfg(target_arch = "aarch64")]
        ControllerType::Ohci | ControllerType::Ehci | ControllerType::Uhci => Err("unsupported USB controller"),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Uhci => {
            uhci::bulk_transfer(dev_addr, endpoint, max_packet, toggle, data_phys, len)
        }
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ohci => ohci::bulk(
            dev_addr, speed, endpoint, max_packet, toggle, data_phys, len,
        ),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ehci => ehci::bulk_transfer(
            dev_addr, speed, endpoint, max_packet, toggle, data_phys, len,
        ),
        ControllerType::Xhci => xhci::bulk_transfer(
            dev_addr, speed, endpoint, max_packet, toggle, data_phys, len,
        ),
    }
}

/// Perform a single interrupt IN transfer on a HID endpoint.
/// Returns `Ok(n)` bytes received, or `Ok(0)` if device NAKed (no data).
/// `toggle`: caller's data toggle state, updated on return.
pub fn interrupt_in_transfer(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    endpoint: u8,
    max_packet: u16,
    toggle: &mut u8,
    buf: &mut [u8],
) -> Result<usize, &'static str> {
    match controller {
        #[cfg(target_arch = "aarch64")]
        ControllerType::Ohci | ControllerType::Ehci | ControllerType::Uhci => Err("unsupported USB controller"),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Uhci => {
            uhci::interrupt_in_transfer(dev_addr, speed, endpoint, max_packet, toggle, buf)
        }
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ohci => ohci::poll_in(
            dev_addr, speed, endpoint, max_packet, toggle, buf, true,
        ),
        ControllerType::Xhci => xhci::poll_in(dev_addr, endpoint, buf),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ehci => ehci::poll_in(dev_addr, speed, endpoint, max_packet, toggle, buf),
    }
}

/// Control transfer with data for the device
fn class_control_out(
    address: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_packet: u16,
    setup: &SetupPacket,
    payload: &[u8],
) -> Result<(), &'static str> {
    match controller {
        ControllerType::Xhci => xhci::class_control_out(address, setup, payload),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ohci => ohci::class_control_out(address, speed, max_packet, setup, payload),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Ehci => ehci::class_control_out(address, speed, max_packet, setup, payload),
        #[cfg(target_arch = "x86_64")]
        ControllerType::Uhci => Err("class control OUT unavailable"),
        #[cfg(target_arch = "aarch64")]
        _ => Err("only xHCI on this processor"),
    }
}

fn class_name(class: u8) -> &'static str {
    match class {
        0x00 => "Composite",
        0x01 => "Audio",
        0x02 => "CDC",
        0x03 => "HID",
        0x05 => "Physical",
        0x06 => "Image",
        0x07 => "Printer",
        0x08 => "Mass Storage",
        0x09 => "Hub",
        0x0A => "CDC-Data",
        0x0E => "Video",
        0xE0 => "Wireless controller",
        0xFF => "Vendor-specific",
        _ => "Unknown",
    }
}

fn speed_name(speed: UsbSpeed) -> &'static str {
    match speed {
        UsbSpeed::Low => "Low-Speed",
        UsbSpeed::Full => "Full-Speed",
        UsbSpeed::High => "High-Speed",
        UsbSpeed::Super => "SuperSpeed",
    }
}

// ── USB Descriptor Structures ────────────────────

#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
pub struct DeviceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub bcd_usb: u16,
    pub b_device_class: u8,
    pub b_device_sub_class: u8,
    pub b_device_protocol: u8,
    pub b_max_packet_size0: u8,
    pub id_vendor: u16,
    pub id_product: u16,
    pub bcd_device: u16,
    pub i_manufacturer: u8,
    pub i_product: u8,
    pub i_serial_number: u8,
    pub b_num_configurations: u8,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
pub struct ConfigDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub w_total_length: u16,
    pub b_num_interfaces: u8,
    pub b_configuration_value: u8,
    pub i_configuration: u8,
    pub bm_attributes: u8,
    pub b_max_power: u8,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
pub struct InterfaceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_interface_number: u8,
    pub b_alternate_setting: u8,
    pub b_num_endpoints: u8,
    pub b_interface_class: u8,
    pub b_interface_sub_class: u8,
    pub b_interface_protocol: u8,
    pub i_interface: u8,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
pub struct EndpointDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_endpoint_address: u8,
    pub bm_attributes: u8,
    pub w_max_packet_size: u16,
    pub b_interval: u8,
}

// ── Setup Packet ─────────────────────────────────

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SetupPacket {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

// Standard request codes
pub const REQ_GET_DESCRIPTOR: u8 = 0x06;
pub const REQ_SET_ADDRESS: u8 = 0x05;
pub const REQ_SET_CONFIGURATION: u8 = 0x09;
pub const REQ_SET_PROTOCOL: u8 = 0x0B;

// Descriptor types
pub const DESC_DEVICE: u16 = 0x0100;
pub const DESC_CONFIG: u16 = 0x0200;
pub const DESC_STRING: u16 = 0x0300;

// Transfer direction
pub const DIR_HOST_TO_DEVICE: u8 = 0x00;
pub const DIR_DEVICE_TO_HOST: u8 = 0x80;

// PID tokens
pub const PID_SETUP: u8 = 0x2D;
pub const PID_IN: u8 = 0x69;
pub const PID_OUT: u8 = 0xE1;

// ── Configuration Descriptor Parser ──────────────

/// Parse a full configuration descriptor buffer into interfaces + endpoints.
pub fn parse_config(data: &[u8]) -> Vec<UsbInterface> {
    let mut interfaces = Vec::new();
    let mut offset = 0;

    while offset + 1 < data.len() {
        let len = data[offset] as usize;
        let desc_type = data[offset + 1];
        if len < 2 || offset + len > data.len() {
            break;
        }

        match desc_type {
            // Interface descriptor (type 4)
            4 if len >= 9 => {
                let iface = UsbInterface {
                    binding: 0,
                    #[cfg(target_arch = "x86_64")]
                    sensor_query: None,
                    alternate: data[offset + 3],
                    number: data[offset + 2],
                    class: data[offset + 5],
                    subclass: data[offset + 6],
                    protocol: data[offset + 7],
                    endpoints: Vec::new(),
                };
                interfaces.push(iface);
            }
            // Endpoint descriptor (type 5)
            5 if len >= 7 => {
                if let Some(iface) = interfaces.last_mut() {
                    let ep = UsbEndpoint {
                        address: data[offset + 2],
                        attributes: data[offset + 3],
                        max_packet_size: u16::from_le_bytes([data[offset + 4], data[offset + 5]]),
                        interval: data[offset + 6],
                    };
                    iface.endpoints.push(ep);
                }
            }
            _ => {}
        }

        offset += len;
    }

    interfaces
}

// ── String Descriptor ────────────────────────────

/// Fetch a USB string descriptor and decode from UTF-16LE to ASCII.
pub fn get_string_descriptor(
    addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_packet: u16,
    index: u8,
) -> Result<alloc::string::String, &'static str> {
    if index == 0 {
        return Err("string index 0 is language table");
    }

    // Request 4 bytes to learn actual length
    let setup = SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: DESC_STRING | (index as u16),
        w_index: 0x0409, // English US
        w_length: 4,
    };
    let header = hid_control_transfer(addr, controller, speed, max_packet, &setup, true, 4)?;
    if header.len() < 2 || header[1] != 0x03 {
        return Err("invalid string descriptor");
    }
    let total_len = header[0] as u16;
    if total_len < 2 {
        return Err("string descriptor too short");
    }

    // Request full string
    let setup_full = SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: DESC_STRING | (index as u16),
        w_index: 0x0409,
        w_length: total_len,
    };
    let data = hid_control_transfer(
        addr,
        controller,
        speed,
        max_packet,
        &setup_full,
        true,
        total_len,
    )?;
    if data.len() < 2 {
        return Err("string descriptor read failed");
    }

    // Decode UTF-16LE to ASCII
    let end = (data[0] as usize).min(data.len());
    let utf16_bytes = &data[2..end];
    let mut result = alloc::string::String::new();
    for chunk in utf16_bytes.chunks(2) {
        if chunk.len() == 2 {
            let ch = u16::from_le_bytes([chunk[0], chunk[1]]);
            result.push(if ch < 0x80 { ch as u8 as char } else { '?' });
        }
    }
    Ok(result)
}

// ── HAL integration ─────────────────────────────────────────────────────────

#[cfg(target_arch = "x86_64")]
use crate::drivers::hal::{Driver, DriverError, DriverType};
#[cfg(target_arch = "x86_64")]
use alloc::boxed::Box;

#[cfg(target_arch = "x86_64")]
struct UsbHalDriver {
    name: &'static str,
}

#[cfg(target_arch = "x86_64")]
impl Driver for UsbHalDriver {
    fn name(&self) -> &str {
        self.name
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Bus
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// Probe: initialize USB controller and return a HAL driver.
#[cfg(target_arch = "x86_64")]
pub fn probe(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    let name = match pci.prog_if {
        0x00 => "UHCI USB Controller",
        0x10 => "OHCI USB Controller",
        0x20 => "EHCI USB Controller",
        0x30 => "xHCI USB Controller",
        _ => return None,
    };
    if !init(pci) { return None; }
    Some(Box::new(UsbHalDriver { name }))
}

/// Create a HAL driver for SMBus controller.
#[cfg(target_arch = "x86_64")]
pub fn smbus_probe(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    if !crate::drivers::smbus::owns(pci) { return None; }
    Some(Box::new(UsbHalDriver {
        name: "SMBus Controller",
    }))
}

// ── Init entry point ─────────────────────────────

/// Initialize USB for a PCI USB controller, dispatching by prog_if.
pub fn init(pci: &PciDevice) -> bool {
    match pci.prog_if {
        #[cfg(target_arch = "x86_64")]
        0x00 => {
            crate::serial_verbose_println!("  USB: UHCI controller detected (prog_if=0x00)");
            uhci::init_controller(pci)
        }
        #[cfg(target_arch = "x86_64")]
        0x20 => {
            crate::serial_verbose_println!("  USB: EHCI controller detected (prog_if=0x20)");
            ehci::init_controller(pci)
        }
        #[cfg(target_arch = "x86_64")]
        0x10 => ohci::init_controller(pci),
        0x30 => {
            crate::serial_verbose_println!("  USB: xHCI controller detected (prog_if=0x30)");
            xhci::init_controller(pci)
        }
        _ => false,
    }
}
