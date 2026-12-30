// SPDX-License-Identifier: MIT
//! Initial PCI probe and registration of an xHCI controller.
use super::*;

pub fn init_controller(pci: &PciDevice) -> bool {
    probe(pci).is_ok()
}

pub(super) enum Failure {
    Firmware,
    Owned,
}

pub(super) fn probe(pci: &PciDevice) -> Result<(), Failure> {
    // BAR0 = MMIO base (64-bit BAR possible)
    let bar0 = pci.bars[0] as u64;
    let bar1 = pci.bars[1] as u64;
    let phys_base = if bar0 & 0x4 != 0 {
        // 64-bit BAR
        (bar1 << 32) | (bar0 & !0xF)
    } else {
        bar0 & !0xF
    };

    if phys_base == 0 || !matches!(bar0 & 7, 0 | 4) {
        crate::serial_verbose_println!("  xHCI: invalid BAR0, cannot initialize");
        return Err(Failure::Firmware);
    }

    crate::serial_verbose_println!(
        "  xHCI: controller at phys {:#012x}, IRQ {}",
        phys_base,
        pci.interrupt_line,
    );

    // PCI probes are serialized during boot. A repeated HAL probe must
    // never reset an active controller with live DMA contexts.
    let bdf = [pci.bus, pci.device, pci.function];
    if let Some(old) = XHCI_CTRL.lock().hosts.iter().find(|c| c.bar == phys_base || c.bdf() == bdf) {
        return if old.bar == phys_base && old.bdf() == bdf { Ok(()) } else { Err(Failure::Firmware) };
    }
    // A fixed address here previously replaced the LAPIC mapping, so
    // starting the first AP failed as soon as an xHCI device was present.
    let Some(mmio_base) = hotplug::mapping(phys_base) else {
        crate::serial_println!("  xHCI: MMIO allocation failed");
        return Err(Failure::Firmware);
    };

    if !Access::Firmware.set(pci) {
        return Err(Failure::Firmware);
    }
    let cap_header = rd32(mmio_base, CAP_CAPLENGTH);
    let caplength = cap_header & 0xff;
    let hciversion = cap_header >> 16;
    let hcsparams1 = rd32(mmio_base, CAP_HCSPARAMS1);
    let hcsparams2 = rd32(mmio_base, CAP_HCSPARAMS2);
    let hccparams1 = rd32(mmio_base, CAP_HCCPARAMS1);
    let dboff = rd32(mmio_base, CAP_DBOFF) & !0x3;
    let rtsoff = rd32(mmio_base, CAP_RTSOFF) & !0x1F;

    let max_slots = (hcsparams1 & 0xFF) as u8;
    let n_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
    let ctx_size = if hccparams1 & (1 << 2) != 0 {
        CTX_SIZE_LARGE
    } else {
        CTX_SIZE_NORMAL
    };

    // Max scratchpad buffers
    let sp_hi = (hcsparams2 >> 21) & 0x1F;
    let sp_lo = (hcsparams2 >> 27) & 0x1F;
    let n_scratchpad = (sp_hi << 5) | sp_lo;

    crate::serial_verbose_println!(
        "  xHCI: v{:#06x}, {} ports, {} max slots, ctx={}B, dboff={:#x}, rtsoff={:#x}",
        hciversion,
        n_ports,
        max_slots,
        ctx_size,
        dboff,
        rtsoff,
    );

    if cap_header == u32::MAX
        || hcsparams1 == u32::MAX
        || hcsparams2 == u32::MAX
        || hccparams1 == u32::MAX
        || max_slots == 0
        || n_ports == 0
        || caplength < 0x20
        || dboff as usize + 4 * (max_slots as usize + 1) > XHCI_MMIO_PAGES * 4096
        || rtsoff as usize + 0x40 > XHCI_MMIO_PAGES * 4096
    {
        crate::serial_println!("  xHCI: invalid controller capabilities");
        return Err(Failure::Firmware);
    }
    let op_base = mmio_base + caplength as u64;
    let rt_base = mmio_base + rtsoff as u64;
    let db_base = mmio_base + dboff as u64;

    if !take_from_firmware(mmio_base, hccparams1) {
        return Err(Failure::Firmware);
    }

    // Reserve controller-local root numbers without changing the root
    // index written to the hardware slot context.
    let available = {
        let guard = XHCI_CTRL.lock();
        port_range::reserve(guard.hosts.iter().map(|c| (c.port_base, c.n_ports)), n_ports.min(32))
    };
    let Some(port_base) = available else {
        crate::serial_println!("  xHCI: root port registry full");
        return Err(Failure::Owned);
    };

    if !Access::Reset.set(pci) || !reset(op_base) {
        return Err(Failure::Owned);
    }
    let ctrl = match XhciController::new(
        pci,
        op_base,
        rt_base,
        db_base,
        n_ports,
        ctx_size,
        n_scratchpad,
        hccparams1 & (15 << 12) != 0,
    ) {
        Ok(c) => c,
        Err(e) => {
            crate::serial_println!("  xHCI: {}", e);
            return Err(Failure::Owned);
        }
    };
    if !Access::Run.set(pci) {
        return Err(Failure::Owned);
    }
    let Ok(mut ctrl) = hotplug::start(pci, ctrl, |c| c.run(max_slots, hccparams1)) else {
        return Err(Failure::Owned);
    };
    ctrl.base = mmio_base;
    ctrl.super_speed = super_speed_ports(mmio_base, hccparams1);
    ctrl.bar = phys_base;
    ctrl.port_base = port_base;
    let index = {
        let mut registry = XHCI_CTRL.lock();
        registry.hosts.push(ctrl);
        registry.hosts.len() - 1
    };
    take_sockets([pci.bus, pci.device, pci.function]);
    poll_controller(index, true);
    Ok(())
}
