use alloc::vec::Vec;
#[path = "atapi.rs"]
mod atapi;
#[path = "sparse.rs"]
mod sparse;
use atapi::Atapi;
use sparse::Backing;

#[cfg(not(target_os = "linux"))]
use crate::errors::AsldError;

use super::{exit_reason, VmExitInfo};

const PRIMARY_DATA: u16 = 0x1f0;
const PRIMARY_ERROR_FEATURES: u16 = 0x1f1;
const PRIMARY_SECTOR_COUNT: u16 = 0x1f2;
const PRIMARY_LBA_LOW: u16 = 0x1f3;
const PRIMARY_LBA_MID: u16 = 0x1f4;
const PRIMARY_LBA_HIGH: u16 = 0x1f5;
const PRIMARY_DRIVE_HEAD: u16 = 0x1f6;
const PRIMARY_STATUS_COMMAND: u16 = 0x1f7;
const PRIMARY_ALT_STATUS_CONTROL: u16 = 0x3f6;
const SECTOR_SIZE: usize = 512;
const STATUS_ERR: u8 = 0x01;
const STATUS_DRQ: u8 = 0x08;
const STATUS_DRDY: u8 = 0x40;

#[derive(Clone, Debug, PartialEq, Eq)]
enum IdeStorage {
    None,
    Memory(Vec<u8>),
    #[cfg(not(target_os = "linux"))]
    OpticalBlock {
        device: u32,
        sectors: u32,
    },
    File {
        fd: u32,
        sectors: u32,
        writable: bool,
        sparse: Option<sparse::Sparse>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IdeController {
    storage: IdeStorage,
    slave_storage: IdeStorage,
    cd: Atapi,
    control: u8,
    irq: bool,
    error: u8,
    sector_count: u8,
    lba_low: u8,
    lba_mid: u8,
    lba_high: u8,
    drive_head: u8,
    status: u8,
    data: Vec<u8>,
    data_offset: usize,
    sector_transfer: bool,
    write_target: Option<WriteTarget>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct IdeIoAction {
    pub read_value: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WriteTarget {
    slave: bool,
    lba: u32,
    count: u32,
}

impl IdeController {
    pub(super) fn disabled() -> Self {
        Self {
            storage: IdeStorage::None,
            slave_storage: IdeStorage::None,
            cd: Atapi::new(IdeStorage::None),
            control: 0,
            irq: false,
            error: 0,
            sector_count: 0,
            lba_low: 0,
            lba_mid: 0,
            lba_high: 0,
            drive_head: 0xe0,
            status: 0,
            data: Vec::new(),
            data_offset: 0,
            sector_transfer: false,
            write_target: None,
        }
    }

    #[cfg(test)]
    fn with_memory_disk(bytes: Vec<u8>) -> Self {
        let mut controller = Self::disabled();
        controller.storage = IdeStorage::Memory(bytes);
        controller.status = STATUS_DRDY;
        controller
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn open_asl_disks(base_path: &str, seed_path: &str) -> Result<Self, AsldError> {
        let base = open_file_disk(base_path, true)
            .map_err(|_| AsldError::InvalidState("SeaBIOS boot disk is missing"))?;
        let seed = open_file_disk(seed_path, false).unwrap_or(IdeStorage::None);
        let mut controller = Self::disabled();
        controller.storage = base;
        controller.slave_storage = seed;
        controller.status = STATUS_DRDY;
        Ok(controller)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn open_vm_disks(primary: &str, secondary: &str, iso: &str) -> Result<Self, AsldError> {
        if (!primary.is_empty() && (primary == secondary || primary == iso))
            || (!secondary.is_empty() && secondary == iso)
        {
            return Err(AsldError::InvalidState("a disk can only be attached once"));
        }
        let mut controller = Self::disabled();
        let result = (|| {
            if !primary.is_empty() {
                controller.storage = open_file_disk(primary, true)?;
                controller.status = STATUS_DRDY;
            }
            if !secondary.is_empty() {
                controller.slave_storage = open_file_disk(secondary, true)?;
            }
            if !iso.is_empty() {
                let media = if iso == "/dev/sdb" {
                    open_optical_block()?
                } else {
                    open_file_disk(iso, false)?
                };
                controller.cd = Atapi::new(media);
                if controller.cd.media.sectors() % 4 != 0 {
                    return Err(AsldError::InvalidState("incomplete ISO sector"));
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            controller.close();
            return Err(e);
        }
        Ok(controller)
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn open_read_only(path: &str) -> Result<Self, AsldError> {
        let storage = open_file_disk(path, false)
            .map_err(|_| AsldError::InvalidState("SeaBIOS boot disk is missing"))?;
        let mut controller = Self::disabled();
        controller.storage = storage;
        controller.status = STATUS_DRDY;
        Ok(controller)
    }
}

impl IdeStorage {
    fn sectors(&self) -> u32 {
        match self {
            Self::Memory(bytes) => (bytes.len() / SECTOR_SIZE) as u32,
            Self::File { sectors, .. } => *sectors,
            #[cfg(not(target_os = "linux"))]
            Self::OpticalBlock { sectors, .. } => *sectors,
            Self::None => 0,
        }
    }
}

struct ImageFile(u32);
impl Backing for ImageFile {
    fn read_at(&mut self, offset: usize, out: &mut [u8]) -> bool {
        read_disk_file(self.0, offset, out)
    }
    fn write_at(&mut self, offset: usize, data: &[u8]) -> bool {
        write_disk_file(self.0, offset, data)
    }
    fn flush(&mut self) -> bool {
        #[cfg(not(target_os = "linux"))]
        {
            anyos_std::fs::fsync(self.0 as i32)
        }
        #[cfg(target_os = "linux")]
        {
            true
        }
    }
}

// Read-only optical input for a secondary virtual disk containing a raw ISO.
// Never expose partitions or a writable physical-disk path.
#[cfg(not(target_os = "linux"))]
fn open_optical_block() -> Result<IdeStorage, AsldError> {
    use anyos_std::sys;
    let mut list = [0u8; 64 * 32];
    let n = sys::disk_list(&mut list) as usize;
    if n <= 32 {
        for dev in list.chunks_exact(64).take(n) {
            if dev[1] != 1 || dev[2] != 255 {
                continue;
            }
            let size = u64::from_le_bytes(dev[16..24].try_into().unwrap());
            let mut probe = [0; 512];
            let device = dev[0] as u32;
            if size > 68
                && size <= u32::MAX as u64
                && sys::disk_read(device, 64, 1, &mut probe) == 1
                && matches!(&probe[1..6], b"CD001" | b"BEA01")
            {
                return Ok(IdeStorage::OpticalBlock {
                    device,
                    sectors: size as u32,
                });
            }
        }
    }
    Err(AsldError::InvalidState(
        "secondary drive does not contain an ISO",
    ))
}

#[cfg(not(target_os = "linux"))]
fn open_file_disk(path: &str, writable: bool) -> Result<IdeStorage, AsldError> {
    use anyos_std::fs;
    let error = AsldError::InvalidState("invalid disk image");
    let mut stat = [0; 7];
    if path.len() > 255
        || !path.starts_with('/')
        || path.starts_with("/dev/")
        || fs::stat(path, &mut stat) != 0
        || stat[0] != 0
    {
        return Err(error);
    }
    let fd = fs::open(path, if writable { fs::O_WRITE } else { 0 });
    if fd == 0 || fd == u32::MAX {
        return Err(error);
    }
    let result = (|| {
        let size = usize::try_from(fs::lseek64(fd, 0, fs::SEEK_END)?).ok()?;
        let sparse = if path.ends_with(".avmdisk") {
            Some(sparse::Sparse::open(&mut ImageFile(fd), size)?)
        } else {
            None
        };
        let size = sparse.as_ref().map(|s| s.size).unwrap_or(size);
        if size < 512 || size % 512 != 0 || (writable && size > (128usize << 30)) {
            return None;
        }
        Some(IdeStorage::File {
            fd,
            sectors: u32::try_from(size / 512).ok()?,
            writable,
            sparse,
        })
    })();
    if result.is_none() {
        fs::close(fd);
    }
    result.ok_or(error)
}

impl IdeController {
    #[cfg(not(target_os = "linux"))]
    pub(super) fn close(&self) {
        for storage in [&self.storage, &self.slave_storage, &self.cd.media] {
            if let IdeStorage::File { fd, .. } = storage {
                let _ = anyos_std::fs::close(*fd);
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn close(&self) {}

    pub(super) fn pending_irqs(&self) -> [Option<u8>; 2] {
        [
            (self.irq && self.control & 2 == 0).then_some(14),
            self.cd.pending_irq().then_some(15),
        ]
    }

    #[cfg(test)]
    fn pending_irq(&self) -> Option<u8> {
        self.pending_irqs().into_iter().flatten().next()
    }
    pub(super) fn ack_irq(&mut self, line: u8) {
        if line == 14 {
            self.irq = false;
        } else if line == 15 {
            self.cd.irq = false;
        }
    }

    pub(super) fn io_action(&mut self, exit: &VmExitInfo) -> Option<IdeIoAction> {
        if exit.reason != exit_reason::IO_INSTRUCTION || !is_ide_port(exit.io_port) {
            return None;
        }

        if (atapi::DATA..=atapi::DATA + 7).contains(&exit.io_port) || exit.io_port == atapi::CONTROL
        {
            let width = (exit.access_size as usize).clamp(1, 4);
            let read_value = if exit.is_read != 0 {
                Some(self.cd.read(exit.io_port, width))
            } else {
                self.cd.write(exit.io_port, exit.io_data as u32, width);
                None
            };
            return Some(IdeIoAction { read_value });
        }
        // A missing drive cannot echo the ATA signature probe. Selecting
        // either drive and resetting the channel must still be possible.
        if !self.has_disk()
            && !matches!(
                exit.io_port,
                PRIMARY_DRIVE_HEAD | PRIMARY_ALT_STATUS_CONTROL
            )
        {
            return Some(IdeIoAction {
                read_value: (exit.is_read != 0).then_some(0),
            });
        }
        if exit.is_read != 0 {
            if exit.io_port == PRIMARY_STATUS_COMMAND {
                self.irq = false;
            }
            if exit.io_port == PRIMARY_DATA && exit.access_size == 4 {
                return Some(IdeIoAction {
                    read_value: Some(
                        self.read_data_word() as u32 | ((self.read_data_word() as u32) << 16),
                    ),
                });
            }
            return Some(IdeIoAction {
                read_value: Some(self.read_port(exit.io_port)),
            });
        }

        if exit.io_port == PRIMARY_DATA {
            self.write_data_port(exit.io_data as u32, exit.access_size as u32);
            return Some(IdeIoAction { read_value: None });
        }

        let value = (exit.io_data & 0xff) as u8;
        match exit.io_port {
            PRIMARY_ERROR_FEATURES => {}
            PRIMARY_SECTOR_COUNT => self.sector_count = value,
            PRIMARY_LBA_LOW => self.lba_low = value,
            PRIMARY_LBA_MID => self.lba_mid = value,
            PRIMARY_LBA_HIGH => self.lba_high = value,
            PRIMARY_DRIVE_HEAD => {
                if (value ^ self.drive_head) & 0x10 != 0 {
                    // A second device must never inherit a pending write.
                    self.write_target = None;
                    self.data.clear();
                    self.data_offset = 0;
                    self.irq = false;
                }
                self.drive_head = value;
                self.status = if self.has_disk() { STATUS_DRDY } else { 0 };
            }
            PRIMARY_STATUS_COMMAND => {
                self.write_target = None;
                self.data.clear();
                self.data_offset = 0;
                self.execute_command(value);
                self.irq = self.has_disk() && self.write_target.is_none();
            }
            PRIMARY_ALT_STATUS_CONTROL => {
                if value & 4 != 0 || self.control & 4 != 0 {
                    self.sector_count = 1;
                    self.lba_low = 1;
                    self.lba_mid = 0;
                    self.lba_high = 0;
                    self.drive_head = 0xa0;
                    self.error = 1;
                    self.write_target = None;
                    self.data.clear();
                    self.data_offset = 0;
                    self.irq = false;
                    self.status = if self.has_disk() { STATUS_DRDY } else { 0 };
                }
                self.control = value;
            }
            _ => {}
        }
        Some(IdeIoAction { read_value: None })
    }

    pub(super) fn data_string_read_into(
        &mut self,
        exit: &VmExitInfo,
        buffer: &mut [u8],
    ) -> Option<usize> {
        if exit.reason != exit_reason::IO_INSTRUCTION
            || !matches!(exit.io_port, PRIMARY_DATA | atapi::DATA)
            || exit.is_read == 0
            || !matches!(exit.access_size, 2 | 4)
        {
            return None;
        }

        let n = buffer.len() / exit.access_size as usize * exit.access_size as usize;
        if exit.io_port == atapi::DATA {
            self.cd.read_data(&mut buffer[..n]);
        } else if self.has_disk() && self.write_target.is_none() {
            let count = n.min(self.data.len().saturating_sub(self.data_offset));
            buffer[..count].copy_from_slice(&self.data[self.data_offset..self.data_offset + count]);
            buffer[count..n].fill(0);
            self.advance_data(count);
        } else {
            buffer[..n].fill(0);
        }
        Some(n)
    }

    pub(super) fn data_string_write_from(
        &mut self,
        exit: &VmExitInfo,
        buffer: &[u8],
    ) -> Option<usize> {
        if exit.reason != exit_reason::IO_INSTRUCTION
            || !matches!(exit.io_port, PRIMARY_DATA | atapi::DATA)
            || exit.is_read != 0
            || !matches!(exit.access_size, 2 | 4)
        {
            return None;
        }
        if exit.io_port == atapi::DATA {
            for chunk in buffer.chunks_exact(2) {
                self.cd.write(
                    atapi::DATA,
                    u16::from_le_bytes([chunk[0], chunk[1]]) as u32,
                    2,
                );
            }
            return Some(buffer.len() & !1);
        }
        self.write_data_bytes(buffer);
        Some(buffer.len())
    }

    fn read_port(&mut self, port: u16) -> u32 {
        match port {
            PRIMARY_DATA => self.read_data_word() as u32,
            PRIMARY_ERROR_FEATURES => self.error as u32,
            PRIMARY_SECTOR_COUNT => self.sector_count as u32,
            PRIMARY_LBA_LOW => self.lba_low as u32,
            PRIMARY_LBA_MID => self.lba_mid as u32,
            PRIMARY_LBA_HIGH => self.lba_high as u32,
            PRIMARY_DRIVE_HEAD => self.drive_head as u32,
            PRIMARY_STATUS_COMMAND | PRIMARY_ALT_STATUS_CONTROL => self.status as u32,
            _ => 0,
        }
    }

    fn sector_count(&self) -> u32 {
        self.selected_storage().sectors()
    }

    fn selected_lba(&self) -> u32 {
        if self.drive_head & 0x40 == 0 {
            let cylinder = u16::from_le_bytes([self.lba_mid, self.lba_high]) as u32;
            if !(1..=63).contains(&self.lba_low) {
                return u32::MAX;
            }
            return (cylinder * 16 + (self.drive_head & 15) as u32) * 63 + self.lba_low as u32 - 1;
        }
        ((self.drive_head as u32 & 0x0f) << 24)
            | ((self.lba_high as u32) << 16)
            | ((self.lba_mid as u32) << 8)
            | self.lba_low as u32
    }

    fn selected_sector_count(&self) -> u32 {
        if self.sector_count == 0 {
            256
        } else {
            self.sector_count as u32
        }
    }

    fn has_disk(&self) -> bool {
        !matches!(self.selected_storage(), IdeStorage::None)
    }

    fn selected_slave(&self) -> bool {
        (self.drive_head & 0x10) != 0
    }

    fn selected_storage(&self) -> &IdeStorage {
        if self.selected_slave() {
            &self.slave_storage
        } else {
            &self.storage
        }
    }

    fn read_sectors(&mut self) {
        let lba = self.selected_lba();
        let count = self.selected_sector_count();
        let byte_count = (count as usize).saturating_mul(SECTOR_SIZE);
        let offset = (lba as usize).saturating_mul(SECTOR_SIZE);
        let end = offset.saturating_add(byte_count);
        if !self.has_disk() || end > (self.sector_count() as usize * SECTOR_SIZE) {
            self.set_error(0x04);
            return;
        }

        self.data.resize(byte_count, 0);
        let ok = if self.selected_slave() {
            read_storage(&mut self.slave_storage, offset, end, &mut self.data)
        } else {
            read_storage(&mut self.storage, offset, end, &mut self.data)
        };
        if ok {
            self.data_offset = 0;
            self.error = 0;
            self.status = STATUS_DRDY | STATUS_DRQ;
        } else {
            self.set_error(0x04);
        }
    }

    fn prepare_write_sectors(&mut self) {
        let lba = self.selected_lba();
        let count = self.selected_sector_count();
        let byte_count = (count as usize).saturating_mul(SECTOR_SIZE);
        let offset = (lba as usize).saturating_mul(SECTOR_SIZE);
        let end = offset.saturating_add(byte_count);
        if !self.has_disk() || end > (self.sector_count() as usize * SECTOR_SIZE) {
            self.set_error(0x04);
            return;
        }
        self.data.clear();
        self.data.resize(byte_count, 0);
        self.data_offset = 0;
        self.write_target = Some(WriteTarget {
            slave: self.selected_slave(),
            lba,
            count,
        });
        self.error = 0;
        self.status = STATUS_DRDY | STATUS_DRQ;
    }

    fn identify(&mut self) {
        if !self.has_disk() {
            self.set_error(0x04);
            return;
        }

        self.data.clear();
        self.data.resize(SECTOR_SIZE, 0);
        write_ide_word(&mut self.data, 0, 0x0040);
        write_ide_ascii(&mut self.data, 10, 10, "ANYOS0000000000000000");
        write_ide_ascii(&mut self.data, 23, 4, "1.0");
        write_ide_ascii(&mut self.data, 27, 20, "anyOS AVM ATA disk");
        write_ide_word(&mut self.data, 49, 1 << 9);
        write_ide_word(&mut self.data, 53, 1);
        let sectors = self.sector_count();
        // Legacy INT 13h probes use the translated geometry from IDENTIFY.
        // The LBA capacity below remains exact for non-cylinder-aligned images.
        let cylinders = (sectors / (16 * 63)).clamp(1, 16383);
        let capacity = (cylinders * 16 * 63).min(sectors);
        for (word, value) in [
            (1, cylinders as u16),
            (3, 16),
            (6, 63),
            (54, cylinders as u16),
            (55, 16),
            (56, 63),
            (57, capacity as u16),
            (58, (capacity >> 16) as u16),
        ] {
            write_ide_word(&mut self.data, word, value);
        }
        write_ide_word(&mut self.data, 60, (sectors & 0xffff) as u16);
        write_ide_word(&mut self.data, 61, (sectors >> 16) as u16);
        write_ide_word(&mut self.data, 80, 0x007e);
        // This controller implements LBA28 PIO, not a 48-bit task file.
        write_ide_word(&mut self.data, 83, (1 << 14) | (1 << 12));
        write_ide_word(&mut self.data, 86, 1 << 12);
        self.data_offset = 0;
        self.error = 0;
        self.status = STATUS_DRDY | STATUS_DRQ;
    }

    // READ/WRITE SECTORS uses one PIO block per sector. An IRQ-driven
    // guest reads the task file between blocks, even when the host batches IO.
    fn advance_data(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let before = self.data_offset / SECTOR_SIZE;
        self.data_offset += n;
        let sectors = self.data_offset / SECTOR_SIZE - before;
        if self.sector_transfer && sectors != 0 {
            self.sector_count = self.sector_count.wrapping_sub(sectors as u8);
            let next = self.selected_lba().wrapping_add(sectors as u32);
            if self.drive_head & 0x40 != 0 {
                self.lba_low = next as u8;
                self.lba_mid = (next >> 8) as u8;
                self.lba_high = (next >> 16) as u8;
                self.drive_head = (self.drive_head & 0xf0) | ((next >> 24) as u8 & 15);
            } else {
                self.lba_low = (next % 63 + 1) as u8;
                self.drive_head = (self.drive_head & 0xf0) | ((next / 63) as u8 & 15);
                [self.lba_mid, self.lba_high] = ((next / (63 * 16)) as u16).to_le_bytes();
            }
            self.irq = self.data_offset < self.data.len();
        }
        if self.data_offset >= self.data.len() {
            if self.write_target.is_some() {
                self.commit_write();
                return;
            }
            self.data.clear();
            self.data_offset = 0;
            self.status = if self.has_disk() { STATUS_DRDY } else { 0 };
        }
    }

    fn read_data_word(&mut self) -> u16 {
        if self.write_target.is_some() || self.data_offset + 1 >= self.data.len() {
            return 0;
        }
        let value =
            u16::from_le_bytes([self.data[self.data_offset], self.data[self.data_offset + 1]]);
        self.advance_data(2);
        value
    }

    fn write_data_port(&mut self, value: u32, access_size: u32) {
        if access_size == 4 {
            self.write_data_bytes(&value.to_le_bytes());
        } else if access_size == 1 {
            let bytes = [(value & 0xff) as u8];
            self.write_data_bytes(&bytes);
        } else {
            let bytes = (value as u16).to_le_bytes();
            self.write_data_bytes(&bytes);
        }
    }

    fn write_data_bytes(&mut self, bytes: &[u8]) {
        if self.write_target.is_none() || self.data_offset >= self.data.len() {
            self.set_error(0x04);
            return;
        }
        let count = bytes.len().min(self.data.len() - self.data_offset);
        self.data[self.data_offset..self.data_offset + count].copy_from_slice(&bytes[..count]);
        self.advance_data(count);
    }

    fn commit_write(&mut self) {
        let Some(target) = self.write_target.take() else {
            return;
        };
        let offset = target.lba as usize * SECTOR_SIZE;
        let expected = target.count as usize * SECTOR_SIZE;
        let data = self.data.as_slice();
        let ok = if data.len() == expected {
            let storage = if target.slave {
                &mut self.slave_storage
            } else {
                &mut self.storage
            };
            match storage {
                IdeStorage::Memory(bytes) => {
                    let end = offset.saturating_add(data.len());
                    if end <= bytes.len() {
                        bytes[offset..end].copy_from_slice(data);
                        true
                    } else {
                        false
                    }
                }
                IdeStorage::File {
                    fd,
                    writable,
                    sparse,
                    ..
                } => {
                    *writable
                        && if let Some(map) = sparse {
                            map.write(&mut ImageFile(*fd), offset, data)
                        } else {
                            write_disk_file(*fd, offset, data)
                        }
                }
                _ => false,
            }
        } else {
            false
        };
        self.data.clear();
        self.data_offset = 0;
        self.irq = true;
        if ok {
            self.error = 0;
            self.status = if self.has_disk() { STATUS_DRDY } else { 0 };
        } else {
            self.set_error(0x04);
        }
    }

    fn execute_command(&mut self, command: u8) {
        self.sector_transfer = matches!(command, 0x20 | 0x30);
        match command {
            0x20 => self.read_sectors(),
            0x30 => self.prepare_write_sectors(),
            0x90 | 0x91 | 0xef | 0xe7 => {
                if command == 0xe7 {
                    if let IdeStorage::File {
                        fd, writable: true, ..
                    } = self.selected_storage()
                    {
                        if !ImageFile(*fd).flush() {
                            self.set_error(4);
                            return;
                        }
                    }
                }
                self.error = 0;
                self.status = if self.has_disk() { STATUS_DRDY } else { 0 };
            }
            0xec => self.identify(),
            _ => self.set_error(0x04),
        }
    }

    fn set_error(&mut self, error: u8) {
        self.error = error;
        self.write_target = None;
        self.data.clear();
        self.data_offset = 0;
        self.status = if self.has_disk() {
            STATUS_DRDY | STATUS_ERR
        } else {
            STATUS_ERR
        };
    }
}

fn read_storage(storage: &mut IdeStorage, offset: usize, end: usize, data: &mut [u8]) -> bool {
    match storage {
        IdeStorage::Memory(bytes) => {
            data.copy_from_slice(&bytes[offset..end]);
            true
        }
        IdeStorage::File { fd, sparse, .. } => {
            if let Some(map) = sparse {
                map.read(&mut ImageFile(*fd), offset, data)
            } else {
                read_disk_file(*fd, offset, data)
            }
        }
        #[cfg(not(target_os = "linux"))]
        IdeStorage::OpticalBlock { device, .. } => {
            let first = offset / 512;
            let count = end.div_ceil(512) - first;
            if offset % 512 == 0 && data.len() == count * 512 {
                return anyos_std::sys::disk_read(*device, first as u64, count as u32, data)
                    == count as u32;
            }
            let mut buf = alloc::vec![0;count*512];
            if anyos_std::sys::disk_read(*device, first as u64, count as u32, &mut buf)
                != count as u32
            {
                return false;
            }
            data.copy_from_slice(&buf[offset % 512..offset % 512 + data.len()]);
            true
        }
        IdeStorage::None => false,
    }
}

#[cfg(not(target_os = "linux"))]
fn read_disk_file(fd: u32, offset: usize, data: &mut [u8]) -> bool {
    use anyos_std::fs;
    if fs::lseek64(fd, offset as i64, fs::SEEK_SET) != Some(offset as u64) {
        return false;
    }
    let mut done = 0usize;
    while done < data.len() {
        let n = fs::read(fd, &mut data[done..]) as usize;
        if n == 0 || n > data.len() - done {
            return false;
        }
        done += n;
    }
    true
}

#[cfg(target_os = "linux")]
fn read_disk_file(_fd: u32, _offset: usize, _data: &mut [u8]) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
fn write_disk_file(fd: u32, offset: usize, data: &[u8]) -> bool {
    use anyos_std::fs;
    if fs::lseek64(fd, offset as i64, fs::SEEK_SET) != Some(offset as u64) {
        return false;
    }
    let mut done = 0usize;
    while done < data.len() {
        let n = fs::write(fd, &data[done..]) as usize;
        if n == 0 || n > data.len() - done {
            return false;
        }
        done += n;
    }
    true
}

#[cfg(target_os = "linux")]
fn write_disk_file(_fd: u32, _offset: usize, _data: &[u8]) -> bool {
    false
}

fn is_ide_port(port: u16) -> bool {
    if (atapi::DATA..=atapi::DATA + 7).contains(&port) || port == atapi::CONTROL {
        return true;
    }
    matches!(
        port,
        PRIMARY_DATA
            | PRIMARY_ERROR_FEATURES
            | PRIMARY_SECTOR_COUNT
            | PRIMARY_LBA_LOW
            | PRIMARY_LBA_MID
            | PRIMARY_LBA_HIGH
            | PRIMARY_DRIVE_HEAD
            | PRIMARY_STATUS_COMMAND
            | PRIMARY_ALT_STATUS_CONTROL
    )
}

fn write_ide_word(buffer: &mut [u8], word_index: usize, value: u16) {
    let offset = word_index * 2;
    if offset + 1 < buffer.len() {
        buffer[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
}

fn write_ide_ascii(buffer: &mut [u8], word_index: usize, word_count: usize, text: &str) {
    let offset = word_index * 2;
    let len = word_count * 2;
    if offset + len > buffer.len() {
        return;
    }
    let target = &mut buffer[offset..offset + len];
    target.fill(b' ');
    for (index, byte) in text.as_bytes().iter().copied().take(len).enumerate() {
        let word = index & !1;
        let swapped = word + (1 - (index & 1));
        target[swapped] = byte;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IdeController, IdeStorage, PRIMARY_DATA, PRIMARY_LBA_LOW, PRIMARY_SECTOR_COUNT,
        PRIMARY_STATUS_COMMAND, SECTOR_SIZE, STATUS_DRDY, STATUS_DRQ,
    };
    use crate::vm::{exit_reason, VmExitInfo};

    #[test]
    fn identifies_and_reads_boot_sector() {
        let mut disk = alloc::vec![0u8; 2 * SECTOR_SIZE];
        disk[0] = 0xeb;
        disk[1] = 0x3c;
        disk[510] = 0x55;
        disk[511] = 0xaa;
        disk[512] = 0x42;
        let mut state = IdeController::with_memory_disk(disk);

        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_STATUS_COMMAND,
            is_read: 0,
            io_data: 0xec,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(state.status, STATUS_DRDY | STATUS_DRQ);
        let identify_word0 = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_DATA,
            access_size: 2,
            is_read: 1,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(identify_word0.unwrap().read_value, Some(0x0040));

        state.data.clear();
        state.data_offset = 0;
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_SECTOR_COUNT,
            is_read: 0,
            io_data: 1,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_LBA_LOW,
            is_read: 0,
            io_data: 0,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_STATUS_COMMAND,
            is_read: 0,
            io_data: 0x20,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(state.status, STATUS_DRDY | STATUS_DRQ);
        let boot_word0 = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_DATA,
            access_size: 2,
            is_read: 1,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(boot_word0.unwrap().read_value, Some(0x3ceb));

        let mut buffer = [0u8; 4];
        let copied = state.data_string_read_into(
            &VmExitInfo {
                reason: exit_reason::IO_INSTRUCTION,
                io_port: PRIMARY_DATA,
                access_size: 2,
                is_read: 1,
                instruction_len: 1,
                ..VmExitInfo::default()
            },
            &mut buffer,
        );
        assert_eq!(copied, Some(4));
        assert_eq!(buffer, [0, 0, 0, 0]);
    }

    #[test]
    fn writes_memory_disk_sector() {
        let disk = alloc::vec![0u8; 2 * SECTOR_SIZE];
        let mut state = IdeController::with_memory_disk(disk);

        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_SECTOR_COUNT,
            is_read: 0,
            io_data: 1,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_LBA_LOW,
            is_read: 0,
            io_data: 1,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_STATUS_COMMAND,
            is_read: 0,
            io_data: 0x30,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(state.status, STATUS_DRDY | STATUS_DRQ);
        for _ in 0..(SECTOR_SIZE / 2) {
            let _ = state.io_action(&VmExitInfo {
                reason: exit_reason::IO_INSTRUCTION,
                io_port: PRIMARY_DATA,
                access_size: 2,
                is_read: 0,
                io_data: 0x55aa,
                instruction_len: 1,
                ..VmExitInfo::default()
            });
        }
        assert_eq!(state.status, STATUS_DRDY);
        match &state.storage {
            IdeStorage::Memory(bytes) => {
                assert_eq!(bytes[SECTOR_SIZE], 0xaa);
                assert_eq!(bytes[SECTOR_SIZE + 1], 0x55);
            }
            _ => panic!("expected memory disk"),
        }
    }

    #[test]
    fn primary_disk_and_cd_edges_are_independent() {
        let mut d = IdeController::disabled();
        d.irq = true;
        d.cd.irq = true;
        assert_eq!(d.pending_irqs(), [Some(14), Some(15)]);
        d.ack_irq(15);
        assert_eq!(d.pending_irqs(), [Some(14), None]);
        d.ack_irq(14);
        assert_eq!(d.pending_irqs(), [None, None]);
    }

    #[test]
    fn irq_driven_multisector_pio() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0;4*SECTOR_SIZE]);
        d.sector_count = 2;
        d.lba_low = 1;
        d.execute_command(0x30);
        d.write_data_bytes(&[0x1b; SECTOR_SIZE]);
        assert_eq!(
            (d.pending_irq(), d.sector_count, d.lba_low),
            (Some(14), 1, 2)
        );
        d.ack_irq(14);
        d.write_data_bytes(&[0x3e; SECTOR_SIZE]);
        assert_eq!(
            (d.pending_irq(), d.status, d.sector_count, d.lba_low),
            (Some(14), STATUS_DRDY, 0, 3)
        );
        d.ack_irq(14);
        d.sector_count = 2;
        d.lba_low = 1;
        d.execute_command(0x20);
        let input = VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_DATA,
            access_size: 4,
            is_read: 1,
            ..Default::default()
        };
        let mut buf = [0; SECTOR_SIZE];
        assert_eq!(d.data_string_read_into(&input, &mut buf), Some(SECTOR_SIZE));
        assert_eq!(buf, [0x1b; SECTOR_SIZE]);
        assert_eq!(
            (d.pending_irq(), d.sector_count, d.lba_low),
            (Some(14), 1, 2)
        );
        d.ack_irq(14);
        assert_eq!(d.data_string_read_into(&input, &mut buf), Some(SECTOR_SIZE));
        assert_eq!(buf, [0x3e; SECTOR_SIZE]);
        assert_eq!((d.pending_irq(), d.sector_count, d.lba_low), (None, 0, 3));
    }
    #[test]
    fn identifies_slave_seed_disk() {
        let mut state = IdeController::with_memory_disk(alloc::vec![0u8; 2 * SECTOR_SIZE]);
        state.slave_storage = IdeStorage::Memory(alloc::vec![0u8; 4 * SECTOR_SIZE]);
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: super::PRIMARY_DRIVE_HEAD,
            is_read: 0,
            io_data: 0xf0,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        let _ = state.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_STATUS_COMMAND,
            is_read: 0,
            io_data: 0xec,
            instruction_len: 1,
            ..VmExitInfo::default()
        });
        assert_eq!(state.status, STATUS_DRDY | STATUS_DRQ);
        assert_eq!(state.sector_count(), 4);
    }
}
