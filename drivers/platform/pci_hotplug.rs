// SPDX-License-Identifier: MIT
// PCI Express devices that are plugged in or removed while the system runs.
// Slots with hot-plug support are checked every second. A new device gets
// addresses from the range that the firmware reserved for its slot.
use crate::{
    arch::x86::pit,
    drivers::{
        hal, nt,
        pci::{self, config_access, PciDevice},
        pci_drivers, usb,
    },
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::vec::Vec;
#[path = "pci_ports.rs"]
mod pci_ports;
use pci_ports::Ports;
#[path = "pci_bars.rs"]
mod pci_bars;
use pci_bars::Ranges;

struct Slot {
    /// The bridge above the slot, and its PCI Express capability
    at: (u8, u8, u8),
    capability: u8,
    /// Bus behind it
    bus: u8,
    present: bool,
    awaiting_status: bool,
    /// Switched off on request, the device is still in place
    released: bool,
    pending: Vec<usb::xhci::hotplug::Request>,
    retiring: bool,
    missed_removal: bool,
}
impl Slot {
    fn access(&self, offset: u8, width: u8, value: Option<u32>) -> u32 {
        config_access(self.at.0, self.at.1, self.at.2, offset, width, value).unwrap_or(u32::MAX)
    }
    fn read(&self, offset: u8, width: u8) -> u32 {
        self.access(self.capability + offset, width, None)
    }
    // A failed configuration read says nothing about occupancy or events.
    fn status(&self) -> Option<u32> {
        let status = self.read(0x1a, 2);
        (status < 0xffff).then_some(status)
    }
    fn occupied(&self) -> Option<bool> {
        self.status().map(|status| status & 0x40 != 0)
    }
    fn linked(&self) -> bool {
        let reports = self.read(0x0c, 4) & 1 << 20 != 0;
        !reports || self.read(0x12, 2) & 0x2000 != 0
    }
    fn power(&self, on: bool) {
        // Slot control: power controller, and the light that shows it
        if self.read(0x14, 4) & 2 != 0 {
            let old = self.read(0x18, 2) & !0x0700;
            let new = if on { old | 0x0100 } else { old | 0x0700 };
            self.access(self.capability + 0x18, 2, Some(new));
        }
        self.forget_events();
    }
    /// Events are read by polling. Clear the recorded ones.
    fn forget_events(&self) {
        let Some(status) = self.status() else { return };
        let events = status & 0x011f;
        self.access(self.capability + 0x1a, 2, Some(events));
    }
}

/// Slots behind bridges that announce hot-plug support
fn slots() -> Vec<Slot> {
    let mut found = Vec::new();
    for p in pci::devices().iter().filter(|p| p.header_type & 0x7f == 1) {
        let read = |o, w| config_access(p.bus, p.device, p.function, o, w, None).unwrap_or(0);
        if read(6, 2) & 0x10 == 0 {
            continue;
        }
        let mut next = read(0x34, 1) as u8 & !3;
        for _ in 0..48 {
            if next < 0x40 {
                break;
            }
            let head = read(next, 4);
            if head as u8 == 0x10 {
                // Capability register: slot implemented. Slot capabilities:
                // hot-plug capable.
                let bus = read(0x19, 1) as u8;
                if head >> 16 & 0x100 != 0 && read(next + 0x14, 4) & 0x40 != 0 && bus != 0 {
                    found.push(Slot {
                        at: (p.bus, p.device, p.function),
                        capability: next,
                        bus,
                        present: pci::devices().iter().any(|d| d.bus == bus),
                        awaiting_status: false,
                        released: false,
                        pending: Vec::new(),
                        retiring: false,
                        missed_removal: false,
                    });
                }
                break;
            }
            next = (head >> 8) as u8 & !3;
        }
    }
    found
}

impl Ranges {
    fn of(slot: &Slot) -> Self {
        let range = |offset: u8, high: Option<(u32, u32)>| {
            let v = slot.access(offset, 4, None);
            let (low, up) = high.unwrap_or((0, 0));
            let base = u64::from(v & 0xfff0) << 16 | u64::from(low) << 32;
            let end = u64::from(v & 0xfff0_0000) | 0xf_ffff | u64::from(up) << 32;
            if base == 0 || end <= base || end == u64::MAX { (1, 0) } else { (base, end + 1) }
        };
        let wide = slot.access(0x24, 4, None) & 0xf == 1;
        let high = wide.then(|| (slot.access(0x28, 4, None), slot.access(0x2c, 4, None)));
        Self([range(0x20, None), range(0x24, high)])
    }
}

fn ports(slot: &Slot) -> Ports {
    let mut ports = Ports::new(
        slot.access(4, 2, None),
        slot.access(0x3e, 2, None),
        slot.access(0x1c, 2, None),
        slot.access(0x30, 4, None),
    );
    for p in pci::devices() {
        ports.inventory(p.header_type, &p.bars, |offset| {
            pci::pci_config_read32(p.bus, p.device, p.function, offset)
        });
    }
    ports
}

const BUS_MASTER: u32 = 4;

/// All functions share the slot windows. Do not assign even the first BAR
/// if firmware may still be using an address on another function.
fn idle_functions(bus: u8, count: u8) -> Option<u8> {
    let mut present = 0;
    for function in 0..count {
        if config_access(bus, 0, function, 0, 2, None)? == 0xffff {
            continue;
        }
        let command = config_access(bus, 0, function, 4, 2, None)?;
        if command & BUS_MASTER != 0 {
            return None;
        }
        present |= 1 << function;
    }
    Some(present)
}

/// A shortage of address space skips one function. Lost ownership or
/// inaccessible configuration space stops allocation for the whole slot.
fn assign(bus: u8, function: u8, ranges: &mut Ranges, ports: &mut Ports) -> Option<bool> {
    let command = |v| config_access(bus, 0, function, 4, 2, v);
    let old = command(None)?;
    if old & BUS_MASTER != 0 {
        return None;
    }
    let disabled = old & !3;
    command(Some(disabled))?;
    if command(None)? != disabled {
        return None;
    }
    let mut lost = false;
    let access = |offset, value: Option<u32>| {
        if lost || (value.is_some() && command(None) != Some(disabled)) {
            lost = true;
            return 0;
        }
        config_access(bus, 0, function, offset, 4, value).unwrap_or_else(|| {
            lost = true;
            0
        })
    };
    let assigned = pci_bars::assign(ranges, ports, access);
    (!lost && command(None) == Some(disabled)).then_some(assigned)
}

fn added(slot: &mut Slot) {
    slot.power(true);
    for _ in 0..20 {
        pause(100);
        if slot.linked() {
            break;
        }
    }
    // The standard gives a device a second after its reset.
    pause(1000);
    let mut ranges = Ranges::of(slot);
    let mut ports = ports(slot);
    let first = config_access(slot.bus, 0, 0, 0, 4, None).unwrap_or(u32::MAX);
    if first == u32::MAX {
        crate::serial_println!("PCI: slot on bus {:02x} does not answer", slot.bus);
        return;
    }
    let Some(header) = config_access(slot.bus, 0, 0, 0x0e, 1, None) else { return };
    if header == 0xff {
        return;
    }
    let count = if header & 0x80 != 0 { 8 } else { 1 };
    let Some(present) = idle_functions(slot.bus, count) else {
        crate::serial_println!("PCI: slot still active or inaccessible, leaving resources alone");
        return;
    };
    for function in 0..count {
        if present & (1 << function) == 0 {
            continue;
        }
        let read = |o, w| config_access(slot.bus, 0, function, o, w, None).unwrap_or(u32::MAX);
        let header = read(0x0e, 1);
        if read(0, 2) >= 0xffff || header >= 0xff {
            return;
        }
        if header & 0x7f != 0 {
            crate::serial_println!("PCI: a bridge was plugged in, devices behind it stay unused");
            continue;
        }
        let Some(assigned) = assign(slot.bus, function, &mut ranges, &mut ports) else {
            crate::serial_println!("PCI: configuration changed during address assignment");
            return;
        };
        if !assigned {
            crate::serial_println!("PCI: could not assign address space for a new device");
            continue;
        }
        let Some(p) = pci::add(slot.bus, 0, function) else { return };
        crate::serial_println!(
            "PCI: {:04x}:{:04x} plugged in at {:02x}:00.{}",
            p.vendor_id, p.device_id, p.bus, function
        );
        bind(slot, &p);
    }
}
/// Built-in network and USB drivers first, then the driver packages
fn bind(slot: &mut Slot, p: &PciDevice) {
    nt::plugging();
    if p.class_code == 2 && !nt::claims(p) {
        if let Some(driver) = pci_drivers::probe_exact(p) {
            hal::register_hotplug_pci(driver, p.clone());
            return;
        }
    }
    if p.class_code == 0x0c && !nt::claims(p) {
        if let Some(request) = usb::xhci::hotplug::change(p, true) {
            slot.pending.push(request);
            return;
        }
    }
    nt::plugged(p);
}

fn unbind(p: &PciDevice) {
    crate::drivers::network::unplug_wired((p.bus, p.device, p.function));
    drop(hal::take_pci_driver(p));
}

/// A busy USB controller delays only its own slot. Keep PCI resources
/// assigned until every function has stopped using them.
fn collect_replies(slot: &mut Slot) {
    let lost = slot.missed_removal;
    slot.pending.retain(|request| {
        let Some(handled) = request.result() else { return true };
        let p = &request.pci;
        if request.inserted {
            if !lost && !handled && pci::revalidate(p).is_some_and(|now| now.bars == p.bars) {
                nt::plugged(p);
            }
        } else {
            if !handled {
                unbind(p);
            }
            pci::remove(p);
        }
        false
    });
}

fn ready(slot: &mut Slot) -> bool {
    collect_replies(slot);
    if !slot.pending.is_empty() {
        return false;
    }
    if slot.retiring {
        slot.power(false);
        slot.retiring = false;
    }
    true
}

fn removed(slot: &mut Slot) {
    slot.retiring = true;
    let bus = slot.bus;
    for p in pci::devices().into_iter().filter(|p| p.bus == bus) {
        crate::serial_println!("PCI: {:04x}:{:04x} removed", p.vendor_id, p.device_id);
        if !nt::unplugged(&p) {
            if let Some(request) = usb::xhci::hotplug::change(&p, false) {
                slot.pending.push(request);
                continue;
            }
            unbind(&p);
        }
        pci::remove(&p);
    }
    ready(slot);
}

fn pause(ms: u32) {
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ms * pit::TICK_HZ / 1000));
}

