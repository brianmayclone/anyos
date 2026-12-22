// SPDX-License-Identifier: MIT
//! Which devices can lose their power and be brought back. A computer only
//! suspends to RAM if every device in use is listed here. Otherwise it stays
//! in the lighter sleep that keeps the devices running.
use super::{audio, gpu, hal, module, network, pci, storage, usb};
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, vec::Vec};

pub(crate) struct Ops {
    /// Name of the driver in the device list
    name: &'static str,
    /// Something of this device that a sleep without power would destroy
    busy: fn() -> bool,
    /// Runs before the other CPUs stop, and may wait. `late` always follows.
    early: fn(),
    /// Finish what is under way and stop the device. No interrupts, no other
    /// thread. False if it cannot stop now.
    stop: fn() -> bool,
    /// Bring it back, also after a sleep that did not happen
    start: fn(),
    /// The same for what has to wait. Threads and interrupts are back.
    late: fn(),
}
fn nothing() {}
fn at_once() -> bool {
    true
}
fn never() -> bool {
    false
}
const PASSIVE: Ops = Ops { name: "", busy: never, early: nothing, stop: at_once, start: nothing, late: nothing };

static KNOWN: &[Ops] = &[
    Ops { name: "AHCI SATA Controller", stop: storage::ahci::power::stop, start: storage::ahci::power::start, ..PASSIVE },
    Ops {
        name: "NVMe Controller",
        early: storage::hold,
        stop: storage::nvme::stop,
        start: storage::nvme::start,
        late: storage::let_go,
        ..PASSIVE
    },
    Ops {
        name: "xHCI USB Controller",
        busy: usb::storage::mounted,
        stop: usb::xhci::power_off,
        late: usb::xhci::power_back,
        ..PASSIVE
    },
    Ops { name: "Intel HDA Audio", stop: audio::hda::power_off, late: audio::hda::power_back, ..PASSIVE },
    Ops { name: "VirtIO Net", stop: network::virtio_net::stop, start: network::virtio_net::start, ..PASSIVE },
    Ops { name: E1000[0], early: release_e1000, late: restart_e1000, ..PASSIVE },
    Ops { name: E1000[1], early: release_e1000, late: restart_e1000, ..PASSIVE },
    Ops { name: "Bochs/QEMU VGA", late: gpu::power_back, ..PASSIVE },
    Ops { name: "PS/2 Keyboard", late: crate::boot::x86::platform::wake_legacy_input, ..PASSIVE },
    // Registers of these are read or set up again with every access.
    Ops { name: "PS/2 Mouse", ..PASSIVE },
    Ops { name: "SMBus Controller", ..PASSIVE },
    Ops { name: "Serial Port (COM1)", ..PASSIVE },
    Ops { name: "Monitor", ..PASSIVE },
];

/// This adapter starts from the beginning. The network stack treats it like one
/// that was unplugged, so it asks for a new address.
const E1000: [&str; 2] = ["Intel E1000", "Intel 82574L"];
static RELEASED: Spinlock<Option<pci::PciDevice>> = Spinlock::new(None);
fn release_e1000() {
    let found = pci::devices().into_iter().find_map(|p| {
        let name = hal::pci_driver_name(&p)?;
        E1000.contains(&name.as_str()).then_some((p, name))
    });
    if let Some((p, name)) = found {
        if network::retire_wired(&name) {
            drop(hal::take_pci_driver(&p));
            *RELEASED.lock() = Some(p);
        }
    }
}
fn restart_e1000() {
    let Some(p) = RELEASED.lock().take() else { return };
    match super::pci_drivers::probe_exact(&p) {
        Some(driver) => hal::register_device("/dev/net0", driver, Some(p)),
        None => crate::serial_println!("[sleep] the network adapter did not come back"),
    }
}

/// Cards whose driver is a module that knows how to do this. They are not in
/// the device list.
static MODULES: Ops = Ops {
    name: "driver modules",
    early: module::power::early,
    stop: module::power::ready,
    late: module::power::late,
    ..PASSIVE
};

pub(crate) struct Set(Vec<&'static Ops>);

impl Set {
    /// Everything in use, or the name of the device that stands in the way
    pub(crate) fn collect() -> Result<Self, String> {
        let mut set = Vec::new();
        let mut bound = Vec::new();
        for (name, at) in hal::drivers() {
            let Some(ops) = KNOWN.iter().find(|k| k.name == name) else { return Err(name) };
            if (ops.busy)() {
                return Err(name + " is in use");
            }
            if !set.iter().any(|o: &&Ops| core::ptr::eq(*o, ops)) {
                set.push(ops);
            }
            bound.extend(at);
        }
        for d in pci::devices().iter().filter(|d| d.class_code != 6) {
            let at = (d.bus, d.device, d.function);
            // A device that may write to memory belongs to somebody. A display
            // that only the firmware has set up would stay dark.
            let used = d.class_code == 3 || pci::pci_config_read16(at.0, at.1, at.2, 4) & 4 != 0;
            if module::power::covers(at) {
                if !set.iter().any(|o: &&Ops| core::ptr::eq(*o, &MODULES)) {
                    set.push(&MODULES);
                }
            } else if used && !bound.contains(&at) {
                return Err(alloc::format!(
                    "{:04x}:{:04x} class {:02x}{:02x}",
                    d.vendor_id, d.device_id, d.class_code, d.subclass
                ));
            }
        }
        Ok(Self(set))
    }
    /// Whether all of them stopped, and how many did
    pub(crate) fn stop(&self) -> (bool, usize) {
        let done = self.0.iter().take_while(|o| (o.stop)()).count();
        (done == self.0.len(), done)
    }
    pub(crate) fn start(&self, stopped: usize) {
        self.0[..stopped].iter().rev().for_each(|o| (o.start)());
    }
    pub(crate) fn early(&self) {
        self.0.iter().for_each(|o| (o.early)());
    }
    pub(crate) fn late(&self) {
        self.0.iter().for_each(|o| (o.late)());
    }
}
