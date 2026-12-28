//! USB Hub class driver (class 0x09).
//!
//! Enumerates downstream ports, powers them, resets connected devices,
//! and runs the standard USB enumeration sequence for each.

use super::{
    hid_control_transfer, parse_config, register_device, ControllerType,
    SetupPacket, UsbDevice, UsbInterface, UsbSpeed, DESC_CONFIG, DESC_DEVICE, DIR_DEVICE_TO_HOST,
    DIR_HOST_TO_DEVICE, REQ_GET_DESCRIPTOR, REQ_SET_ADDRESS, REQ_SET_CONFIGURATION,
};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
mod protocol;

// ── Hub Constants ────────────────────────────────

// bmRequestType values
const RT_HUB_CLASS_IN: u8 = 0xA0; // Device-to-host, Class, Device
const RT_PORT_CLASS_IN: u8 = 0xA3; // Device-to-host, Class, Other (port)
const RT_PORT_CLASS_OUT: u8 = 0x23; // Host-to-device, Class, Other (port)

// Hub class requests
const HUB_REQ_GET_STATUS: u8 = 0x00;
const HUB_REQ_CLEAR_FEATURE: u8 = 0x01;
const HUB_REQ_SET_FEATURE: u8 = 0x03;
const HUB_REQ_GET_DESCRIPTOR: u8 = 0x06;

// Port features
const PORT_ENABLE: u16 = 1;
const PORT_RESET: u16 = 4;
const PORT_POWER: u16 = 8;
const C_PORT_CONNECTION: u16 = 16;
const C_PORT_ENABLE: u16 = 17;
const C_PORT_RESET: u16 = 20;

// Port status bits (wPortStatus)
const PORT_STATUS_CONNECTION: u16 = 1 << 0;
const PORT_STATUS_ENABLE: u16 = 1 << 1;
const PORT_STATUS_OVERCURRENT: u16 = 1 << 3;
const PORT_STATUS_RESET: u16 = 1 << 4;

// Port change bits (wPortChange)
const PORT_CHANGE_CONNECTION: u16 = 1 << 0;

// ── Hub State ────────────────────────────────────

#[derive(Clone, Copy)]
struct HubDevice {
    usb_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_packet: u16,
    port: u8,
    num_ports: u8,
    children: [u8; 15],
    failures: [u8; 15],
    status_ep: Option<u8>,
    pending: u16,
    debounce: [u32; 15],
}

static HUB_DEVICES: Spinlock<Vec<HubDevice>> = Spinlock::new(Vec::new());

// ── Hub Control Requests ─────────────────────────

fn get_hub_descriptor(hub: &HubDevice) -> Result<(u8, u8, u8), &'static str> {
    let (kind, len) = protocol::request(hub.speed);
    let setup = SetupPacket {
        bm_request_type: RT_HUB_CLASS_IN,
        b_request: HUB_REQ_GET_DESCRIPTOR,
        w_value: kind,
        w_index: 0,
        w_length: len,
    };
    let data = hid_control_transfer(
        hub.usb_addr,
        hub.controller,
        hub.speed,
        hub.max_packet,
        &setup,
        true,
        len,
    )?;
    protocol::descriptor(hub.speed, &data).ok_or("invalid hub descriptor or unsupported port count")
}

fn get_port_status(hub: &HubDevice, port: u8) -> Result<(u16, u16), &'static str> {
    let setup = SetupPacket {
        bm_request_type: RT_PORT_CLASS_IN,
        b_request: HUB_REQ_GET_STATUS,
        w_value: 0,
        w_index: port as u16,
        w_length: 4,
    };
    let data = hid_control_transfer(
        hub.usb_addr,
        hub.controller,
        hub.speed,
        hub.max_packet,
        &setup,
        true,
        4,
    )?;
    if data.len() < 4 {
        return Err("port status too short");
    }
    let status = u16::from_le_bytes([data[0], data[1]]);
    let change = u16::from_le_bytes([data[2], data[3]]);
    Ok((status, change))
}

