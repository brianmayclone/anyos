//! Setting up a new device: a slot, the first questions, its configuration.
//!
//! For the ports of the controller and for those of hubs. The port was reset
//! before, and the class drivers start afterwards. All other devices go on
//! meanwhile. Only one device at a time may listen to address zero, so this
//! belongs to the USB worker, or to the scan when a controller starts.
use super::talk::{Device, Host};
use super::*;

/// The speed, and the first guess for the packets of the control endpoint
fn speed(psi: u32, known: Option<u16>) -> ResultHC<(UsbSpeed, u16)> {
    Ok(match psi {
        PSI_LOW => (UsbSpeed::Low, 8),
        // Some devices send their whole description, however little was
        // asked for. That is an error with a size below the real one.
        PSI_FULL => (UsbSpeed::Full, known.unwrap_or(64)),
        PSI_HIGH => (UsbSpeed::High, 64),
        PSI_SUPER..=15 => (UsbSpeed::Super, 512),
        _ => return Err("xHCI: unknown port speed"),
    })
}

/// A slot for a new device, which is given up unless `keep` is called.
struct New {
    device: Device,
    id: u8,
    kept: bool,
}

impl New {
    /// `silent` leaves the device at address zero. `packet` belongs to its
    /// control endpoint.
    fn address(host: Host, path: Path, psi: u32, [addr, port]: [u8; 2], silent: bool, packet: u16) -> ResultHC<Self> {
        host.with(|ctrl| {
            ctrl.collect_disabled()?;
            ctrl.step = "address";
            ctrl.named = Named(None);
            if ctrl.slots.iter().any(|s| s.path == path) { Err("xHCI: unavailable route") } else { Ok(()) }
        })?;
        let context = Page::new()?;
        let mut endpoints = core::array::from_fn(|_| None);
        endpoints[1] = Some(Ring::new()?);
        let id = host.command(TRB_ENABLE_SLOT, 0, None)?;
        if id == 0 {
            return Err("xHCI: invalid slot ID");
        }
        let attachment = NEXT_ATTACHMENT.fetch_add(1, Ordering::Relaxed);
        let slot = Slot {
            attachment,
            id,
            addr,
            path,
            port,
            psi,
            hub_ports: 0,
            think: 0,
            packet,
            context,
            question: None,
            disabling: None,
            endpoints,
        };
        host.with(|ctrl| {
            // Enable Slot may have reused an ID before its previous owner
            // returned from the disable wait. Clear the old mapping first.
            ctrl.collect_disabled()?;
            if ctrl.slots.iter().any(|s| s.id == id) {
                ctrl.switch_off("slot ID still in use");
                return Err(HALTED);
            }
            ctrl.dcbaa.put64(id as usize * 8, slot.context.0);
            ctrl.slots.push(slot);
            Ok(())
        })?;
        let new = Self { device: Device { host, attachment }, id, kept: false };
        // Address Device with BSR clear performs SET_ADDRESS on the bus.
        // Our USB address is only a key for looking up this hardware slot.
        let input = new.device.with(|ctrl, idx| {
            ctrl.input.clear();
            ctrl.slot_input(idx, psi, 1, 1 << 1);
            ctrl.endpoint_input(idx, 1, 4, packet);
            ctrl.take_input()
        })?;
        new.command(TRB_ADDRESS_DEVICE, if silent { TRB_BSR } else { 0 }, input)?;
        Ok(new)
    }

    fn command(&self, kind: u32, flags: u32, input: Page) -> ResultHC<()> {
        self.device.host.command(kind, u32::from(self.id) << 24 | flags, Some(input)).map(|_| ())
    }

    fn step(&self, step: &'static str) -> ResultHC<()> {
        self.device.with(|ctrl, _| {
            ctrl.step = step;
            Ok(())
        })
    }

    fn descriptor(&self, kind: u16, bytes: u16) -> ResultHC<Vec<u8>> {
        let data = self.device.ask(&question(kind, bytes), &[])?;
        if data.len() < bytes as usize || data.len() < 2 || data[1] != (kind >> 8) as u8 {
            return Err("xHCI: invalid USB descriptor");
        }
        Ok(data)
    }

