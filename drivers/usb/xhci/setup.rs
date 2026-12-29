//! Setting up a new device: a slot, the first questions, its configuration.
//!
//! For the ports of the controller and for those of hubs. The port was reset
//! before, and the class drivers start afterwards.
use super::*;

impl XhciController {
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
    pub(super) fn greet(&mut self, path: Path, psi: u32, addr: u8) -> ResultHC<u16> {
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
        let mut config_raw = self.configuration(idx, 0)?;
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
        let uas = if speed == UsbSpeed::Super {
            super::uas::layout(&config_raw, true)
        } else {
            None
        };
        self.step = "endpoints";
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
pub(in crate::drivers::usb) fn configure_hub(addr: u8, ports: u8, think: u8) -> ResultHC<u8> {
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
pub(in crate::drivers::usb) fn greet_downstream(parent: u8, port: u8, speed: UsbSpeed) -> ResultHC<u16> {
    let mut guard = XHCI_CTRL.lock();
    let addr = guard.spare_address()?;
    let ctrl = guard.owner_mut(parent).ok_or("xHCI not initialized")?;
    let (path, psi) = ctrl.child(parent, port, speed)?;
    ctrl.greet(path, psi, addr)
}

pub(in crate::drivers::usb) fn downstream(parent: u8, port: u8, speed: UsbSpeed, known: Option<u16>) -> ResultHC<UsbDevice> {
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

    pub(super) fn attach(&mut self, path: Path, psi: u32, addr: u8, known: Option<u16>) -> ResultHC<UsbDevice> {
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
