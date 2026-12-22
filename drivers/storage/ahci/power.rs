// SPDX-License-Identifier: MIT
//! Registers of the controllers across a loss of power. The command lists
//! stay in memory. Runs without interrupts and without other threads.
use super::*;

const SAVED: [u64; 6] = [PORT_CLB, PORT_CLBU, PORT_FB, PORT_FBU, PORT_IE, PORT_CMD];
const CMD_SUD: u32 = 1 << 1;
const CMD_POD: u32 = 1 << 2;
const STANDBY_IMMEDIATE: u8 = 0xE0;
const BUSY: u32 = 0x88;

struct Controller {
    base: u64,
    ghc: u32,
    ports: [[u32; SAVED.len()]; 32],
}
static mut CONTROLLERS: [Controller; 1 + MAX_SECONDARY_CONTROLLERS] = [const {
    Controller { base: 0, ghc: 0, ports: [[0; SAVED.len()]; 32] }
}; 1 + MAX_SECONDARY_CONTROLLERS];

fn within(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    use crate::arch::x86::pit;
    let start = pit::rdtsc();
    loop {
        if done() {
            return true;
        }
        if pit::rdtsc().wrapping_sub(start) > pit::tsc_hz() / 1000 * ms {
            return false;
        }
        core::hint::spin_loop();
    }
}
fn controllers() -> &'static mut [Controller] {
    unsafe { &mut *(&raw mut CONTROLLERS) }
}
impl Controller {
    fn running(&self) -> impl Iterator<Item = usize> + '_ {
        (0..32).filter(|p| self.base != 0 && self.ports[*p][5] & CMD_ST != 0)
    }
}

pub(crate) fn stop() -> bool {
    let all = controllers();
    unsafe {
        let Some(first) = AHCI.as_ref() else { return true };
        all[0].base = first.mmio_base;
        for i in 0..SECONDARY_AHCI_COUNT {
            all[1 + i].base = AHCI_SECONDARY_MMIO_VIRT + i as u64 * (AHCI_MMIO_PAGES as u64 * 4096);
        }
        for c in all.iter_mut().filter(|c| c.base != 0) {
            c.ghc = mmio_read32(c.base, REG_GHC);
            let present = mmio_read32(c.base, REG_PI);
            for port in (0..32).filter(|p| present & 1 << p != 0) {
                c.ports[port as usize] = SAVED.map(|r| port_read(c.base, port, r));
            }
        }
        // Commands under way end first. Their threads look at the result later.
        for c in all.iter() {
            for port in c.running() {
                if !within(10_000, || {
                    port_read(c.base, port as u32, PORT_CI) | port_read(c.base, port as u32, PORT_SACT) == 0
                }) {
                    crate::serial_println!("AHCI: port {} is still busy", port);
                    return false;
                }
            }
        }
        ahci_irq_handler(0);
        for c in all.iter() {
            for port in c.running() {
                park(c, port);
                stop_port(c.base, port as u32);
            }
        }
    }
    true
}
/// Tell the disk that its power goes. It uses the command list of the port,
/// which is idle, and leaves the slot as it was.
unsafe fn park(c: &Controller, port: usize) {
    if port_read(c.base, port as u32, PORT_SIG) != SATA_SIG_ATA {
        return;
    }
    let [low, high, ..] = c.ports[port];
    let header = dma_ptr::<CmdHeader>(low as u64 | (high as u64) << 32);
    let table = dma_ptr::<CmdTable>((*header).ctba as u64 | ((*header).ctbau as u64) << 32);
    let before = (core::ptr::read(header), core::ptr::read((&raw const (*table).cfis)));
    (*header).flags = 5;
    (*header).prdtl = 0;
    (*header).prdbc = 0;
    (*table).cfis = [0; 64];
    (&mut (*table).cfis)[..8].copy_from_slice(&[FIS_TYPE_REG_H2D, 0x80, STANDBY_IMMEDIATE, 0, 0, 0, 0, 0x40]);
    port_write(c.base, port as u32, PORT_IE, 0);
    dma_publish_before_command();
    port_write(c.base, port as u32, PORT_CI, 1);
    if !within(10_000, || port_read(c.base, port as u32, PORT_CI) & 1 == 0) {
        crate::serial_println!("AHCI: disk on port {} did not confirm standby", port);
    }
    port_write(c.base, port as u32, PORT_IS, u32::MAX);
    core::ptr::write(header, before.0);
    core::ptr::write((&raw mut (*table).cfis), before.1);
}

pub(crate) fn start() {
    unsafe {
        for c in controllers().iter().filter(|c| c.base != 0) {
            mmio_write32(c.base, REG_GHC, GHC_AE);
            for port in c.running() {
                let at = port as u32;
                let saved = c.ports[port];
                port_write(c.base, at, PORT_CMD, saved[5] & !(CMD_ST | CMD_FRE) | CMD_SUD | CMD_POD);
                for i in 0..4 {
                    port_write(c.base, at, SAVED[i], saved[i]);
                }
                // Turning disks need up to ten seconds.
                let link = within(10_000, || port_read(c.base, at, PORT_SSTS) & 15 == 3);
                port_write(c.base, at, PORT_SERR, u32::MAX);
                port_write(c.base, at, PORT_CMD, port_read(c.base, at, PORT_CMD) | CMD_FRE);
                if !link || !within(20_000, || port_read(c.base, at, PORT_TFD) & BUSY == 0) {
                    crate::serial_println!("AHCI: disk on port {} did not come back", port);
                }
                port_write(c.base, at, PORT_SERR, u32::MAX);
                port_write(c.base, at, PORT_IS, u32::MAX);
                start_port(c.base, at);
                port_write(c.base, at, PORT_IE, saved[4]);
            }
            mmio_write32(c.base, REG_IS, u32::MAX);
            mmio_write32(c.base, REG_GHC, c.ghc | GHC_AE);
        }
    }
}