fn set_port_feature(hub: &HubDevice, port: u8, feature: u16) -> Result<(), &'static str> {
    let setup = SetupPacket {
        bm_request_type: RT_PORT_CLASS_OUT,
        b_request: HUB_REQ_SET_FEATURE,
        w_value: feature,
        w_index: port as u16,
        w_length: 0,
    };
    hid_control_transfer(
        hub.usb_addr,
        hub.controller,
        hub.speed,
        hub.max_packet,
        &setup,
        false,
        0,
    )?;
    Ok(())
}

fn clear_port_feature(hub: &HubDevice, port: u8, feature: u16) -> Result<(), &'static str> {
    let setup = SetupPacket {
        bm_request_type: RT_PORT_CLASS_OUT,
        b_request: HUB_REQ_CLEAR_FEATURE,
        w_value: feature,
        w_index: port as u16,
        w_length: 0,
    };
    hid_control_transfer(
        hub.usb_addr,
        hub.controller,
        hub.speed,
        hub.max_packet,
        &setup,
        false,
        0,
    )?;
    Ok(())
}

/// Reset a hub port and return the speed of the attached device.
fn reset_hub_port(hub: &HubDevice, port: u8) -> Result<UsbSpeed, &'static str> {
    set_port_feature(hub, port, PORT_RESET)?;

    // Poll until reset completes (PORT_STATUS_RESET clears)
    for _ in 0..20 {
        crate::arch::x86::pit::delay_ms(10);
        let (status, _) = get_port_status(hub, port)?;
        if status & PORT_STATUS_RESET == 0 {
            // Clear reset change
            let _ = clear_port_feature(hub, port, C_PORT_RESET);

            return protocol::downstream(hub.speed, status).ok_or("hub port not ready");
        }
    }
    Err("hub port reset timeout")
}

/// Reset the port of a device behind a hub, see `xhci/renew.rs`.
pub(super) fn reset_child(key: u8) -> Result<UsbSpeed, &'static str> {
    let found = HUB_DEVICES.lock().iter().find_map(|hub| {
        let index = hub.children.iter().position(|child| *child == key && key != 0)?;
        Some((*hub, index as u8 + 1))
    });
    let (hub, port) = found.ok_or("the hub is gone")?;
    reset_hub_port(&hub, port)
}

// ── Downstream Device Enumeration ────────────────

fn attach(hub: &HubDevice, port: u8) -> Result<u8, &'static str> {
    let mut speed = reset_hub_port(hub, port)?;
    crate::arch::x86::pit::delay_ms(super::xhci::RECOVERY_MS);
    if hub.controller == ControllerType::Xhci {
        let mut known = None;
        // The last attempt does without, as in xhci/link.rs.
        if speed != UsbSpeed::Super && hub.failures[port as usize - 1] < 2 {
            known = super::xhci::greet_downstream(hub.usb_addr, port, speed).ok();
            let after = reset_hub_port(hub, port)?;
            crate::arch::x86::pit::delay_ms(super::xhci::RECOVERY_MS);
            if after != speed {
                (speed, known) = (after, None);
            }
        }
        // Address Device is a controller command, not SET_ADDRESS on EP0.
        let dev = super::xhci::downstream(hub.usb_addr, port, speed, known)?;
        let key = dev.port;
        crate::serial_verbose_println!("  Hub: {}.{} -> xHCI port {}", hub.usb_addr, port, key);
        register_device(dev);
        Ok(key)
    } else {
        let fast = |speed| speed == UsbSpeed::High;
        if !super::roots::ROUTES.lock().behind(hub.usb_addr, port, fast(hub.speed), fast(speed)) {
            return Err("the hub is gone");
        }
        let mut again = || reset_hub_port(hub, port) == Ok(speed);
        // The last attempt does without, as in roots/socket.rs.
        let greets = hub.failures[port as usize - 1] < 2;
        enumerate_port(hub.controller, hub.usb_addr, port, speed, greets.then_some(&mut again))
    }
}

