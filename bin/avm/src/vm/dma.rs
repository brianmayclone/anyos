//! PCI IDE bus master, dual-channel ATA multiword DMA.
//! Addresses in the PRD table are guest physical, never host addresses.
//! ATAPI stays in PIO mode and does not advertise DMA support.
use super::*;
use core::ops::Range;

const START: u8 = 1;
const TO_RAM: u8 = 8;
const ACTIVE: u8 = 1;
const ERROR: u8 = 2;
const INTERRUPT: u8 = 4;
const CAPABLE: u8 = 0x60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct BusMaster {
    command: u8,
    status: u8,
    table: u32,
}

impl BusMaster {
    pub(super) fn latch_interrupt(&mut self) {
        self.status |= INTERRUPT;
    }

    fn register(&mut self, offset: u16, write: Option<u8>) -> u8 {
        match offset {
            0 => {
                if let Some(value) = write {
                    if value & START == 0 {
                        self.status &= !ACTIVE;
                    } else if self.command & START == 0 {
                        self.status |= ACTIVE;
                    }
                    self.command = value & (START | TO_RAM);
                }
                self.command
            }
            2 => {
                if let Some(value) = write {
                    // Error and interrupt are write-one-to-clear, capability
                    // bits are owned by the guest's BIOS or ATA driver.
                    self.status = (self.status & !(CAPABLE | (value & (ERROR | INTERRUPT))))
                        | (value & CAPABLE);
                }
                self.status
            }
            4..=7 => {
                let shift = (offset - 4) * 8;
                if let Some(value) = write {
                    self.table = ((self.table & !(255 << shift)) | ((value as u32) << shift)) & !3;
                }
                (self.table >> shift) as u8
            }
            _ => 0,
        }
    }

    /// Validate the complete descriptor list before touching either disk or
    /// guest destinations. Snapshot ranges even if a buffer covers the table.
    fn ranges(&self, ram: &[u8], mut remaining: usize) -> Option<Vec<Range<usize>>> {
        let table = self.table as usize;
        let mut result = Vec::new();
        // The table may not straddle 64 KiB. Data regions should not either,
        // but UEFI firmware describes large reads that way.
        for i in 0..((65536 - (table & 65535)) / 8) {
            let at = table + 8 * i;
            let desc = ram.get(at..at + 8)?;
            let addr = u32::from_le_bytes(desc[..4].try_into().ok()?) as usize;
            let count = u16::from_le_bytes([desc[4], desc[5]]) as usize;
            let count = if count == 0 { 65536 } else { count };
            if (addr | count) & 1 != 0
                || addr.checked_add(count)? > ram.len()
            {
                return None;
            }
            remaining = remaining.checked_sub(count)?;
            result.push(addr..addr + count);
            if desc[7] & 0x80 != 0 {
                return (remaining == 0).then_some(result);
            }
            if remaining == 0 {
                return None;
            }
        }
        None
    }
}

impl IdeController {
    pub(in crate::vm) fn bus_master_io(&mut self, offset: u16, exit: &VmExitInfo) -> IdeIoAction {
        let channel = (offset / 8) as usize;
        if channel == 1 {
            if let Some(slave) = &mut self.secondary {
                return slave.bus_master_io(offset - 8, exit);
            }
        }
        let bm = &mut self.bm[channel];
        let mut result = 0;
        for i in 0..exit.access_size.min(4) {
            let shift = i * 8;
            let write = (exit.is_read == 0).then_some((exit.io_data >> shift) as u8);
            result |= (bm.register(offset % 8 + u16::from(i), write) as u32) << shift;
        }
        IdeIoAction {
            read_value: (exit.is_read != 0).then_some(result),
        }
    }

    /// Guest memory is needed, or work in the background may be done.
    pub(in crate::vm) fn dma_ready(&self) -> bool {
        self.dma_write.is_some() && self.bm[0].status & ACTIVE != 0
            || self.background.busy()
            || self.cd.busy()
            || self.secondary.as_ref().is_some_and(|s| s.dma_ready())
    }

