#[path = "platform_details.rs"]
mod platform_details;
use crate::{
    model::{self, Binding, Class},
    t,
};
use alloc::{format, string::String, vec, vec::Vec};
use libdevices::{icons, names, products};
use anyos_std::{display, sys};

pub struct Device {
    pub key: String,
    pub class: Class,
    pub name: String,
    pub binding: Binding,
    pub eject: Option<u8>,
    pub transport: Option<u8>,
    pub hardware: Option<model::Hardware>,
    /// All identifiers of a PCI device, for Windows packages
    pub board: Option<libinf::Hardware>,
    pub properties: Vec<(&'static str, String)>,
    /// Radio of a wireless network adapter
    pub wireless: bool,
    /// The built-in driver of such an adapter: why it does not run, if so
    pub idle: Option<String>,
}

impl Device {
    fn new(
        key: impl Into<String>,
        class: Class,
        name: impl Into<String>,
        binding: Binding,
    ) -> Self {
        Self {
            key: key.into(),
            class,
            name: name.into(),
            binding,
            eject: None,
            transport: None,
            hardware: None,
            board: None,
            properties: Vec::new(),
            wireless: false,
            idle: None,
        }
    }

    /// The picture for its class, or a better one
    pub fn picture(&self, state: Binding, size: u32) -> Vec<u32> {
        if self.wireless {
            icons::wireless(state, size)
        } else {
            icons::pixels(self.class, state, size)
        }
    }

    fn add(&mut self, field: &'static str, value: impl Into<String>) {
        let value = value.into();
        if !value.is_empty() {
            self.properties.push((field, value));
        }
    }

    fn ids(&mut self, vendor: u16, product: u16, class_label: &'static str, [a, b, c]: [u8; 3]) {
        self.add(
            t("Hardware ID", "Hardware-ID"),
            format!("{vendor:04X}:{product:04X}"),
        );
        self.add(class_label, format!("{a:02X}:{b:02X}:{c:02X}"));
    }
}

fn package_state(status: &str) -> String {
    match status {
        "starting" => t("Starting", "Startet").into(),
        "running" => t("Running", "Läuft").into(),
        _ => status.into(),
    }
}
fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(field.split(|b| *b == 0).next().unwrap_or_default()).into_owned()
}

fn connectors(devices: &mut Vec<Device>, pci: &[sys::PciDeviceInfo], usb: &[sys::UsbInterfaceInfo]) {
    let hosts: Vec<_> = pci.iter().filter(|p| p.class == [12, 3, 0x30]).collect();
    for c in sys::usb_c_connectors().unwrap_or_default() {
        let [bus, device, function] = c.controller;
        if !hosts.iter().any(|p| [p.bus, p.device, p.function] == c.controller) {
            continue;
        }
        let panel = match c.panel {
            0 => t("Top", "Oben"),
            1 => t("Bottom", "Unten"),
            2 => t("Left", "Links"),
            3 => t("Right", "Rechts"),
            4 => t("Front", "Vorne"),
            5 => t("Back", "Hinten"),
            _ => t("Port", "Anschluss"),
        };
        let bdf = format!("{bus:02x}:{device:02x}.{function}");
        let mut d = Device::new(
            format!("usb-c-{bdf}-{}", c.ports[0]),
            Class::Usb,
            format!("USB-C · {panel} · {}", c.ports[0]),
            Binding::Detected,
        );
        d.add(t("Source", "Quelle"), "ACPI _UPC / _PLD");
        let mut modes = String::from("USB 2.0");
        if c.kind != 8 { modes.push_str(" · SuperSpeed"); }
        if c.usb4 { modes.push_str(" · USB4"); }
        if c.displayport { modes.push_str(" · DP Alt Mode"); }
        d.add(t("Firmware capabilities", "Firmware-Angaben"), modes);
        d.add("xHCI", bdf);
        d.add("Retimer", format!("{}", c.retimers));
        let mut ports = String::new();
        for port in c.ports.into_iter().filter(|&p| p != 0) {
            if !ports.is_empty() { ports.push_str(", "); }
            ports.push_str(&format!("{port}"));
        }
        d.add(t("Root ports", "Root-Ports"), ports);
        // A port number is local to the controller named by the firmware.
        if c.first_root != 0 {
            for port in c.ports.into_iter().filter(|p| (1..=32).contains(p)) {
                let Some(key) = c.first_root.checked_add(port - 1) else { continue };
                if let Some(u) = usb.iter().find(|u| u.controller == 3 && u.port == key) {
                    d.add(t("USB device", "USB-Gerät"),
                          format!("{:04X}:{:04X} · Port {port}", u.vendor, u.product));
                }
            }
        }
        devices.push(d);
    }
}