/// Set up the device that `roots::ROUTES` has at address 0. A `hub_addr` of
/// zero stands for the controller itself. Returns the key of the device.
/// `again` resets the port once more. With it the device is asked before it
/// gets its address, which some devices expect because Windows does it.
pub(super) fn enumerate_port(
    controller: ControllerType,
    hub_addr: u8,
    hub_port: u8,
    speed: UsbSpeed,
    again: Option<&mut dyn FnMut() -> bool>,
) -> Result<u8, &'static str> {
    let taken = super::address_taken;
    let address = super::roots::ROUTES.lock().free(taken).ok_or("no USB address left")?;
    let result = enumerate_at(controller, hub_addr, hub_port, speed, address, again);
    if result.is_err() {
        super::roots::ROUTES.lock().forget(address);
    }
    result
}

/// Ask up to three times, a device may still be busy with its reset or address.
fn patient_descriptor(
    controller: ControllerType,
    address: u8,
    speed: UsbSpeed,
    packet: u16,
    length: u16,
) -> Result<Vec<u8>, &'static str> {
    let setup = SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: DESC_DEVICE,
        w_index: 0,
        w_length: length,
    };
    let start = crate::arch::x86::pit::get_ticks();
    for _ in 0..3 {
        match hid_control_transfer(address, controller, speed, packet, &setup, true, length) {
            Ok(d) if d.len() >= 8 => return Ok(d),
            _ => crate::arch::x86::pit::delay_ms(super::xhci::ADDRESS_MS),
        }
        // One that does not even refuse would only take more time.
        if crate::arch::x86::pit::get_ticks().wrapping_sub(start) > 200 {
            break;
        }
    }
    Err("no device descriptor")
}