    /// Ask again while it does not answer. It may still be busy with its
    /// address, or with its own start.
    fn patient_descriptor(&self, kind: u16, bytes: u16) -> ResultHC<Vec<u8>> {
        for _ in 0..2 {
            match self.descriptor(kind, bytes) {
                Err(NO_ANSWER) => settle_ms(ADDRESS_MS),
                other => return other,
            }
        }
        self.descriptor(kind, bytes)
    }

    fn configuration(&self, number: u8) -> ResultHC<Vec<u8>> {
        let kind = DESC_CONFIG | u16::from(number);
        let head = match self.patient_descriptor(kind, 9) {
            // Windows asks for so much at once. Some devices were never tried
            // with anything else.
            Err(NO_ANSWER) => self.device.ask(&question(kind, 255), &[])?,
            other => other?,
        };
        if head.len() < 9 || head[..2] != [9, (DESC_CONFIG >> 8) as u8] {
            return Err("xHCI: invalid configuration");
        }
        let total = u16::from_le_bytes([head[2], head[3]]);
        if !(9..=4096).contains(&total) || head[5] == 0 {
            return Err("xHCI: invalid configuration");
        }
        if head.len() >= total as usize {
            return Ok(head[..total as usize].to_vec());
        }
        self.step("whole configuration")?;
        let data = self.patient_descriptor(kind, total)?;
        if data[..9] != head[..9] {
            return Err("xHCI: inconsistent configuration");
        }
        Ok(data)
    }

    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for New {
    fn drop(&mut self) {
        if !self.kept {
            self.device.give_up();
        }
    }
}

fn question(kind: u16, bytes: u16) -> SetupPacket {
    SetupPacket {
        bm_request_type: DIR_DEVICE_TO_HOST,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: kind,
        w_index: 0,
        w_length: bytes,
    }
}

/// Windows and Linux first ask for 64 bytes of the description at address
/// zero, whatever its real length, and then reset the port again. Many
/// devices were never tried with anything else. Returns the packet size of
/// the control endpoint. The caller resets the port in any case.
pub(super) fn greet(host: Host, path: Path, psi: u32) -> ResultHC<u16> {
    let result = first_question(host, path, psi);
    let _ = host.with(|ctrl| {
        ctrl.hello = result.err().unwrap_or("answered");
        Ok(())
    });
    result
}

fn first_question(host: Host, path: Path, psi: u32) -> ResultHC<u16> {
    let (_, packet) = speed(psi, None)?;
    let addr = XHCI_CTRL.lock().spare_address()?;
    // It is given up at once, so no port belongs to it.
    let new = New::address(host, path, psi, [addr, 0], true, packet)?;
    let mut last = NO_ANSWER;
    for _ in 0..3 {
        match new.device.ask(&question(DESC_DEVICE, 64), &[]).map(|d| link::packet_size(psi, &d)) {
            Ok(Some(size)) => return Ok(size),
            Ok(None) => last = "xHCI: invalid USB descriptor",
            Err(error) => last = error,
        }
        // A timeout takes the slot away.
        if new.device.with(|_, _| Ok(())).is_err() {
            break;
        }
        settle_ms(ADDRESS_MS);
    }
    Err(last)
}

/// Set up the device at the end of `path`. `known` is the packet size that it
/// already named, `addr` the address that it keeps after a reset.
pub(super) fn attach(host: Host, path: Path, psi: u32, addr: Option<u8>, known: Option<u16>) -> ResultHC<UsbDevice> {
    // USB class drivers identify attachments by an 8-bit port.
    // Root ports occupy 1..=128. Each external device gets a separate
    // key in 129..=255, independent of the route used in the slot.
    let base = host.with(|ctrl| Ok(ctrl.port_base))?;
    let port = |addr| if path.depth == 0 { base + path.root + 1 } else { 128 + addr };
    if let Some(addr) = addr {
        return enumerate(host, path, psi, [addr, port(addr)], known);
    }
    let addr = {
        let mut registry = XHCI_CTRL.lock();
        let addr = registry.new_address()?;
        registry.ports[addr as usize] = port(addr);
        addr
    };
    let result = enumerate(host, path, psi, [addr, port(addr)], known);
    if result.is_err() {
        XHCI_CTRL.lock().ports[addr as usize] = 0;
    }
    result
}

fn enumerate(host: Host, path: Path, psi: u32, [addr, port]: [u8; 2], known: Option<u16>) -> ResultHC<UsbDevice> {
    let (speed, initial) = speed(psi, known)?;
    let new = New::address(host, path, psi, [addr, port], false, initial)?;
    let id = new.id;
    settle_ms(ADDRESS_MS);

    let mps = match known {
        Some(_) => initial,
        None => {
            new.step("packet size")?;
            let head = new.patient_descriptor(DESC_DEVICE, 8)?;
            link::packet_size(psi, &head).ok_or("xHCI: invalid control packet size")?
        }
    };
    if mps != initial {
        let input = new.device.with(|ctrl, idx| {
            ctrl.input.clear();
            ctrl.input.put32(4, 1 << 1);
            ctrl.endpoint_input(idx, 1, 4, mps);
            ctrl.slots[idx].packet = mps;
            ctrl.take_input()
        })?;
        new.command(TRB_EVALUATE_CONTEXT, 0, input)?;
    }
    new.step("description")?;
    let raw = new.patient_descriptor(DESC_DEVICE, 18)?;
    let desc = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const DeviceDescriptor) };
    let named = Named(Some((desc.id_vendor, desc.id_product)));
    new.device.with(|ctrl, _| {
        ctrl.named = named;
        Ok(())
    })?;
    new.step("configuration")?;
    let mut config_raw = new.configuration(0)?;
    let mut interfaces = parse_config(&config_raw);
    // Some USB network functions put RNDIS first and CDC Ethernet in a
    // second configuration. Never turn a network function into a UART.
    // Leave composites with other usable functions on the default.
    // The adapters of most docks (Realtek RTL8153 and RTL8156) start with
    // a mode only their vendor's driver understands and offer CDC second.
    let vendor_only = interfaces.iter().all(|i| i.class == 255)
        && !interfaces.iter().any(|i| super::cdc_ecm::known_adapter(desc.id_vendor, desc.id_product, i));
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
            let candidate = new.configuration(number)?;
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
    let uas = if speed == UsbSpeed::Super {
        super::uas::layout(&config_raw, true)
    } else {
        None
    };
    new.step("endpoints")?;
    let input = new.device.with(|ctrl, idx| match ctrl.prepare_endpoints(idx, psi, &interfaces, uas)? {
        true => ctrl.take_input().map(Some),
        false => Ok(None),
    })?;
    if let Some(input) = input {
        new.command(TRB_CONFIG_ENDPOINT, 0, input)?;
    }
    new.step("start")?;
    let start = SetupPacket {
        bm_request_type: DIR_HOST_TO_DEVICE,
        b_request: REQ_SET_CONFIGURATION,
        w_value: value,
        w_index: 0,
        w_length: 0,
    };
    new.device.ask(&start, &[])?;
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
    new.keep();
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

