// SPDX-License-Identifier: MIT
//! Secondary SATA hotplug on the primary HBA. DMA memory stays with the
//! physical port. A newly inserted disk never inherits an old disk ID.
use super::*;
use crate::drivers::storage::{self, blockdev};
use core::sync::atomic::AtomicU8;

static IDS: [AtomicU8; 32] = [const { AtomicU8::new(0) }; 32];
// Retain ownership through detach so a concurrent flush fails closed
// when the port binding has gone but its I/O override still exists.
static SATA_IDS: AtomicU32 = AtomicU32::new(0);
static WATCH: AtomicU32 = AtomicU32::new(0);

// Keep safely ejected ports suppressed even before the first worker poll.
const EJECTED: u8 = u8::MAX;

pub(crate) fn next_disk_id() -> Option<u8> {
    // USB owns 12..25 and SD owns 10. Retired IDs stay reserved because
    // existing raw BlockDevice clones carry a disk number, not a generation.
    (1..12u8).find(|&n| {
        n != 10
            && !blockdev::is_removable(n)
            && !storage::has_io_override(n)
            && blockdev::find_device(n, None).is_none()
    })
}

pub(super) fn watch(port: u32) {
    WATCH.fetch_or(1 << port, Ordering::Release);
}
pub(super) fn watching(port: u32) -> bool {
    WATCH.load(Ordering::Acquire) & (1 << port) != 0
}
pub(crate) fn enabled() -> bool {
    WATCH.load(Ordering::Acquire) != 0
}
pub(super) fn bound(port: u32, disk: u8) -> bool {
    disk != 0 && disk != EJECTED && IDS[port as usize].load(Ordering::Acquire) == disk
}

pub(super) fn publish(port: u32, disk: u8, sectors: u64) {
    if watching(port) {
        SATA_IDS.fetch_or(1 << disk, Ordering::Release);
        blockdev::mark_removable(disk);
    }
    IDS[port as usize].store(disk, Ordering::Release);
    storage::register_io_handler(disk, extra_disk_read, extra_disk_write, true);
    blockdev::register_device(blockdev::BlockDevice {
        transport: blockdev::Transport::Sata,
        id: 0,
        disk_id: disk,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors: sectors,
        label: [0; 40],
    });
    blockdev::scan_and_register_partitions(disk);
    crate::serial_println!("  AHCI: registered extra disk {} on port {}", disk, port);
}

// SERR remains latched until the worker has fenced all old I/O. This also
// detects a replacement that completed between two samples of PxSSTS.
pub(super) unsafe fn unchanged(base: u64, port: u32) -> bool {
    base != AHCI_MMIO_VIRT
        || !watching(port)
        || (media::present(port_read(base, port, PORT_SSTS))
            && port_read(base, port, PORT_SERR) & media::CHANGE == 0)
}

pub(crate) fn owns(disk: u8) -> bool {
    disk < 32 && SATA_IDS.load(Ordering::Acquire) & (1 << disk) != 0
}

pub(crate) fn ejected(disk: u8) {
    if disk == 0 {
        return;
    }
    if let Some(hba) = unsafe { AHCI.as_ref() } {
        for p in hba
            .extra_disks
            .iter()
            .flatten()
            .filter(|p| watching(p.port) && bound(p.port, disk))
        {
            p.slot.flush(|| {
                let _ = IDS[p.port as usize].compare_exchange(
                    disk,
                    EJECTED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                true
            });
        }
    }
}

unsafe fn poll(hba: &AhciController, p: &PortDma, state: &mut media::Link, retiring: &mut u8) {
    // A concurrent mount change can cause VFS detach to request a retry.
    if *retiring != 0 {
        if blockdev::find_device(*retiring, None).is_some() && !blockdev::detach(*retiring, true) {
            return;
        }
        *retiring = 0;
    }
    let base = hba.mmio_base;
    let port = p.port;
    let id = &IDS[port as usize];
    let disk = id.load(Ordering::Acquire);
    let up = media::present(port_read(base, port, PORT_SSTS));
    let changed = port_read(base, port, PORT_SERR) & media::CHANGE != 0;
    let ready = state.ready(up, changed, disk != 0);
    if changed || !up {
        if disk == 0 && !changed {
            return;
        }
        // Fence the port before retiring VFS handles and cache generations.
        // Never hold the slot lease while invoking VFS.
        let stopped = p.slot.flush(|| {
            id.store(0, Ordering::Release);
            if !stop_port(base, port) {
                return false;
            }
            port_write(base, port, PORT_SERR, media::CHANGE);
            port_write(base, port, PORT_IS, u32::MAX);
            // Receive the next signature FIS without enabling command fetch.
            port_write(
                base,
                port,
                PORT_CMD,
                port_read(base, port, PORT_CMD) | CMD_FRE,
            );
            true
        });
        if disk != 0 && disk != EJECTED && !blockdev::detach(disk, true) {
            *retiring = disk;
        }
        if !stopped {
            crate::serial_println!("AHCI: port {} could not stop DMA", port);
        }
        return;
    }
    if !ready || port_read(base, port, PORT_SIG) != SATA_SIG_ATA {
        return;
    }
    let Some(next) = next_disk_id() else {
        crate::serial_println!("AHCI: no unused SATA disk identifier");
        state.ready(true, false, true);
        return;
    };
    let mut data = [0u8; 512];
    let ok = p.slot.read(&mut data, || {
        if !unchanged(base, port)
            || !stop_port(base, port)
            || port_read(base, port, PORT_CI) != 0
            || port_read(base, port, PORT_SACT) != 0
        {
            return false;
        }
        start_port(base, port);
        issue_command_on_port(
            base,
            port,
            p.clb_phys,
            p.ctba_phys,
            p.bounce_phys,
            ATA_CMD_IDENTIFY,
            0,
            1,
            512,
            false,
        )
    });
    if !ok || !unchanged(base, port) {
        return;
    }
    let Some(sectors) = media::capacity(&data) else {
        state.ready(true, false, true);
        return;
    };
    publish(port, next, sectors);
    state.ready(true, false, true);
    if !crate::boot::SETUP_MODE.load(Ordering::Relaxed) {
        blockdev::auto_mount_removable(next);
    }
}

pub(crate) extern "C" fn worker() {
    let Some(hba) = (unsafe { AHCI.as_ref() }) else {
        return;
    };
    let mut retiring = [0u8; 32];
    let mut links: [media::Link; 32] = core::array::from_fn(|_| media::Link::default());
    loop {
        for p in hba
            .extra_disks
            .iter()
            .flatten()
            .filter(|p| watching(p.port))
        {
            unsafe {
                poll(
                    hba,
                    p,
                    &mut links[p.port as usize],
                    &mut retiring[p.port as usize],
                );
            }
        }
        let ticks = (crate::arch::x86::pit::TICK_HZ / 4).max(1);
        crate::task::scheduler::sleep_until(crate::arch::x86::pit::get_ticks().wrapping_add(ticks));
    }
}