fn hardware(devices: &mut Vec<Device>) {
    let pci = sys::pci_devices().unwrap_or_default();
    for p in &pci {
        let address = format!("{:02x}:{:02x}.{}", p.bus, p.device, p.function);
        let windows = sys::windows_driver_status([p.bus, p.device, p.function]);
        let packaged = windows.as_ref().map(|w| &w[0]).filter(|n| !n.is_empty());
        let name = if let Some(name) = packaged {
            name.clone()
        } else if let Some(product) = products::product(p) {
            String::from(product)
        } else if matches!(p.driver.as_str(), "" | "Driver module") || p.driver.contains(" graphics driver (") {
            products::name(p)
        } else {
            p.driver.clone()
        };
        let mut d = Device::new(
            format!("pci-{address}"),
            products::class(p),
            name,
            products::binding(p),
        );
        d.wireless = p.class[..2] == [2, 0x80];
        platform_details::add(&mut d, p);
        d.hardware = Some(model::Hardware::Pci {
            location: [p.bus, p.device, p.function],
            id: [p.vendor, p.product],
            class: p.class,
        });
        d.board = Some(libinf::Hardware {
            usb: false,
            vendor: p.vendor,
            device: p.product,
            subsystem: p.subsystem,
            revision: p.revision.into(),
        });
        if d.binding.problem() {
            d.add(
                t("Search ID", "Suchkennung"),
                format!(r"PCI\VEN_{:04X}&DEV_{:04X}", p.vendor, p.product),
            );
            if let Some([vendor, product]) = p
                .subsystem
                .filter(|[vendor, _]| !matches!(vendor, 0 | 0xffff))
            {
                d.add(
                    "Subsystem",
                    format!("{vendor:04X}:{product:04X} · SUBSYS_{product:04X}{vendor:04X}"),
                );
            }
        }
        d.ids(p.vendor, p.product, t("Class code", "Klassencode"), p.class);
        d.add(crate::t("Revision", "Revision"), format!("{:02X}", p.revision));
        d.add(t("PCI address", "PCI-Adresse"), address);
        if d.binding.problem() {
            if let Some(header) = p.header_type {
                d.add(t("Header type", "Header-Typ"), format!("0x{header:02X}"));
            }
            if let Some(pin) = p.interrupt_pin {
                let pin = char::from(b'A' + pin - 1);
                let value = match p.interrupt_line {
                    Some(line) => format!("INT{pin} · {} {line}", t("Line", "Leitung")),
                    None => format!("INT{pin}"),
                };
                d.add("INTx", value);
            }
        }
        let foreign = p.driver.strip_prefix("Windows: ");
        d.add(t("Driver", "Treiber"), foreign.unwrap_or(&p.driver));
        if !p.driver.is_empty() {
            d.add(
                t("Driver type", "Treiberart"),
                if foreign.is_some() {
                    t("Windows driver", "Windows-Treiber")
                } else {
                    t("anyOS native", "anyOS-nativ")
                },
            );
        }
        if let Some([_, status]) = windows {
            d.add(t("Windows package", "Windows-Paket"), package_state(&status));
        }
        d.add(t("Device path", "Gerätepfad"), p.path.clone());
        devices.push(d);
    }
    let count = sys::devlist(&mut []) as usize;
    if count > 0 && count <= 4096 {
        let mut buf = vec![0; count * 64];
        let n = sys::devlist(&mut buf) as usize;
        for row in buf.chunks_exact(64).take(n) {
            let path = text(&row[..32]);
            if path.is_empty() || pci.iter().any(|p| p.path == path) {
                continue;
            }
            let driver = text(&row[32..56]);
            let class = model::hal(&path, &driver, row[56]);
            let name = match path.as_str() {
                "/dev/kbd" => t("PS/2 keyboard", "PS/2-Tastatur").into(),
                "/dev/mouse" => t("PS/2 mouse", "PS/2-Maus").into(),
                _ if driver.is_empty() => path.clone(),
                _ => driver.clone(),
            };
            let mut d = Device::new(path.clone(), class, name, Binding::Bound);
            d.add(t("Driver", "Treiber"), driver);
            d.add(t("Device path", "Gerätepfad"), path);
            d.add(t("Source", "Quelle"), "anyOS HAL");
            devices.push(d);
        }
    }

    let usb = sys::usb_interfaces_with_details().unwrap_or_default();
    connectors(devices, &pci, &usb);
    for u in usb {
        let target = u.driver_target();
        let ctrl = match u.controller {
            1 => "UHCI",
            2 => "EHCI",
            3 => "xHCI",
            4 => "OHCI",
            _ => "USB",
        };
        let name = if (u.vendor, u.product) == (0x06cb, 0x00bd) {
            String::from(t("Synaptics fingerprint reader", "Synaptics-Fingerabdruckleser"))
        } else if u.name.is_empty() {
            let (english, german) = names::usb_role(u.class);
            format!("{} · {:04X}:{:04X}", t(english, german), u.vendor, u.product)
        } else {
            u.name
        };
        let name = model::usb_name(name, u.class, u.interface, [t("Bluetooth adapter", "Bluetooth-Adapter"), t("Voice", "Sprache")]);
        let key = format!("usb-{ctrl}-{}-{}-{}", u.port, u.address, u.interface);
        let mut d = Device::new(key, model::usb(u.class), name, u.binding.into());
        d.hardware = Some(model::Hardware::Usb {
            controller: u.controller,
            port: u.port,
            address: u.address,
            interface: u.interface,
            id: [u.vendor, u.product],
            class: u.class,
        });
        if let Some(target) = target {
            d.board = Some(libinf::Hardware {
                usb: true,
                vendor: u.vendor,
                device: u.product,
                subsystem: None,
                revision: target.revision,
            });
            if let Some([name, status]) = sys::windows_driver_status(target.place) {
                if !name.is_empty() {
                    d.name = name;
                }
                d.add(t("Driver type", "Treiberart"), t("Windows driver", "Windows-Treiber"));
                d.add(t("Windows package", "Windows-Paket"), package_state(&status));
            }
        }
        if d.binding.problem() {
            d.add(
                t("Search ID", "Suchkennung"),
                format!(r"USB\VID_{:04X}&PID_{:04X}", u.vendor, u.product),
            );
        }
        d.ids(
            u.vendor,
            u.product,
            t("Interface class", "Interfaceklasse"),
            u.class,
        );
        d.add(
            t("Interface", "Schnittstelle"),
            if u.details.as_ref().is_some_and(|info| info.interfaces > 1) {
                format!("{} · MI_{:02X}", u.interface, u.interface)
            } else {
                format!("{}", u.interface)
            },
        );
        d.add(
            t("Connection", "Anschluss"),
            format!(
                "{ctrl} · Port {} · {} {}",
                u.port,
                t("Address", "Adresse"),
                u.address
            ),
        );
        if d.binding.problem() {
            if let Some(info) = u.details {
                d.add("bcdDevice", format!("0x{:04X}", info.device_revision));
                d.add("bcdUSB", format!("0x{:04X}", info.usb_version));
                let [class, subclass, protocol] = info.device_class;
                d.add(
                    t("Device class code", "Geräteklassencode"),
                    format!("{class:02X}:{subclass:02X}:{protocol:02X}"),
                );
                let speed = match info.speed {
                    1 => "Low-Speed",
                    2 => "Full-Speed",
                    3 => "High-Speed",
                    4 => "SuperSpeed",
                    _ => t("Unknown", "Unbekannt"),
                };
                d.add(t("Bus speed", "Geschwindigkeit"), speed);
                d.add(
                    t("Configuration", "Konfiguration"),
                    format!(
                        "{} · {} {}",
                        info.configuration,
                        info.configurations,
                        t("available", "verfügbar")
                    ),
                );
                d.add(
                    t("Interfaces", "Schnittstellen"),
                    format!(
                        "{} · {}: {}",
                        info.interfaces,
                        t("Settings for this interface", "Einstellungen am Interface"),
                        info.alternate_settings
                    ),
                );
                d.add(
                    t("Endpoints (alt 0)", "Endpunkte (Alt 0)"),
                    format!("{} · EP0: {} B", info.endpoints, info.ep0_packet_size),
                );
                for ep in &info.endpoint_descriptors {
                    let transfer = match ep.attributes & 3 {
                        0 => "Control",
                        1 => "Isochronous",
                        2 => "Bulk",
                        _ => "Interrupt",
                    };
                    let dir = if ep.address & 0x80 != 0 { "IN" } else { "OUT" };
                    d.add(
                        t("Attr / MPS / interval", "Attr / MPS / Intervall"),
                        format!(
                            "0x{:02X} {dir} {transfer} · {:02X}/{:04X}/{:02X}",
                            ep.address, ep.attributes, ep.max_packet_size, ep.interval
                        ),
                    );
                }
            }
        }
        devices.push(d);
    }

    let count = sys::disk_list(&mut []) as usize;
    if count > 0 && count <= 256 {
        let mut buf = vec![0; count * 64];
        // A shorter buffer selects a different ABI stride if a disk arrived.
        if sys::disk_list(&mut buf) as usize == count {
            for row in buf.chunks_exact(64).filter(|r| r[2] == 0xff) {
                let name = text(&row[24..]);
                let name = if name.is_empty() {
                    format!("{} {}", t("Disk", "Datenträger"), row[1])
                } else {
                    name
                };
                let mut d = Device::new(
                    format!("disk-{}", row[0]),
                    Class::Drive,
                    name,
                    Binding::Detected,
                );
                d.transport = Some(row[4]);
                if row[1] != 0 && row[3] & 1 != 0 && matches!(row[4], 1..=4) {
                    d.eject = Some(row[1]);
                }
                let sectors = u64::from_le_bytes(row[16..24].try_into().unwrap());
                d.add(t("Disk number", "Datenträger"), format!("{}", row[1]));
                d.add(
                    t("Capacity", "Kapazität"),
                    format!("{} MiB", sectors / 2048),
                );
                d.add(t("Sectors", "Sektoren"), format!("{sectors}"));
                d.add(
                    t("Transport", "Anbindung"),
                    match row[4] {
                        1 => "ATA",
                        2 => "SATA",
                        3 => "USB",
                        4 => "SD",
                        5 => "iSCSI",
                        6 => "NVMe/TCP",
                        _ => "",
                    },
                );
                devices.push(d);
            }
        }
    }
}

