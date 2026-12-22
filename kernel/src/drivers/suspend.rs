// SPDX-License-Identifier: MIT
//! Which devices can lose their power and be brought back. A computer only
//! suspends to RAM if every device in use is listed here. Otherwise it stays
//! in the lighter sleep that keeps the devices running.
use super::{gpu, hal, network, pci, storage};
use alloc::{string::String, vec::Vec};

pub(crate) struct Ops {
    /// Name of the driver in the device list
    name: &'static str,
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
const PASSIVE: Ops = Ops { name: "", stop: at_once, start: nothing, late: nothing };

static KNOWN: &[Ops] = &[
    Ops { name: "AHCI SATA Controller", stop: storage::ahci::power::stop, start: storage::ahci::power::start, ..PASSIVE },
    Ops { name: "VirtIO Net", stop: network::virtio_net::stop, start: network::virtio_net::start, ..PASSIVE },
    Ops { name: "Bochs/QEMU VGA", late: gpu::power_back, ..PASSIVE },
    Ops { name: "PS/2 Keyboard", late: crate::boot::x86::platform::wake_legacy_input, ..PASSIVE },
    // Registers of these are read or set up again with every access.
    Ops { name: "PS/2 Mouse", ..PASSIVE },
    Ops { name: "SMBus Controller", ..PASSIVE },
    Ops { name: "Serial Port (COM1)", ..PASSIVE },
    Ops { name: "Monitor", ..PASSIVE },
];

pub(crate) struct Set(Vec<&'static Ops>);

impl Set {
    /// Everything in use, or the name of the device that stands in the way
    pub(crate) fn collect() -> Result<Self, String> {
        let mut set = Vec::new();
        let mut bound = Vec::new();
        for (name, at) in hal::drivers() {
            let Some(ops) = KNOWN.iter().find(|k| k.name == name) else { return Err(name) };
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
            if used && !bound.contains(&at) {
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
    pub(crate) fn late(&self) {
        self.0.iter().for_each(|o| (o.late)());
    }
}
