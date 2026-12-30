// SPDX-License-Identifier: MIT
//! Start a controller anew after sleep, or after it stopped to respond.
//!
//! The devices are new for it. The worker of USB finds them again on their
//! ports and tells the class drivers.
mod pause;
use super::*;
pub(super) use pause::Lost;

/// After waking
pub(crate) fn power_back() {
    restart(|c| c.asleep);
}

/// Controllers that were switched off as they did not respond any more
pub(super) fn bring_back() {
    let now = get_ticks();
    restart(|c| c.halted && !c.asleep && c.lost.due(now));
}

fn restart(which: impl Fn(&XhciController) -> bool) {
    let _topology = hotplug::TOPOLOGY.lock();
    let found: Vec<_> = XHCI_CTRL.lock().hosts.iter().enumerate()
        .filter(|(_, c)| which(c))
        .map(|(i, c)| (i, c.base, c.op_base, c.rt_base, c.db_base, c.n_ports, c.ctx_size, c.streams, c.bdf))
        .collect();
    for (index, base, op, rt, db, ports, ctx, streams, bdf) in found {
        let fresh = fresh(base, op, bdf, |buffers| XhciController::new(op, rt, db, ports, ctx, buffers, streams));
        let mut guard = XHCI_CTRL.lock();
        let old = &mut guard.hosts[index];
        let Some(mut fresh) = fresh else {
            old.lost.again_after(get_ticks());
            // Also after waking it is tried again.
            old.asleep = false;
            drop(guard);
            crate::serial_println!("  xHCI: controller did not come back");
            continue;
        };
        fresh.base = base;
        fresh.super_speed = old.super_speed;
        fresh.lost = old.lost;
        (fresh.bar, fresh.bdf, fresh.port_base) = (old.bar, old.bdf, old.port_base);
        // The worker removes the old devices and adds what is there now.
        fresh.ports = old.ports;
        fresh.ports.iter_mut().for_each(RootPort::restarted);
        let old = core::mem::replace(old, fresh);
        drop(guard);
        if !old.asleep {
            crate::serial_println!("  xHCI: controller runs again");
        }
        drop(old);
        take_sockets(bdf);
    }
}

fn fresh(base: u64, op: u64, [bus, device, function]: [u8; 3], new: impl FnOnce(u32) -> ResultHC<XhciController>) -> Option<XhciController> {
    let (slots, buffers) = (rd32(base, CAP_HCSPARAMS1), rd32(base, CAP_HCSPARAMS2));
    if slots == u32::MAX {
        return None;
    }
    let hccparams1 = rd32(base, CAP_HCCPARAMS1);
    let buffers = (buffers >> 21 & 31) << 5 | buffers >> 27 & 31;
    if !take_from_firmware(base, hccparams1) || !reset(op) {
        return None;
    }
    // It may have lost its right to use memory, see `silence`.
    let command = pci_config_read32(bus, device, function, 4) & 0xffff;
    pci_config_write32(bus, device, function, 4, command | 6);
    let mut ctrl = new(buffers).ok()?;
    ctrl.run(slots as u8, hccparams1).then_some(ctrl)
}