static SLOTS: Spinlock<Vec<Slot>> = Spinlock::new(Vec::new());
// A boot device on a bridge that never reports presence must be left
// alone. If the first read failed, retry before trusting a removal or button.
fn prepare(slot: &mut Slot) -> bool {
    let Some(status) = slot.status() else {
        slot.awaiting_status = true;
        return true;
    };
    if slot.present && status & 0x40 == 0 {
        return false;
    }
    slot.access(slot.capability + 0x1a, 2, Some(status & 0x011f));
    slot.awaiting_status = false;
    true
}

/// Called once after the devices of the start have their drivers.
pub(crate) fn start() {
    let mut found = slots();
    found.retain_mut(prepare);
    if found.is_empty() {
        return;
    }
    crate::serial_println!("PCI: {} slot(s) with hot-plug support", found.len());
    *SLOTS.lock() = found;
    scheduler::spawn_worker(watch, 40, "pci_hotplug");
}
extern "C" fn watch() {
    let mut slots = core::mem::take(&mut *SLOTS.lock());
    loop {
        scan(&mut slots);
        pause(1000);
    }
}

fn scan(slots: &mut [Slot]) {
    for slot in slots {
        if slot.awaiting_status {
            if !prepare(slot) {
                // A failed initial read can hide a real removal. Require
                // stable absence and loss of all original functions.
                pause(200);
                if slot.occupied() == Some(false) && !pci::devices().iter()
                    .any(|p| p.bus == slot.bus && pci::revalidate(p).is_some())
                {
                    slot.awaiting_status = false;
                    slot.present = false;
                    removed(slot);
                }
            }
            continue;
        }
        let Some(status) = slot.status() else {
            // Completed removals need no access to the slot. Power control
            // and new bindings must wait for a valid sample.
            if slot.retiring {
                collect_replies(slot);
            }
            continue;
        };
        let now = status & 0x40 != 0;
        // A release can be followed by a physical replacement before the
        // USB worker replies. Remember an empty slot even while still busy.
        if slot.present && !slot.pending.is_empty() && !slot.missed_removal && !now {
            pause(200);
            slot.missed_removal = slot.occupied() == Some(false);
            if slot.missed_removal {
                for request in &slot.pending {
                    request.cancel_insertion();
                }
            }
        }
        if !ready(slot) {
            continue;
        }
        if core::mem::take(&mut slot.missed_removal) {
            slot.present = false;
            if !slot.released {
                // Insertion finished after the device was pulled.
                removed(slot);
            }
            slot.released = false;
            continue;
        }
        // Acknowledge only the button observed in this occupancy sample.
        if status & 1 != 0 {
            slot.access(slot.capability + 0x1a, 2, Some(1));
            if now && slot.present && !slot.released {
                removed(slot);
                slot.released = true;
            }
        }
        if now == slot.present {
            continue;
        }
        // Contacts bounce.
        pause(200);
        if slot.occupied() != Some(now) {
            continue;
        }
        slot.present = now;
        if now {
            added(slot);
        } else if !slot.released {
            removed(slot);
        }
        slot.released = false;
    }
}