fn enumerate_at(
    controller: ControllerType,
    hub_addr: u8,
    hub_port: u8,
    speed: UsbSpeed,
    new_addr: u8,
    again: Option<&mut dyn FnMut() -> bool>,
) -> Result<u8, &'static str> {
    use crate::arch::x86::pit::delay_ms;
    // Step 1: the question of Windows, answered with at least one packet. The
    // answer is not needed, but tells the packet size.
    let ask = |address, packet, length| patient_descriptor(controller, address, speed, packet, length);
    let guess = if speed == UsbSpeed::Low { 8 } else { 64 };
    let mut packet = None;
    if let Some(again) = again {
        // A slow device has packets of 8 bytes and would need eight of them.
        let length = if speed == UsbSpeed::Low { 18 } else { 64 };
        packet = ask(0, guess, length).ok().and_then(|d| protocol::packet_size(speed, &d));
        if !again() {
            return Err("gone after the second reset");
        }
        delay_ms(super::xhci::RECOVERY_MS);
    }

    // Step 2: SET_ADDRESS
    let setup_addr = SetupPacket {
        bm_request_type: DIR_HOST_TO_DEVICE,
        b_request: REQ_SET_ADDRESS,
        w_value: new_addr as u16,
        w_index: 0,
        w_length: 0,
    };
    if hid_control_transfer(0, controller, speed, guess, &setup_addr, false, 0).is_err() {
        crate::serial_verbose_println!("  Hub: downstream port {} — SET_ADDRESS failed", hub_port);
        return Err("no answer to SET_ADDRESS");
    }
    super::roots::ROUTES.lock().settle(new_addr);
    delay_ms(super::xhci::ADDRESS_MS);

    // Step 3: GET_DESCRIPTOR full (18 bytes), first 8 if the size is not known
    let max_packet = match packet {
        Some(size) => size,
        None => protocol::packet_size(speed, &ask(new_addr, guess, 8)?).ok_or("invalid packet size")?,
    };
    let dev_data = ask(new_addr, max_packet, 18)?;
    if dev_data.len() < 18 {
        return Err("incomplete device descriptor");
    }

    let vendor_id = u16::from_le_bytes([dev_data[8], dev_data[9]]);
    let product_id = u16::from_le_bytes([dev_data[10], dev_data[11]]);
    let b_device_class = dev_data[4];
    let b_device_sub_class = dev_data[5];
    let b_device_protocol = dev_data[6];
    let b_num_configurations = dev_data[17];

    // Step 4: GET_DESCRIPTOR config header (9 bytes)
    let setup_cfg9 = SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: DESC_CONFIG,
        w_index: 0,
        w_length: 9,
    };
    let cfg_header = match hid_control_transfer(
        new_addr,
        controller,
        speed,
        max_packet,
        &setup_cfg9,
        true,
        9,
    ) {
        Ok(d) if d.len() >= 4 => d,
        _ => {
            crate::serial_verbose_println!("  Hub: device {} — config header failed", new_addr);
            return Err("no configuration");
        }
    };
    let total_len = u16::from_le_bytes([cfg_header[2], cfg_header[3]]);
    if total_len < 9 {
        return Err("invalid configuration");
    }
    let total_len = total_len.min(if controller == ControllerType::Ohci {
        4096
    } else {
        256
    });

    // Step 5: GET_DESCRIPTOR full config
    let setup_cfg_full = SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: DESC_CONFIG,
        w_index: 0,
        w_length: total_len,
    };
    let config_data = match hid_control_transfer(
        new_addr,
        controller,
        speed,
        max_packet,
        &setup_cfg_full,
        true,
        total_len,
    ) {
        Ok(d) if d.len() == total_len as usize => d,
        _ => {
            crate::serial_verbose_println!("  Hub: device {} — full config failed", new_addr);
            return Err("incomplete configuration");
        }
    };

    let interfaces = parse_config(&config_data[..total_len as usize]);

    // Step 6: SET_CONFIGURATION
    let config_val = if config_data.len() > 5 {
        config_data[5]
    } else {
        1
    };
    let setup_setcfg = SetupPacket {
        bm_request_type: DIR_HOST_TO_DEVICE,
        b_request: REQ_SET_CONFIGURATION,
        w_value: config_val as u16,
        w_index: 0,
        w_length: 0,
    };
    if hid_control_transfer(
        new_addr,
        controller,
        speed,
        max_packet,
        &setup_setcfg,
        false,
        0,
    )
    .is_err()
    {
        crate::serial_verbose_println!("  Hub: device {} — SET_CONFIGURATION failed", new_addr);
        return Err("no answer to SET_CONFIGURATION");
    }

    // Determine class
    let dev_class = if b_device_class != 0 {
        b_device_class
    } else {
        interfaces.first().map(|i| i.class).unwrap_or(0)
    };
    let dev_subclass = if b_device_sub_class != 0 {
        b_device_sub_class
    } else {
        interfaces.first().map(|i| i.subclass).unwrap_or(0)
    };
    let dev_protocol = if b_device_protocol != 0 {
        b_device_protocol
    } else {
        interfaces.first().map(|i| i.protocol).unwrap_or(0)
    };

    // As in xhci.rs, numbers from 128 are devices behind hubs.
    let encoded_port = if hub_addr == 0 { hub_port } else { 128 | new_addr };

    let usb_dev = UsbDevice {
        address: new_addr,
        speed,
        port: encoded_port,
        controller,
        max_packet_size: max_packet,
        vendor_id,
        product_id,
        usb_version: u16::from_le_bytes([dev_data[2], dev_data[3]]),
        device_revision: u16::from_le_bytes([dev_data[12], dev_data[13]]),
        device_class: [b_device_class, b_device_sub_class, b_device_protocol],
        ep0_descriptor_size: dev_data[7],
        class: dev_class,
        subclass: dev_subclass,
        protocol: dev_protocol,
        num_configs: b_num_configurations,
        interfaces,
        config_raw: config_data[..total_len as usize].to_vec(),
    };

    crate::serial_verbose_println!(
        "  Hub: enumerated device {} on hub {} port {} ({:04x}:{:04x})",
        new_addr,
        hub_addr,
        hub_port,
        vendor_id,
        product_id
    );

    register_device(usb_dev);
    Ok(encoded_port)
}

