// SPDX-License-Identifier: MIT
//! CD, DVD and Blu-ray drives on any SATA controller, also on one without a
//! disk. Commands are polled. One drive is in use, the first that is found.
use super::*;
use crate::drivers::storage::optical::{sense::Sense, Answer, Drive};

const TASK_FILE_ERROR: u32 = 1 << 30;
const MAX_BLOCKS: u32 = BOUNCE_BUF_SIZE as u32 / 2048;
const BUSY: u32 = 0x88;
const PORT_SCTL: u64 = 0x2C;

struct Optical {
    /// Bus, device and function of its controller
    at: (u8, u8, u8),
    mmio_base: u64,
    port: u32,
    clb_phys: u64,
    ctba_phys: u64,
    bounce_phys: u64,
    slot: PolledSlot,
}
static mut OPTICAL: Option<Optical> = None;

fn drive() -> Option<&'static Optical> {
    unsafe { (*(&raw const OPTICAL)).as_ref() }
}
pub(crate) fn present() -> bool {
    drive().is_some()
}
pub(super) fn belongs_to(at: (u8, u8, u8)) -> bool {
    drive().is_some_and(|drive| drive.at == at)
}

/// Prepare the drive at this port. Runs once per controller during start.
pub(super) unsafe fn attach(pci: &PciDevice, mmio_base: u64, port: u32) {
    if present() || !stop_port(mmio_base, port) {
        return;
    }
    let Some((clb_phys, fb_phys, ctba_phys, bounce_phys)) = allocate_port_dma() else { return };
    dma_zero(clb_phys, 4096);
    dma_zero(fb_phys, 4096);
    dma_zero(ctba_phys, 4096);
    dma_zero(bounce_phys, BOUNCE_BUF_SIZE);
    let header = dma_ptr::<CmdHeader>(clb_phys);
    (*header).ctba = ctba_phys as u32;
    (*header).ctbau = (ctba_phys >> 32) as u32;

    port_write(mmio_base, port, PORT_IE, 0);
    port_write(mmio_base, port, PORT_CLB, clb_phys as u32);
    port_write(mmio_base, port, PORT_CLBU, (clb_phys >> 32) as u32);
    port_write(mmio_base, port, PORT_FB, fb_phys as u32);
    port_write(mmio_base, port, PORT_FBU, (fb_phys >> 32) as u32);
    port_write(mmio_base, port, PORT_SERR, u32::MAX);
    port_write(mmio_base, port, PORT_IS, u32::MAX);
    start_port(mmio_base, port);
    *(&raw mut OPTICAL) = Some(Optical {
        at: (pci.bus, pci.device, pci.function),
        mmio_base,
        port,
        clb_phys,
        ctba_phys,
        bounce_phys,
        slot: PolledSlot::new(dma_ptr::<u8>(bounce_phys) as u64),
    });
    crate::serial_println!("  AHCI: optical drive on port {}", port);
}

fn elapsed_ms(start: u64) -> u64 {
    crate::arch::x86::pit::elapsed_100ns().wrapping_sub(start) / 10_000
}
fn pause(ms: u64) {
    if crate::task::scheduler::current_tid() != 0 {
        let ticks = (crate::arch::hal::timer_frequency_hz() * ms).div_ceil(1000) as u32;
        crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(ticks));
        return;
    }
    let start = crate::arch::x86::pit::elapsed_100ns();
    while elapsed_ms(start) < ms {
        core::hint::spin_loop();
    }
}

impl Optical {
    /// Send one packet and receive up to `bytes` into the bounce buffer. A
    /// command without data has none.
    unsafe fn packet(&self, command: &[u8], bytes: u32) -> bool {
        let header = dma_ptr::<CmdHeader>(self.clb_phys);
        (*header).flags = 5 | 1 << 5; // five words, packet command
        (*header).prdtl = (bytes != 0) as u16;
        (*header).prdbc = 0;
        let table = dma_ptr::<CmdTable>(self.ctba_phys);
        core::ptr::write_bytes((*table).cfis.as_mut_ptr(), 0, 64);
        core::ptr::write_bytes((*table).acmd.as_mut_ptr(), 0, 16);
        let fis = (*table).cfis.as_mut_ptr() as *mut FisRegH2D;
        (*fis).fis_type = FIS_TYPE_REG_H2D;
        (*fis).flags = 0x80;
        (*fis).command = ATA_CMD_PACKET;
        (*fis).features_lo = (bytes != 0) as u8; // DMA
        core::ptr::copy_nonoverlapping(command.as_ptr(), (*table).acmd.as_mut_ptr(), command.len());
        (*table).prdt[0].dba = self.bounce_phys as u32;
        (*table).prdt[0].dbau = (self.bounce_phys >> 32) as u32;
        (*table).prdt[0]._reserved = 0;
        (*table).prdt[0].dbc = bytes.saturating_sub(1);

        port_write(self.mmio_base, self.port, PORT_IS, u32::MAX);
        dma_publish_before_command();
        port_write(self.mmio_base, self.port, PORT_CI, 1);
        let start = crate::arch::x86::pit::elapsed_100ns();
        loop {
            // After an error the controller leaves the command in its slot.
            if port_read(self.mmio_base, self.port, PORT_IS) & TASK_FILE_ERROR != 0 {
                break;
            }
            if port_read(self.mmio_base, self.port, PORT_CI) & 1 == 0 {
                fence(Ordering::Acquire);
                return port_read(self.mmio_base, self.port, PORT_TFD) & 1 == 0;
            }
            // A drive may first have to bring its disc up to speed.
            if elapsed_ms(start) >= 15_000 {
                crate::serial_println!("AHCI: optical drive did not answer");
                break;
            }
            // Seeking takes a hundred milliseconds. Leave the CPU to others.
            if elapsed_ms(start) >= 2 {
                pause(1);
            }
            core::hint::spin_loop();
        }
        self.restart();
        false
    }