/// Update the configured hub before addressing any of its children.
pub(in crate::drivers::usb) fn configure_hub(addr: u8, ports: u8, think: u8) -> ResultHC<u8> {
    let device = Device::find(addr)?;
    let (id, depth, input) = device.with(|ctrl, idx| {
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
        Ok((id, depth, ctrl.take_input()?))
    })?;
    device.host.command(TRB_CONFIG_ENDPOINT, u32::from(id) << 24, Some(input))?;
    Ok(depth)
}

/// The first question to a device behind a hub, see `greet`.
pub(in crate::drivers::usb) fn greet_downstream(parent: u8, port: u8, speed: UsbSpeed) -> ResultHC<u16> {
    let (host, path, psi) = child(parent, port, speed)?;
    greet(host, path, psi)
}

pub(in crate::drivers::usb) fn downstream(parent: u8, port: u8, speed: UsbSpeed, known: Option<u16>) -> ResultHC<UsbDevice> {
    let (host, path, psi) = child(parent, port, speed)?;
    attach(host, path, psi, None, known)
}

fn child(parent: u8, port: u8, speed: UsbSpeed) -> ResultHC<(Host, Path, u32)> {
    let hub = Device::find(parent)?;
    hub.with(|ctrl, idx| {
        let slot = &ctrl.slots[idx];
        if port > slot.hub_ports || (slot.psi >= PSI_SUPER) != (speed == UsbSpeed::Super) {
            return Err("xHCI: invalid downstream port or speed");
        }
        let tt = (slot.psi == PSI_HIGH && matches!(speed, UsbSpeed::Low | UsbSpeed::Full))
            .then_some(slot.id);
        let path = slot.path.child(port, tt).ok_or("xHCI: invalid route")?;
        Ok((hub.host, path, renew::psi(speed)))
    })
}