    pub(in crate::vm) fn run_dma(&mut self, ram: &mut [u8]) {
        if let Some(slave) = &mut self.secondary {
            slave.run_dma(ram);
        }
        self.cd.poll();
        if self.background.busy() {
            if let Some(job) = self.background.take() {
                self.background_done(job, ram);
            }
            return;
        }
        if self.dma_write.is_none() || self.bm[0].status & ACTIVE == 0 {
            return;
        }
        let write = self.dma_write.unwrap();
        let size = self.selected_sector_count() as usize * SECTOR_SIZE;
        let bm = &mut self.bm[0];
        let ranges = (write == (bm.command & TO_RAM == 0))
            .then(|| bm.ranges(ram, size))
            .flatten();
        let Some(ranges) = ranges else {
            self.set_error(ERROR_ABRT);
            self.end_dma();
            return;
        };
        let (lba, storage) = (self.selected_lba(), self.selected_storage());
        let inside = lba.checked_add(self.selected_sector_count()).is_some_and(|end| end <= storage.sectors());
        if storage.slow() && inside && (!write || storage.writable()) {
            let mut data = Vec::with_capacity(size);
            let offset = lba as usize * SECTOR_SIZE;
            if write {
                for range in ranges {
                    data.extend_from_slice(&ram[range]);
                }
                let flush = !self.write_cache[self.selected_slave() as usize];
                self.submit(Work::Write(offset), data, flush);
            } else {
                data.resize(size, 0);
                self.dma_ranges = ranges;
                self.submit(Work::Read(offset), data, false);
            }
            return;
        }

        // Reuse ordinary ATA address, write protection and cache checks.
        // One DMA command submits the whole buffer, not a sector per exit.
        self.block_sectors = 256;
        self.start_transfer(write);
        if self.status & STATUS_ERR != 0 {
            self.end_dma();
            return;
        }
        let mut pos = 0;
        for range in ranges {
            let end = pos + range.len();
            if write {
                self.data[pos..end].copy_from_slice(&ram[range]);
            } else {
                ram[range].copy_from_slice(&self.data[pos..end]);
            }
            pos = end;
        }
        if write {
            self.commit_write_block();
        } else {
            self.set_position(self.selected_lba() + self.selected_sector_count(), 0);
            self.data.clear();
            self.status = STATUS_DRDY;
        }
        self.end_dma();
    }

    fn end_dma(&mut self) {
        self.dma_write = None;
        self.irq = true;
        let bm = &mut self.bm[0];
        bm.status &= !ACTIVE;
        bm.latch_interrupt();
        if self.status & STATUS_ERR != 0 {
            bm.status |= ERROR;
        }
    }

