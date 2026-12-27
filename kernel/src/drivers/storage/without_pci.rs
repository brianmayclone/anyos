//! The place of the storage controllers that sit behind PCI, for computers
//! where the kernel does not know PCI yet. None of them owns a disk.

type Model = [u8; 40];

pub(crate) mod ahci {
    use super::Model;
    use core::sync::atomic::AtomicU8;

    pub static MAIN_DISK: AtomicU8 = AtomicU8::new(0);

    pub fn read_sectors(_lba: u32, _count: u32, _buf: &mut [u8]) -> bool {
        false
    }
    pub fn write_sectors(_lba: u32, _count: u32, _buf: &[u8]) -> bool {
        false
    }
    pub fn flush_disk(_disk: u8) -> bool {
        false
    }
    pub fn owns(_disk: u8) -> bool {
        false
    }
    pub fn disk_total_sectors() -> u64 {
        0
    }
    pub fn disk_model() -> Model {
        [0; 40]
    }
    pub fn supports_parallel_io() -> bool {
        false
    }
    pub fn seek_penalty() -> Option<bool> {
        None
    }

    pub mod hotplug {
        pub fn next_disk_id() -> Option<u8> {
            None
        }
        pub fn owns(_disk: u8) -> bool {
            false
        }
        pub fn ejected(_disk: u8) {}
    }
}

pub(crate) mod ata {
    pub fn read_sectors(_lba: u32, _count: u8, _buf: &mut [u8]) -> bool {
        false
    }
    pub fn write_sectors(_lba: u32, _count: u8, _buf: &[u8]) -> bool {
        false
    }
    pub fn flush() -> bool {
        false
    }
    pub fn disk_total_sectors() -> u64 {
        0
    }
}

pub(crate) mod nvme {
    use super::Model;

    pub fn read_sectors(_lba: u32, _count: u32, _buf: &mut [u8]) -> bool {
        false
    }
    pub fn write_sectors(_lba: u32, _count: u32, _buf: &[u8]) -> bool {
        false
    }
    pub fn flush(_disk: u8) -> bool {
        false
    }
    pub fn write_runs(_disk: u8, _runs: &[(u32, &[u8])]) -> bool {
        false
    }
    pub fn owns(_disk: u8) -> bool {
        false
    }
    pub fn geometry() -> Option<(u64, Model)> {
        None
    }
    /// Nothing runs, so everything is quiet at once.
    pub fn pause_requests(_limit: Option<u32>) -> bool {
        true
    }
    pub fn resume_requests() {}
}

pub(crate) mod scsi {
    use super::Model;

    pub fn add_remaining() {}
    pub fn claim_first() -> Option<(u64, Model)> {
        None
    }
    pub fn read_sectors(_disk: u8, _lba: u32, _count: u32, _buf: &mut [u8]) -> bool {
        false
    }
    pub fn write_sectors(_disk: u8, _lba: u32, _count: u32, _buf: &[u8]) -> bool {
        false
    }
    pub fn flush(_disk: u8) -> bool {
        false
    }
    pub fn owns(_disk: u8) -> bool {
        false
    }
}

pub(crate) mod sdhci {
    pub fn owns(_disk: u8) -> bool {
        false
    }
    pub fn read_only(_disk: u8) -> bool {
        false
    }
}

/// No drives for discs.
pub(crate) mod optical {
    use alloc::vec::Vec;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Drive {}

    impl Drive {
        pub(crate) fn changed(self) -> bool {
            match self {}
        }
        pub(crate) fn read(self, _lba: u32, _count: u32, _buf: &mut [u8]) -> bool {
            match self {}
        }
    }

    pub(crate) fn drives() -> Vec<Drive> {
        Vec::new()
    }
    pub(crate) fn inserted() -> Option<(Drive, u32)> {
        None
    }
}

/// VirtIO without PCI, the first disk of the `virt` machine of QEMU.
pub(crate) mod mmio {
    use crate::drivers::arm::blk;

    pub fn read_sectors(lba: u32, count: u32, buf: &mut [u8]) -> bool {
        blk::read_sectors(lba as u64, count, buf)
    }
    pub fn write_sectors(lba: u32, count: u32, buf: &[u8]) -> bool {
        blk::write_sectors(lba as u64, count, buf)
    }
    pub fn flush() -> bool {
        blk::flush()
    }
}