fn platform(devices: &mut Vec<Device>) {
    let cpus = sys::sysinfo(2, &mut []);
    if cpus > 0 && cpus != u32::MAX {
        let mut d = Device::new(
            "cpu",
            Class::Processor,
            t("System processor", "Systemprozessor"),
            Binding::Detected,
        );
        d.add(t("Logical CPUs", "Logische CPUs"), format!("{cpus}"));
        if let Some(info) = sys::cpu_frequency_info() {
            if info.average_mhz > 0 {
                d.add(
                    t("Average clock", "Mittlerer Takt"),
                    format!("{} MHz", info.average_mhz),
                );
            }
        }
        devices.push(d);
    }
    let mut memory = [0; 8];
    if sys::sysinfo(0, &mut memory) == 0 {
        let pages = u32::from_le_bytes(memory[..4].try_into().unwrap());
        if pages > 0 {
            let mut d = Device::new(
                "memory",
                Class::Memory,
                t("System memory", "Systemspeicher"),
                Binding::Detected,
            );
            d.add(t("Total", "Gesamt"), format!("{} MiB", pages / 256));
            d.add(
                t("Free", "Frei"),
                format!(
                    "{} MiB",
                    u32::from_le_bytes(memory[4..].try_into().unwrap()) / 256
                ),
            );
            devices.push(d);
        }
    }
    if let Some(method) = sys::tpm2_start_method() {
        if !devices.iter().any(|d| d.key.starts_with("/dev/tpm")) {
            let mut d = Device::new(
                "tpm2",
                Class::Security,
                "Trusted Platform Module 2.0",
                Binding::Missing,
            );
            d.hardware = Some(model::Hardware::Tpm2 { method });
            d.add(
                t("Search ID", "Suchkennung"),
                format!("ACPI TPM2 start method {method}"),
            );
            d.add(t("Source", "Quelle"), "ACPI TPM2");
            d.add(t("Start method", "Startmethode"), format!("{method}"));
            devices.push(d);
        }
    }
    if let Some(power) = sys::power_sources() {
        if let Some(n) = power.present.filter(|&n| n > 0) {
            let mut d = Device::new(
                "battery",
                Class::Power,
                t("Battery", "Akku"),
                Binding::Detected,
            );
            d.add(t("Present", "Vorhanden"), format!("{n}"));
            if let Some(p) = power.percent {
                d.add(t("Charge", "Ladestand"), format!("{p} %"));
            }
            devices.push(d);
        }
    }
    for (i, speed) in sys::acpi_fans().unwrap_or_default().into_iter().enumerate() {
        let mut d = Device::new(
            format!("fan-{i}"),
            Class::Fans,
            format!("{} {}", t("Fan", "Lüfter"), i + 1),
            Binding::Bound,
        );
        d.add(t("Driver", "Treiber"), "ACPI Fan");
        d.add(
            t("Speed", "Drehzahl"),
            speed
                .map(|v| format!("{v} rpm"))
                .unwrap_or_else(|| t("Unavailable", "Nicht verfügbar").into()),
        );
        devices.push(d);
    }
    devices.extend(sys::thermal_read(64).into_iter().filter_map(temperature));
    for output in display::list(32).iter().filter(|o| o.is_connected()) {
        let path = format!("/dev/monitor{}", output.id);
        let index = devices
            .iter()
            .position(|d| d.key == path)
            .unwrap_or_else(|| {
                devices.push(Device::new(
                    path,
                    Class::Monitor,
                    format!("Monitor {}", output.id + 1),
                    Binding::Detected,
                ));
                devices.len() - 1
            });
        let d = &mut devices[index];
        // The kernel calls every display without a name of its own just "Monitor".
        if d.name == "Monitor" {
            d.name = format!("Monitor {}", output.id + 1);
        }
        d.add(
            t("Resolution", "Auflösung"),
            format!("{} × {}", output.current_w, output.current_h),
        );
        if output.refresh_mhz > 0 {
            d.add(
                t("Refresh rate", "Bildfrequenz"),
                format!("{} Hz", output.refresh_mhz / 1000),
            );
        }
        d.add(
            t("Manufacturer", "Hersteller"),
            text(&output.manufacturer_str()),
        );
    }
}

pub(super) fn temperature(sensor: sys::ThermalEntry) -> Option<Device> {
    let source = match sensor.src_type {
        0 => "Intel CPU",
        1 => "AMD CPU",
        2 => "LM75",
        3 => "SMBus",
        4 => "Intel PCH",
        5 => "Intel Processor Thermal (PCI)",
        6 => "NVMe",
        7 => t("Firmware sensor", "Firmware-Sensor"),
        8 => t("Graphics card", "Grafikkarte"),
        _ => return None,
    };
    let name = format!("{} {}", source, sensor.label().1.unwrap_or(sensor.src_id));
    let mut d = Device::new(name.clone(), Class::Sensors, name, Binding::Detected);
    let v = sensor.temp_x10.unsigned_abs();
    d.add(
        t("Temperature", "Temperatur"),
        format!(
            "{}{}.{:01} °C",
            if sensor.temp_x10 < 0 { "−" } else { "" },
            v / 10,
            v % 10
        ),
    );
    Some(d)
}

pub fn scan() -> Vec<Device> {
    let mut devices = Vec::new();
    hardware(&mut devices);
    platform(&mut devices);
    devices.sort_by_key(|d| d.class);
    devices
}