    fn background_done(&mut self, job: Job, ram: &mut [u8]) {
        *self.storage_mut() = job.storage;
        let ranges = core::mem::take(&mut self.dma_ranges);
        let Some(job) = job.tasks.into_iter().next() else { return };
        if job.work == Work::Flush {
            self.irq = true;
            self.status = STATUS_DRDY;
            if !job.ok {
                self.set_error(ERROR_ABRT);
            }
            return;
        }
        // The guest may have stopped the transfer or taken the memory away.
        let wanted = self.bm[0].status & ACTIVE != 0 && ranges.iter().all(|r| r.end <= ram.len());
        if !job.ok || !wanted {
            let read = matches!(job.work, Work::Read(_));
            self.set_error(if read && !job.ok { ERROR_UNC } else { ERROR_ABRT });
        } else {
            let mut data = &job.data[..];
            for range in ranges {
                let (part, rest) = data.split_at(range.len());
                ram[range].copy_from_slice(part);
                data = rest;
            }
            self.set_position(self.selected_lba() + self.selected_sector_count(), 0);
            self.status = STATUS_DRDY;
        }
        self.end_dma();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    fn out(ide: &mut IdeController, port: u16, data: u8) {
        ide.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 1,
            io_data: data.into(),
            ..Default::default()
        })
        .unwrap();
    }
    fn bm(ide: &mut IdeController, reg: u16, data: u32) {
        ide.bus_master_io(
            reg,
            &VmExitInfo {
                access_size: if reg % 8 == 4 { 4 } else { 1 },
                io_data: data.into(),
                ..Default::default()
            },
        );
    }
    fn desc(ram: &mut [u8], at: usize, addr: u32, count: u16, last: bool) {
        ram[at..at + 4].copy_from_slice(&addr.to_le_bytes());
        ram[at + 4..at + 6].copy_from_slice(&count.to_le_bytes());
        ram[at + 7] = if last { 0x80 } else { 0 };
    }
    #[test]
    fn secondary_dma_uses_an_independent_prd_and_irq_15() {
        let mut d = IdeController::with_memory_disk(vec![3; 512]);
        let mut slave = IdeController::disabled();
        slave.secondary_channel = true;
        slave.slave_storage = Storage::Memory(vec![5; 512]);
        d.secondary = Some(Box::new(slave));
        let mut ram = vec![0; 16384];
        let base = atapi::DATA;
        bm(&mut d, 12, 0x400);
        desc(&mut ram, 0x400, 0x800, 512, true);
        out(&mut d, base + 6, 0xf0);
        out(&mut d, base + 2, 1);
        out(&mut d, base + 3, 0);
        out(&mut d, base + 7, 0xc8);
        bm(&mut d, 8, 9);
        assert!(d.dma_ready());
        d.run_dma(&mut ram);
        assert_eq!(&ram[0x800..0xa00], &[5; 512]);
        assert_eq!(d.bm[0].status, 0);
        assert_eq!(d.pending_irq(), Some(15));
        d.ack_irq(15);
        assert_eq!(d.pending_irq(), None);
        assert_eq!(d.secondary.as_ref().unwrap().bm[0].status, INTERRUPT);
    }

    #[test]
    fn zero_count_write_and_read_scatter_gather() {
        let mut d = IdeController::with_memory_disk(vec![0; 131072]);
        let mut ram = vec![0; 262144];
        bm(&mut d, 4, 0x400);
        desc(&mut ram, 0x400, 0x20000, 0, false);
        desc(&mut ram, 0x408, 0x10000, 0, true);
        ram[0x20000..0x30000].fill(42);
        ram[0x10000..0x20000].fill(17);
        bm(&mut d, 0, START as u32);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xca);
        assert!(d.dma_ready());
        assert_eq!(d.pending_irq(), None);
        d.run_dma(&mut ram);
        assert_eq!(d.pending_irq(), Some(14));
        assert_eq!(d.bm[0].status, INTERRUPT);
        assert_eq!(d.selected_lba(), 256);
        bm(&mut d, 0, 0);
        bm(&mut d, 2, INTERRUPT as u32);
        assert_eq!(d.bm[0].status, 0);
        out(&mut d, PRIMARY_LBA_MID, 0);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xc8);
        assert!(!d.dma_ready());
        ram[0x10000..].fill(0);
        bm(&mut d, 0, 9);
        d.run_dma(&mut ram);
        assert_eq!(d.bm[0].status, INTERRUPT);
        assert_eq!(d.selected_lba(), 256);
        assert!(ram[0x20000..0x30000].iter().all(|n| *n == 42));
        assert!(ram[0x10000..0x20000].iter().all(|n| *n == 17));
    }

    #[test]
    fn a_region_may_cross_a_64_kib_boundary() {
        let disk: Vec<u8> = (0..131072).map(|n| (n / 512) as u8).collect();
        let mut d = IdeController::with_memory_disk(disk.clone());
        let mut ram = vec![0; 262144];
        bm(&mut d, 4, 0x400);
        desc(&mut ram, 0x400, 0x11000, 0, false);
        desc(&mut ram, 0x408, 0x21000, 0, true);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xc8);
        bm(&mut d, 0, 9);
        d.run_dma(&mut ram);
        assert_eq!(d.bm[0].status, INTERRUPT);
        assert!(ram[0x11000..0x31000] == disk[..]);
        assert!(ram[0x31000..].iter().all(|n| *n == 0));
    }

    #[test]
    fn invalid_prd_fails_before_first_sector_and_srst_cancels() {
        let mut ram = vec![255; 131072];
        for (addr, count, last) in [
            (0x20000, 512, true),
            (0x1fffe, 512, true),
            (1, 512, true),
            (0, 510, true),
            (0, 512, false),
        ] {
            let mut d = IdeController::with_memory_disk(vec![0; 1024]);
            desc(&mut ram, 0, 0x1000, 512, false);
            desc(&mut ram, 8, addr, count, last);
            out(&mut d, PRIMARY_SECTOR_COUNT, 2);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xca);
            bm(&mut d, 0, 1);
            d.run_dma(&mut ram);
            assert_eq!(d.bm[0].status, ERROR | INTERRUPT);
            assert_eq!(d.storage, Storage::Memory(vec![0; 1024]));
            assert_eq!(d.status, STATUS_DRDY | STATUS_ERR);
            bm(&mut d, 0, 0);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xc8);
            out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 4);
            out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 0);
            assert_eq!(d.dma_write, None);
            assert_eq!(d.pending_irq(), None);
        }
    }

    #[test]
    fn disabled_bus_master_wrong_direction_and_invalid_lba_are_non_destructive() {
        let mut ram = vec![0; 0x2000];
        desc(&mut ram, 0, 0x1000, 512, true);
        let original = ram.clone();
        for (command, lba, disabled) in [(1, 0, false), (9, 0, true), (9, 1, false)] {
            let mut d = IdeController::with_memory_disk(vec![42; 512]);
            out(&mut d, PRIMARY_SECTOR_COUNT, 1);
            out(&mut d, PRIMARY_LBA_LOW, lba);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xc8);
            bm(&mut d, 0, command);
            d.run_dma(if disabled { &mut [] } else { &mut ram });
            assert_eq!(d.bm[0].status, ERROR | INTERRUPT);
            assert_eq!(d.pending_irq(), Some(14));
            assert_eq!(d.status, STATUS_DRDY | STATUS_ERR);
            assert_eq!(d.storage, Storage::Memory(vec![42; 512]));
            assert_eq!(ram, original);
        }
    }
}