    /// The port takes no further command until it has been started again.
    unsafe fn restart(&self) {
        stop_port(self.mmio_base, self.port);
        if port_read(self.mmio_base, self.port, PORT_TFD) & BUSY != 0 {
            // The drive hangs in the middle of a command. Reset its link.
            port_write(self.mmio_base, self.port, PORT_SCTL, 0x301);
            pause(2);
            port_write(self.mmio_base, self.port, PORT_SCTL, 0x300);
            let start = crate::arch::x86::pit::elapsed_100ns();
            while port_read(self.mmio_base, self.port, PORT_SSTS) & 15 != 3 && elapsed_ms(start) < 1000 {
                core::hint::spin_loop();
            }
        }
        port_write(self.mmio_base, self.port, PORT_SERR, u32::MAX);
        port_write(self.mmio_base, self.port, PORT_IS, u32::MAX);
        start_port(self.mmio_base, self.port);
    }

    /// Ask why the last command was refused.
    unsafe fn sense(&self) -> Option<[u8; 18]> {
        let sense = dma_ptr::<[u8; 18]>(self.bounce_phys);
        *sense = [0; 18];
        self.packet(&[3, 0, 0, 0, 18, 0, 0, 0, 0, 0, 0, 0], 18).then(|| *sense)
    }

    unsafe fn read(&self, lba: u32, count: u32) -> bool {
        let [a, b, c, d] = lba.to_be_bytes();
        let command = [0x28, 0, a, b, c, d, 0, (count >> 8) as u8, count as u8, 0, 0, 0];
        let start = crate::arch::x86::pit::elapsed_100ns();
        let mut left = 4;
        loop {
            if self.packet(&command, count * 2048) {
                return true;
            }
            let Some(sense) = self.sense() else { return false };
            match Drive::Sata.heard(&sense) {
                Sense::Again | Sense::Changed if left > 0 => left -= 1,
                // Ten seconds for a disc that was just put in
                Sense::Wait if elapsed_ms(start) < 10_000 => pause(200),
                _ => return false,
            }
        }
    }
}

/// Send a command without data.
pub(crate) fn command(command: &[u8; 6]) -> Answer {
    let drive = drive()?;
    let mut answer = None;
    drive.slot.flush(|| {
        answer = unsafe {
            if drive.packet(command, 0) { Some(Ok(())) } else { drive.sense().map(Err) }
        };
        true
    });
    answer
}

/// Blocks of the disc in the drive, and their size
pub(crate) fn capacity() -> Option<(u32, u32)> {
    let drive = drive()?;
    let mut answer = None;
    drive.slot.flush(|| {
        answer = unsafe {
            drive.packet(&[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8)
                .then(|| *dma_ptr::<[u8; 8]>(drive.bounce_phys))
        };
        true
    });
    let [a, b, c, d, size @ ..] = answer?;
    Some((u32::from_be_bytes([a, b, c, d]).checked_add(1)?, u32::from_be_bytes(size)))
}

/// Read `count` blocks of 2048 bytes.
pub(crate) fn read(lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let Some(drive) = drive() else { return false };
    let Some(buf) = buf.get_mut(..count as usize * 2048) else { return false };
    let mut lba = lba;
    for part in buf.chunks_mut(MAX_BLOCKS as usize * 2048) {
        let blocks = part.len() as u32 / 2048;
        if !drive.slot.read(part, || unsafe { drive.read(lba, blocks) }) {
            return false;
        }
        lba += blocks;
    }
    true
}
