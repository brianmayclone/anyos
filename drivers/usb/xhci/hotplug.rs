// SPDX-License-Identifier: MIT
//! PCI changes run on the USB worker, between scans. No controller can
//! disappear underneath a port reset or a hub scan that dropped XHCI_CTRL.
use super::*;
use crate::drivers::{hal, pci};
use crate::sync::mutex::Mutex;

mod changes;
pub(crate) use changes::Request;

static CHANGES: changes::Changes = changes::Changes::new();
pub(super) static TOPOLOGY: Mutex<()> = Mutex::new(());

pub(crate) fn change(pci: &PciDevice, inserted: bool) -> Option<Request> {
    CHANGES.change(pci, inserted)
}

pub(in crate::drivers::usb) fn service() {
    CHANGES.service(apply);
}

fn apply(pci: PciDevice, inserted: bool) -> bool {
    if inserted {
        // A plug event may predate the USB worker or a long enumeration.
        let current = || pci::revalidate(&pci).is_some_and(|now| now.bars == pci.bars);
        if !current() {
            // Do not hand a stale identity to a driver package either.
            true
        } else if let Some(driver) = super::super::probe(&pci) {
            hal::register_pci_binding(driver, pci);
            true
        } else {
            // Offer a failed probe to a package only if still present and quiet.
            !stop_dma(&pci) || !current()
        }
    } else {
        remove(&pci)
    }
}

fn remove(pci: &PciDevice) -> bool {
    let bdf = [pci.bus, pci.device, pci.function];
    let (ctrl, quiet) = {
        let _topology = TOPOLOGY.lock();
        let mut guard = XHCI_CTRL.lock();
        let Some(index) = guard.hosts.iter().position(|c| c.bdf == bdf) else {
            return false;
        };
        // A release button can request removal while the device is live.
        // Quiesce DMA before a waiter can observe the missing generation.
        let ctrl = &mut guard.hosts[index];
        if pci::revalidate(pci).is_some_and(|now| now.bars == pci.bars) {
            ctrl.switch_off("PCI removal");
        }
        // BARs may have moved. Disable DMA in configuration space even
        // then, without touching the old registers or a replacement card.
        let quiet = stop_dma(pci);
        (guard.hosts.swap_remove(index), quiet)
    };
    for port in 1..=ctrl.n_ports {
        super::super::hub::detach(ctrl.port_base + port, ControllerType::Xhci);
    }
    hal::unregister_pci_bus(pci);
    if !quiet {
        crate::serial_println!("  xHCI: PCI DMA stop unconfirmed, keeping controller memory");
        core::mem::forget(ctrl);
    }
    true
}

fn stop_dma(pci: &PciDevice) -> bool {
    if pci::revalidate(pci).is_none() {
        return true;
    }
    super::super::cut_off([pci.bus, pci.device, pci.function]);
    pci_config_read32(pci.bus, pci.device, pci.function, 4) & 4 == 0
        || pci::revalidate(pci).is_none()
}

// MMIO mappings are permanent. A PCI slot commonly gets the same BAR again.
static MAPPINGS: Spinlock<Vec<(u64, u64)>> = Spinlock::new(Vec::new());
pub(super) fn mapping(bar: u64) -> Option<u64> {
    if let Some((_, base)) = MAPPINGS.lock().iter().find(|(phys, _)| *phys == bar) {
        return Some(*base);
    }
    let base = virtual_mem::map_mmio(PhysAddr::new(bar), XHCI_MMIO_PAGES)?.as_u64();
    MAPPINGS.lock().push((bar, base));
    Some(base)
}