// ── Probe ────────────────────────────────────────

/// Called when a Hub interface (class 0x09) is detected.
pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    crate::serial_verbose_println!("  Hub: probing hub at address {}", dev.address);

    let mut hub = HubDevice {
        usb_addr: dev.address,
        controller: dev.controller,
        speed: dev.speed,
        max_packet: dev.max_packet_size,
        port: dev.port,
        num_ports: 0,
        children: [0; 15],
        failures: [0; 15],
        pending: 0,
        debounce: [0; 15],
        status_ep: iface
            .endpoints
            .iter()
            .find(|ep| {
                dev.controller == ControllerType::Xhci
                    && ep.attributes & 3 == 3
                    && ep.address & 0x80 != 0
            })
            .map(|ep| ep.address),
    };

    // Get hub descriptor
    let (num_ports, pwr_delay, think) = match get_hub_descriptor(&hub) {
        Ok(v) => v,
        Err(e) => {
            crate::serial_verbose_println!("  Hub: GET_HUB_DESCRIPTOR failed: {}", e);
            return false;
        }
    };
    hub.num_ports = num_ports;
    crate::serial_verbose_println!(
        "  Hub: {} ports, power-on delay {}ms",
        num_ports,
        pwr_delay as u32 * 2
    );

    if dev.controller == ControllerType::Xhci {
        let depth = match super::xhci::configure_hub(dev.address, num_ports, think) {
            Ok(depth) => depth,
            Err(e) => {
                crate::serial_println!("  Hub: slot configuration failed: {}", e);
                return false;
            }
        };
        if dev.speed == UsbSpeed::Super {
            let setup = SetupPacket {
                bm_request_type: 0x20,
                b_request: 12, // SET_HUB_DEPTH
                w_value: depth as u16,
                w_index: 0,
                w_length: 0,
            };
            if hid_control_transfer(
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
    }

    // Power all ports
    for p in 1..=num_ports {
        let _ = set_port_feature(&hub, p, PORT_POWER);
    }
    crate::arch::x86::pit::delay_ms(pwr_delay as u32 * 2 + 10);

    for port in 1..=num_ports {
        update_port(&mut hub, port, true);
    }
    HUB_DEVICES.lock().push(hub);
    true
}

pub(super) fn detach(port: u8, controller: ControllerType) {
    disconnect(port, controller);
    if controller == ControllerType::Xhci {
        super::xhci::detach(port);
    }
    super::storage::disconnect(port, controller);
    super::cdc_acm::disconnect(port, controller);
    super::cdc_ecm::disconnect(port, controller);
    super::remove_device(port, controller);
}

fn update_port(hub: &mut HubDevice, port: u8, initial: bool) {
    let Ok((status, change)) = get_port_status(hub, port) else {
        return;
    };
    let idx = (port - 1) as usize;
    let connected =
        status & (PORT_STATUS_CONNECTION | PORT_STATUS_OVERCURRENT) == PORT_STATUS_CONNECTION;
    let changed = change & PORT_CHANGE_CONNECTION != 0
        || (hub.children[idx] != 0 && status & PORT_STATUS_ENABLE == 0);
    if change & PORT_CHANGE_CONNECTION != 0
        && clear_port_feature(hub, port, C_PORT_CONNECTION).is_err()
    {
        return;
    }
    if change & 2 != 0 && hub.speed != UsbSpeed::Super {
        let _ = clear_port_feature(hub, port, C_PORT_ENABLE);
    }
    // Acknowledge latched change bits to let the interrupt endpoint idle.
    // USB 3 defines distinct warm reset, link state and config error bits.
    for (bit, selector) in [(3, 19), (4, C_PORT_RESET), (5, 29), (6, 25), (7, 26)] {
        if change & (1 << bit) != 0 && (bit < 5 || hub.speed == UsbSpeed::Super) {
            let _ = clear_port_feature(hub, port, selector);
        }
    }
    if changed || !connected {
        hub.failures[idx] = 0;
        hub.pending &= !(1 << port);
    }
    if !initial && !changed && connected == (hub.children[idx] != 0) {
        return;
    }
    // A quick unplug/replug can present as connected with C_CONNECTION.
    if hub.children[idx] != 0 {
        detach(hub.children[idx], hub.controller);
        hub.children[idx] = 0;
    }
    if !connected || hub.failures[idx] >= 3 {
        return;
    }
    if changed && !initial {
        // Debounce without sleeping the shared HID and Ethernet worker.
        hub.pending |= 1 << port;
        hub.debounce[idx] = crate::arch::x86::pit::get_ticks();
        return;
    }
    if hub.pending & (1 << port) != 0 {
        if crate::arch::x86::pit::get_ticks().wrapping_sub(hub.debounce[idx]) < 100 {
            return;
        }
        hub.pending &= !(1 << port);
    }
    match attach(hub, port) {
        Ok(key) => hub.children[idx] = key,
        Err(e) => {
            hub.failures[idx] += 1;
            crate::serial_verbose_println!("  Hub: port {} enumeration failed: {}", port, e);
            // It may listen to an address that another device gets later. USB 3
            // hubs do not know this request, and there the route counts too.
            if hub.speed != UsbSpeed::Super {
                let _ = clear_port_feature(hub, port, PORT_ENABLE);
            }
        }
    }
}

/// The USB worker serializes topology changes. Never hold the list lock
/// during a control transfer, a reset delay or recursive class probing.
pub fn poll_all(rescan: bool) {
    let count = HUB_DEVICES.lock().len();
    for index in 0..count {
        let Some(mut hub) = HUB_DEVICES.lock().get(index).copied() else {
            break;
        };
        // The interrupt bitmap avoids querying every dock port every 10 ms.
        // Keep a periodic rescan for lost notifications and bounded retries.
        let mut mask = if rescan { u16::MAX } else { 0 };
        if let Some(ep) = hub.status_ep {
            let mut bits = [0; 2];
            let bytes = 1 + (hub.num_ports as usize / 8);
            if let Ok(1..) = super::xhci::poll_in(hub.usb_addr, ep, &mut bits[..bytes]) {
                mask |= u16::from_le_bytes(bits);
            }
        }
        if mask == 0 && hub.pending == 0 {
            continue;
        }
        let now = crate::arch::x86::pit::get_ticks();
        for port in 1..=hub.num_ports {
            let bit = 1 << port;
            if mask & bit != 0
                || (hub.pending & bit != 0
                    && now.wrapping_sub(hub.debounce[port as usize - 1]) >= 100)
            {
                update_port(&mut hub, port, false);
            }
        }
        let mut hubs = HUB_DEVICES.lock();
        if let Some(entry) = hubs
            .iter_mut()
            .find(|h| h.controller == hub.controller && h.usb_addr == hub.usb_addr)
        {
            *entry = hub;
        }
    }
}

/// Retire the entire subtree before releasing the upstream slot.
pub fn disconnect(port: u8, controller: ControllerType) {
    let hub = {
        let mut hubs = HUB_DEVICES.lock();
        let Some(idx) = hubs
            .iter()
            .position(|h| h.port == port && h.controller == controller)
        else {
            return;
        };
        hubs.remove(idx)
    };
    for child in hub.children.into_iter().filter(|&key| key != 0) {
        detach(child, controller);
    }
}
