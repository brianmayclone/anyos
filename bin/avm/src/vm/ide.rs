use alloc::{boxed::Box, vec::Vec};
#[path = "atapi.rs"]
mod atapi;
#[path = "background.rs"]
pub(super) mod background;
#[path = "dma.rs"]
mod dma;
#[path = "sparse.rs"]
mod sparse;
use atapi::Atapi;
use background::{Background, Job, Work};
use sparse::Backing;

#[cfg(any(test, not(target_os = "linux")))]
use crate::errors::VmError;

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
const MAX_MULTIPLE: u8 = 16;
const ERROR_ABRT: u8 = 0x04;
const ERROR_IDNF: u8 = 0x10;
const ERROR_UNC: u8 = 0x40;
const STATUS_ERR: u8 = 0x01;
const STATUS_DRQ: u8 = 0x08;
const STATUS_DRDY: u8 = 0x40;
const STATUS_BSY: u8 = 0x80;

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
    /// Away with a job in the background.
    Lent {
        sectors: u32,
        writable: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IdeController {
    storage: IdeStorage,
    slave_storage: IdeStorage,
    // Optional ATA slave sharing the secondary channel with the DVD.
    secondary: Option<Box<IdeController>>,
    secondary_channel: bool,
    cd: Atapi,
    control: u8,
    irq: bool,
    error: u8,
    features: u8,
    multiple: [u8; 2],
    write_cache: [bool; 2],
    sector_count: u8,
    lba_low: u8,
    lba_mid: u8,
    lba_high: u8,
    drive_head: u8,
    status: u8,
    data: Vec<u8>,
    data_offset: usize,
    block_sectors: u16,
    dma_write: Option<bool>,
    /// Guest memory of the DMA transfer that runs in the background.
    dma_ranges: Vec<core::ops::Range<usize>>,
    background: Background,
    /// The chosen mode as a bit, multiword in 0 to 2 and Ultra DMA in 4 to 6
    dma_modes: [u8; 2],
    bm: [dma::BusMaster; 2],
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
            secondary: None,
            secondary_channel: false,
            cd: Atapi::new(IdeStorage::None),
            control: 0,
            irq: false,
            error: 0,
            features: 0,
            multiple: [MAX_MULTIPLE; 2],
            write_cache: [true; 2],
            sector_count: 0,
            lba_low: 0,
            lba_mid: 0,
            lba_high: 0,
            drive_head: 0xe0,
            status: 0,
            data: Vec::new(),
            data_offset: 0,
            block_sectors: 0,
            dma_write: None,
            dma_ranges: Vec::new(),
            background: Background::PRIMARY,
            dma_modes: [0; 2],
            bm: Default::default(),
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

    #[cfg(any(test, not(target_os = "linux")))]
    pub fn open_drives(
        primary: &str,
        secondary: &str,
        third: &str,
        iso: &str,
    ) -> Result<Self, VmError> {
        let paths = [primary, secondary, third, iso];
        for (i, path) in paths.iter().enumerate() {
            if !path.is_empty()
                && paths[..i]
                    .iter()
                    .any(|other| path.eq_ignore_ascii_case(other))
            {
                return Err(VmError::InvalidState("a disk can only be attached once"));
            }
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
            if !third.is_empty() {
                let mut slave = Self::disabled();
                slave.secondary_channel = true;
                slave.background = Background::SECONDARY;
                slave.slave_storage = open_file_disk(third, true)?;
                controller.secondary = Some(Box::new(slave));
            }
            if iso.is_empty() {
                // Keep a discoverable empty DVD tray on disk-only boots.
                controller.cd = Atapi::new(IdeStorage::Memory(Vec::new()));
            } else {
                let media = match iso {
                    #[cfg(not(target_os = "linux"))]
                    "/dev/sdb" => open_optical_block()?,
                    _ => open_file_disk(iso, false)?,
                };
                controller.cd = Atapi::new(media);
                if controller.cd.media.sectors() % 4 != 0 {
                    return Err(VmError::InvalidState("incomplete ISO sector"));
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
    pub(super) fn open_read_only(path: &str) -> Result<Self, VmError> {
        let storage = open_file_disk(path, false)
            .map_err(|_| VmError::InvalidState("SeaBIOS boot disk is missing"))?;
        let mut controller = Self::disabled();
        controller.storage = storage;
        controller.status = STATUS_DRDY;
        Ok(controller)
    }
}

impl IdeStorage {
    fn writable(&self) -> bool {
        matches!(
            self,
            Self::Memory(_) | Self::File { writable: true, .. } | Self::Lent { writable: true, .. }
        )
    }

    /// Access may take long, so it belongs into the background.
    fn slow(&self) -> bool {
        !matches!(self, Self::None | Self::Memory(_))
    }

    fn lend(&mut self) -> Self {
        let lent = Self::Lent { sectors: self.sectors(), writable: self.writable() };
        core::mem::replace(self, lent)
    }

    fn flush(&mut self) -> bool {
        match self {
            Self::File {
                fd,
                writable: true,
                sparse,
                ..
            } => {
                let mut file = ImageFile(*fd);
                match sparse {
                    Some(map) => map.flush(&mut file),
                    None => file.flush(),
                }
            }
            _ => true,
        }
    }

    fn sectors(&self) -> u32 {
        match self {
            Self::Memory(bytes) => (bytes.len() / SECTOR_SIZE) as u32,
            Self::File { sectors, .. } | Self::Lent { sectors, .. } => *sectors,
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
        anyos_std::fs::fsync(self.0 as i32)
    }
}

// Read-only optical input for a secondary virtual disk containing a raw ISO.
// Never expose partitions or a writable physical-disk path.
#[cfg(not(target_os = "linux"))]
fn open_optical_block() -> Result<IdeStorage, VmError> {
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
    Err(VmError::InvalidState(
        "secondary drive does not contain an ISO",
    ))
}

#[cfg(any(test, not(target_os = "linux")))]
fn open_file_disk(path: &str, writable: bool) -> Result<IdeStorage, VmError> {
    use anyos_std::fs;
    let error = VmError::InvalidState("invalid disk image");
    let mut stat = [0; 7];
    if path.len() > 255
        || !path.starts_with('/')
        || path.as_bytes().contains(&0)
        || path.starts_with("/dev/")
        || path
            .split('/')
            .skip(1)
            .any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(error);
    }
    let result = if writable {
        fs::lstat(path, &mut stat)
    } else {
        fs::stat(path, &mut stat)
    };
    if result != 0 || stat[0] != 0 || (writable && stat[2] & 1 != 0) {
        return Err(error);
    }
    // Two independent extent tables must never publish mappings to the
    // same physical image. The lock lives until the final descriptor closes.
    let fd = fs::open(
        path,
        if writable {
            fs::O_WRITE | fs::O_EXLOCK
        } else {
            0
        },
    );
    if fd == u32::MAX {
        return Err(if writable {
            VmError::InvalidState("disk is in use or not writable")
        } else {
            error
        });
    }
    let result = (|| {
        let mut info = [0; 4];
        if fs::fstat(fd, &mut info) != 0 || info[0] != 0 {
            return None;
        }
        let size = usize::try_from(fs::lseek64(fd, 0, fs::SEEK_END)?).ok()?;
        // A renamed sparse image must never expose its extent table as
        // writable guest sectors. Also handle the GUI's uppercase suffix.
        let sparse_name = path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("avmdisk"));
        let mut signature = [0; 8];
        if writable && !sparse_name && !read_disk_file(fd, 0, &mut signature) {
            return None;
        }
        let sparse = if sparse_name || &signature == sparse::MAGIC {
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
    pub(super) fn close(&mut self) {
        if let Some(secondary) = &mut self.secondary {
            secondary.close();
        }
        self.settle();
        self.cd.settle();
        for storage in [&mut self.storage, &mut self.slave_storage, &mut self.cd.media] {
            if matches!(storage, IdeStorage::File { .. }) {
                if !storage.flush() {
                    anyos_std::println!("avm: failed to flush disk image before close");
                }
            }
            if let IdeStorage::File { fd, .. } = storage {
                if anyos_std::fs::close(*fd) != 0 {
                    anyos_std::println!("avm: failed to close disk image");
                }
            }
        }
        background::rest();
    }

    pub(super) fn dvd_ejected(&self) -> bool {
        self.cd.ejected
    }

    pub(super) fn insert_dvd(&mut self, data: Vec<u8>) -> bool {
        self.cd.insert(data)
    }

    pub(super) fn pending_irqs(&self) -> [Option<u8>; 2] {
        [
            (self.irq && self.control & 2 == 0).then_some(14),
            (self.cd.pending_irq()
                || self
                    .secondary
                    .as_ref()
                    .is_some_and(|s| s.irq && s.control & 2 == 0))
            .then_some(15),
        ]
    }

    #[cfg(test)]
    fn pending_irq(&self) -> Option<u8> {
        self.pending_irqs().into_iter().flatten().next()
    }
    pub(super) fn ack_irq(&mut self, line: u8) {
        if line == 14 || line == 15 {
            self.bm[usize::from(line - 14)].latch_interrupt();
        }
        if line == 14 {
            self.irq = false;
        } else if line == 15 {
            self.cd.irq = false;
            if let Some(secondary) = &mut self.secondary {
                secondary.ack_irq(14);
            }
        }
    }

    pub(super) fn io_action(&mut self, exit: &VmExitInfo) -> Option<IdeIoAction> {
        if exit.reason != exit_reason::IO_INSTRUCTION || !is_ide_port(exit.io_port) {
            return None;
        }

        if (atapi::DATA..=atapi::DATA + 7).contains(&exit.io_port) || exit.io_port == atapi::CONTROL
        {
            // The drive select and control writes address both devices. All
            // other cycles are decoded by the selected device only.
            if let Some(slave) = &mut self.secondary {
                let broadcast = exit.is_read == 0
                    && (exit.io_port == atapi::DATA + 6 || exit.io_port == atapi::CONTROL);
                if broadcast || slave.selected_slave() {
                    let mut translated = *exit;
                    translated.io_port = if exit.io_port == atapi::CONTROL {
                        PRIMARY_ALT_STATUS_CONTROL
                    } else {
                        PRIMARY_DATA + (exit.io_port - atapi::DATA)
                    };
                    let result = slave.io_action(&translated);
                    if !broadcast || slave.dma_write.is_some() || slave.background.busy() {
                        return result;
                    }
                }
            }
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

        // A pending DMA command owns the task file until completion or SRST.
        if (self.dma_write.is_some() || self.background.busy()) && exit.io_port != PRIMARY_ALT_STATUS_CONTROL {
            return Some(IdeIoAction { read_value: None });
        }
        if exit.io_port == PRIMARY_DATA {
            self.write_data_port(exit.io_data as u32, exit.access_size as u32);
            return Some(IdeIoAction { read_value: None });
        }

        let value = (exit.io_data & 0xff) as u8;
        match exit.io_port {
            PRIMARY_ERROR_FEATURES => self.features = value,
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
                self.irq = self.has_disk()
                    && self.write_target.is_none()
                    && self.dma_write.is_none()
                    && !self.background.busy();
            }
            PRIMARY_ALT_STATUS_CONTROL => {
                if value & 4 != 0 || self.control & 4 != 0 {
                    self.settle();
                    self.dma_write = None;
                    self.dma_modes = [0; 2];
                    self.bm[0] = Default::default();
                    self.sign();
                    self.drive_head = 0xa0;
                    self.features = 0;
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
            if let Some(slave) = self.secondary.as_mut().filter(|s| s.selected_slave()) {
                let mut translated = *exit;
                translated.io_port = PRIMARY_DATA;
                return slave.data_string_read_into(&translated, buffer);
            }
            self.cd.read_data(&mut buffer[..n]);
        } else if self.has_disk() && self.write_target.is_none() {
            let count = n.min(self.data.len().saturating_sub(self.data_offset));
            buffer[..count].copy_from_slice(&self.data[self.data_offset..self.data_offset + count]);
            buffer[count..n].fill(0);
            self.advance_read(count);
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
            if let Some(slave) = self.secondary.as_mut().filter(|s| s.selected_slave()) {
                let mut translated = *exit;
                translated.io_port = PRIMARY_DATA;
                return slave.data_string_write_from(&translated, buffer);
            }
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

    fn flush_selected(&mut self) -> bool {
        if self.selected_slave() {
            self.slave_storage.flush()
        } else {
            self.storage.flush()
        }
    }

    fn storage_mut(&mut self) -> &mut IdeStorage {
        if self.selected_slave() {
            &mut self.slave_storage
        } else {
            &mut self.storage
        }
    }

    /// Give the selected drive to the background.
    fn submit(&mut self, work: Work, data: Vec<u8>, flush: bool) {
        let storage = self.storage_mut().lend();
        self.background.submit(Job { storage, work, data, flush, ok: false });
    }

    /// Wait for the background and forget its result.
    fn settle(&mut self) {
        if let Some(job) = self.background.settle() {
            *self.storage_mut() = job.storage;
            self.dma_ranges.clear();
        }
    }

    fn start_transfer(&mut self, write: bool) {
        let lba = self.selected_lba();
        let count = self.selected_sector_count();
        if self.block_sectors == 0 || (write && !self.selected_storage().writable()) {
            self.set_error(ERROR_ABRT);
            return;
        }
        if lba
            .checked_add(count)
            .is_none_or(|end| end > self.sector_count())
        {
            self.set_error(ERROR_IDNF);
            return;
        }

        if write {
            self.prepare_write_block(WriteTarget {
                slave: self.selected_slave(),
                lba,
                count,
            });
        } else {
            // Prefetch a full command in one operation, independently of
            // the number of PIO interrupts the guest has requested.
            let offset = lba as usize * SECTOR_SIZE;
            let bytes = count as usize * SECTOR_SIZE;
            self.data.resize(bytes, 0);
            let storage = if self.selected_slave() {
                &mut self.slave_storage
            } else {
                &mut self.storage
            };
            if !read_storage(storage, offset, offset + bytes, &mut self.data) {
                self.set_error(ERROR_UNC);
                return;
            }
        }
        self.data_offset = 0;
        self.error = 0;
        self.status = STATUS_DRDY | STATUS_DRQ;
    }

    fn prepare_write_block(&mut self, target: WriteTarget) {
        let sectors = target.count.min(u32::from(self.block_sectors));
        self.data.resize(sectors as usize * SECTOR_SIZE, 0);
        self.data_offset = 0;
        self.write_target = Some(target);
    }

    fn identify(&mut self) {
        if !self.has_disk() {
            self.set_error(ERROR_ABRT);
            return;
        }

        self.data.clear();
        self.data.resize(SECTOR_SIZE, 0);
        write_ide_word(&mut self.data, 0, 0x0040);
        let device = self.selected_slave() as usize;
        let serial = if self.secondary_channel {
            "ANYOS000000000000002"
        } else {
            ["ANYOS000000000000000", "ANYOS000000000000001"][device]
        };
        write_ide_ascii(&mut self.data, 10, 10, serial);
        write_ide_ascii(&mut self.data, 23, 4, "1.0");
        write_ide_ascii(&mut self.data, 27, 20, "anyOS AVM disk");
        write_ide_word(&mut self.data, 47, 0x8000 | u16::from(MAX_MULTIPLE));
        write_ide_word(&mut self.data, 49, (1 << 9) | (1 << 8));
        write_ide_word(
            &mut self.data,
            63,
            7 | (u16::from(self.dma_modes[device] & 7) << 8),
        );
        // UEFI firmware reads word by word unless a disk offers Ultra DMA.
        write_ide_word(
            &mut self.data,
            88,
            7 | (u16::from(self.dma_modes[device] >> 4) << 8),
        );
        write_ide_word(&mut self.data, 53, 1 | 1 << 2);
        write_ide_word(
            &mut self.data,
            59,
            0x0100 | u16::from(self.multiple[device]),
        );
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
        if self.selected_storage().writable() {
            write_ide_word(&mut self.data, 82, 1 << 5);
            write_ide_word(&mut self.data, 85, u16::from(self.write_cache[device]) << 5);
        }
        // This controller implements LBA28, not a 48-bit task file.
        write_ide_word(&mut self.data, 83, (1 << 14) | (1 << 12));
        write_ide_word(&mut self.data, 86, 1 << 12);
        write_ide_word(&mut self.data, 87, 1 << 14);
        self.data_offset = 0;
        self.error = 0;
        self.status = STATUS_DRDY | STATUS_DRQ;
    }

    fn set_position(&mut self, next: u32, remaining: u32) {
        self.sector_count = remaining as u8;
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
    }

    fn advance_read(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let before = self.data_offset;
        self.data_offset += n;
        let done = self.data_offset == self.data.len();
        if self.block_sectors != 0 {
            // A guest DRQ block may span multiple host REP INSW exits.
            // Report the next LBA and IRQ only at a guest block boundary.
            // SET MULTIPLE MODE accepts only powers of two.
            let mask = !(usize::from(self.block_sectors) * SECTOR_SIZE - 1);
            let start = before & mask;
            let end = if done {
                self.data.len()
            } else {
                self.data_offset & mask
            };
            if end > start {
                let sectors = ((end - start) / SECTOR_SIZE) as u32;
                let remaining = ((self.data.len() - end) / SECTOR_SIZE) as u32;
                self.set_position(self.selected_lba().wrapping_add(sectors), remaining);
                self.irq = !done;
            }
        }
        if done {
            self.data.clear();
            self.data_offset = 0;
            self.status = STATUS_DRDY;
        }
    }

    fn read_data_word(&mut self) -> u16 {
        if self.write_target.is_some() || self.data_offset + 1 >= self.data.len() {
            return 0;
        }
        let value =
            u16::from_le_bytes([self.data[self.data_offset], self.data[self.data_offset + 1]]);
        self.advance_read(2);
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

    fn write_data_bytes(&mut self, mut bytes: &[u8]) {
        if self.write_target.is_none() {
            // Ignore extra data after a failed transfer without hiding its error.
            if self.status & STATUS_ERR == 0 {
                self.set_error(ERROR_ABRT);
            }
            return;
        }
        while !bytes.is_empty() && self.write_target.is_some() {
            let count = bytes.len().min(self.data.len() - self.data_offset);
            self.data[self.data_offset..self.data_offset + count].copy_from_slice(&bytes[..count]);
            self.data_offset += count;
            bytes = &bytes[count..];
            if self.data_offset == self.data.len() {
                self.commit_write_block();
            }
        }
    }

    fn commit_write_block(&mut self) {
        let Some(mut target) = self.write_target.take() else {
            return;
        };
        let offset = target.lba as usize * SECTOR_SIZE;
        let storage = if target.slave {
            &mut self.slave_storage
        } else {
            &mut self.storage
        };
        let data = self.data.as_slice();
        let ok = write_storage(storage, offset, data);
        // Do not advance the task file or acknowledge the next block until the
        // backing accepted this one. SRST may discard only an unfinished block.
        self.irq = true;
        if !ok || (!self.write_cache[target.slave as usize] && !storage.flush()) {
            self.set_error(ERROR_ABRT);
            return;
        }
        let written = (data.len() / SECTOR_SIZE) as u32;
        target.lba += written;
        target.count -= written;
        self.set_position(target.lba, target.count);
        if target.count == 0 {
            self.data.clear();
            self.data_offset = 0;
            self.status = STATUS_DRDY;
        } else {
            self.prepare_write_block(target);
        }
    }

    fn execute_command(&mut self, command: u8) {
        let device = self.selected_slave() as usize;
        self.block_sectors = match command {
            0x20 | 0x30 => 1,
            0xc4 | 0xc5 => u16::from(self.multiple[device]),
            _ => 0,
        };
        match command {
            0x20 | 0xc4 => return self.start_transfer(false),
            0x30 | 0xc5 => return self.start_transfer(true),
            0xc8 | 0xc9 | 0xca | 0xcb => {
                self.dma_write = Some(command & 2 != 0);
                self.status = STATUS_DRDY | STATUS_DRQ;
                self.error = 0;
                return;
            }
            0x90 => {
                self.sign();
                self.status = STATUS_DRDY;
                return;
            }
            0x91 => {}
            0xc6 => {
                let count = self.sector_count;
                if count > MAX_MULTIPLE || (count != 0 && !count.is_power_of_two()) {
                    self.multiple[device] = 0;
                    return self.set_error(ERROR_ABRT);
                }
                self.multiple[device] = count;
            }
            0xe7 if self.selected_storage().slow() => {
                self.submit(Work::Flush, Vec::new(), true);
                self.status = STATUS_BSY;
                return;
            }
            0xe7 => {
                if !self.flush_selected() {
                    return self.set_error(ERROR_ABRT);
                }
            }
            0xec => return self.identify(),
            0xef => match self.features {
                // PIO default, PIO default without IORDY, or modes 0-4.
                0x03 if matches!(self.sector_count, 0 | 1 | 0x08..=0x0c) => {
                    self.dma_modes[device] = 0
                }
                0x03 if matches!(self.sector_count, 0x20..=0x22) => {
                    self.dma_modes[device] = 1 << (self.sector_count - 0x20)
                }
                0x03 if matches!(self.sector_count, 0x40..=0x42) => {
                    self.dma_modes[device] = 0x10 << (self.sector_count - 0x40)
                }
                0x02 | 0x82 if self.selected_storage().writable() => {
                    let enable = self.features == 0x02;
                    if !enable && !self.flush_selected() {
                        return self.set_error(ERROR_ABRT);
                    }
                    self.write_cache[device] = enable;
                }
                _ => return self.set_error(ERROR_ABRT),
            },
            _ => return self.set_error(ERROR_ABRT),
        }
        self.error = 0;
        self.status = STATUS_DRDY;
    }

    /// What a disk shows after a reset or its diagnosis: no fault, and that it
    /// is a disk. UEFI firmware recognizes it by this.
    fn sign(&mut self) {
        self.error = 1;
        self.sector_count = 1;
        self.lba_low = 1;
        self.lba_mid = 0;
        self.lba_high = 0;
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
        IdeStorage::None | IdeStorage::Lent { .. } => false,
    }
}

fn write_storage(storage: &mut IdeStorage, offset: usize, data: &[u8]) -> bool {
    match storage {
        IdeStorage::Memory(bytes) => {
            bytes[offset..offset + data.len()].copy_from_slice(data);
            true
        }
        IdeStorage::File {
            fd,
            writable: true,
            sparse,
            ..
        } => match sparse {
            Some(map) => map.write(&mut ImageFile(*fd), offset, data),
            None => write_disk_file(*fd, offset, data),
        },
        _ => false,
    }
}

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
        IdeController, IdeStorage, PRIMARY_ALT_STATUS_CONTROL, PRIMARY_DATA, PRIMARY_DRIVE_HEAD,
        PRIMARY_ERROR_FEATURES, PRIMARY_LBA_LOW, PRIMARY_SECTOR_COUNT, PRIMARY_STATUS_COMMAND,
        SECTOR_SIZE, STATUS_DRDY, STATUS_DRQ, STATUS_ERR, PRIMARY_LBA_HIGH, PRIMARY_LBA_MID, STATUS_BSY,
    };
    use crate::vm::{exit_reason, VmExitInfo};

    fn out(d: &mut IdeController, port: u16, value: u8) {
        d.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 1,
            io_data: value.into(),
            ..Default::default()
        })
        .unwrap();
    }

    fn status(d: &mut IdeController) -> u8 {
        read_register(d, PRIMARY_STATUS_COMMAND)
    }

    fn read_register(d: &mut IdeController, port: u16) -> u8 {
        d.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 1,
            is_read: 1,
            ..Default::default()
        })
        .unwrap()
        .read_value
        .unwrap() as u8
    }

    fn pio(read: bool) -> VmExitInfo {
        VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: PRIMARY_DATA,
            access_size: 2,
            is_read: read.into(),
            ..Default::default()
        }
    }

    fn identify_word(d: &mut IdeController, word: usize) -> u16 {
        out(d, PRIMARY_STATUS_COMMAND, 0xec);
        assert_eq!(status(d), STATUS_DRDY | STATUS_DRQ);
        let mut data = [0; SECTOR_SIZE];
        assert_eq!(
            d.data_string_read_into(&pio(true), &mut data),
            Some(SECTOR_SIZE)
        );
        u16::from_le_bytes([data[word * 2], data[word * 2 + 1]])
    }

    #[cfg(target_os = "linux")]
    fn image(name: &str, bytes: &[u8]) -> String {
        let path = std::env::temp_dir().join(format!("avm-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().into()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dma_and_flush_run_in_the_background() {
        let path = image("background", &[7; 4096]);
        let mut d = IdeController::open_drives(&path, "", "", "").unwrap();
        let mut ram = alloc::vec![0; 8192];
        // One descriptor: 512 bytes at 0x1000.
        ram[..8].copy_from_slice(&[0, 0x10, 0, 0, 0, 2, 0, 0x80]);
        let bm = |d: &mut IdeController, value: u64| {
            d.bus_master_io(0, &VmExitInfo { access_size: 1, io_data: value, ..Default::default() });
        };
        let start = |d: &mut IdeController, command: u8, direction: u64| {
            bm(d, 0);
            out(d, PRIMARY_DRIVE_HEAD, 0xe0);
            out(d, PRIMARY_LBA_LOW, 2);
            out(d, PRIMARY_LBA_MID, 0);
            out(d, PRIMARY_LBA_HIGH, 0);
            out(d, PRIMARY_SECTOR_COUNT, 1);
            out(d, PRIMARY_STATUS_COMMAND, command);
            bm(d, direction);
        };
        start(&mut d, 0xc8, 9);
        d.run_dma(&mut ram);
        // On its way: no interrupt, no data, and the registers are locked.
        assert_eq!((d.pending_irq(), ram[0x1000], d.sector_count()), (None, 0, 8));
        out(&mut d, PRIMARY_LBA_LOW, 5);
        d.run_dma(&mut ram);
        assert_eq!((d.pending_irq(), &ram[0x1000..0x1201]), (Some(14), &[&[7; 512][..], &[0]].concat()[..]));
        assert_eq!((d.selected_lba(), status(&mut d)), (3, STATUS_DRDY));

        ram[0x1000..0x1200].fill(9);
        start(&mut d, 0xca, 1);
        d.run_dma(&mut ram);
        ram[0x1000] = 1;
        d.run_dma(&mut ram);
        assert_eq!(status(&mut d), STATUS_DRDY);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xe7);
        assert_eq!((status(&mut d), d.pending_irq()), (STATUS_BSY, None));
        d.run_dma(&mut []);
        assert_eq!((d.pending_irq(), status(&mut d)), (Some(14), STATUS_DRDY));

        // A reset while the drive works, and memory that is gone.
        start(&mut d, 0xc8, 9);
        d.run_dma(&mut ram);
        out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 4);
        out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 0);
        assert!(!d.dma_ready() && matches!(d.storage, IdeStorage::File { .. }));
        start(&mut d, 0xc8, 9);
        d.run_dma(&mut ram);
        d.run_dma(&mut []);
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_ERR);
        // Closing brings the file back first.
        start(&mut d, 0xc8, 9);
        d.run_dma(&mut ram);
        d.close();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes[1024..1536].iter().all(|b| *b == 9) && bytes[1536] == 7);
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dvd_is_busy_while_it_reads() {
        let mut bytes = alloc::vec![0; 40 * 2048];
        bytes[34 * 2048..].fill(5);
        let path = image("dvd", &bytes);
        let base = super::atapi::DATA;
        let mut d = IdeController::open_drives("", "", "", &path).unwrap();
        let read = |d: &mut IdeController, lba: u8, blocks: u8| {
            out(d, base + 4, 0);
            out(d, base + 5, 8);
            out(d, base + 7, 0xa0);
            for b in [0x28, 0, 0, 0, 0, lba, 0, 0, blocks, 0, 0, 0] {
                out(d, base, b);
            }
        };
        let step = |d: &mut IdeController| {
            let state = read_register(d, super::atapi::CONTROL);
            d.run_dma(&mut []);
            state
        };
        // Two phases, of which only the first has to wait for the file.
        read(&mut d, 33, 2);
        assert_eq!((d.pending_irq(), step(&mut d)), (None, STATUS_BSY));
        for value in [0, 5] {
            assert_eq!((d.pending_irq(), step(&mut d)), (Some(15), STATUS_DRDY | STATUS_DRQ));
            let mut data = [1; 2048];
            d.cd.read_data(&mut data);
            assert_eq!(data, [value; 2048]);
        }
        assert_eq!(step(&mut d), STATUS_DRDY);
        // A reset brings the medium back, the next command works.
        read(&mut d, 0, 1);
        out(&mut d, base + 7, 8);
        assert!(!d.dma_ready());
        // The file became shorter: one more attempt, then an error.
        std::fs::File::options().write(true).open(&path).unwrap().set_len(2048).unwrap();
        read(&mut d, 0, 1);
        assert_eq!([step(&mut d), step(&mut d)], [STATUS_BSY; 2]);
        assert_eq!(step(&mut d), STATUS_DRDY | STATUS_DRQ);
        d.cd.read_data(&mut [0; 2048]);
        read(&mut d, 20, 1);
        assert_eq!([step(&mut d), step(&mut d)], [STATUS_BSY; 2]);
        assert_ne!(step(&mut d) & STATUS_ERR, 0);
        d.close();
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn third_disk_keeps_pio_data_across_reopen_and_dvd_selection() {
        use std::{env, fs::File, process};
        let paths = [0, 1, 2].map(|i| {
            env::temp_dir()
                .join(format!("avm-drive-{i}-{}.img", process::id()))
                .to_str()
                .unwrap()
                .to_string()
        });
        for path in &paths {
            File::create_new(path).unwrap().set_len(4096).unwrap();
        }
        let start = || IdeController::open_drives(&paths[0], &paths[1], &paths[2], "").unwrap();
        let base = super::atapi::DATA;
        let mut d = start();
        out(&mut d, base + 6, 0xf0);
        out(&mut d, base + 2, 1);
        out(&mut d, base + 3, 1);
        out(&mut d, base + 7, 0x30);
        let mut io = pio(false);
        io.io_port = base;
        assert_eq!(d.data_string_write_from(&io, &[0x5a; 512]), Some(512));
        assert_eq!(d.pending_irq(), Some(15));
        d.ack_irq(15);
        out(&mut d, base + 6, 0xa0);
        assert_eq!(read_register(&mut d, base + 4), 0x14);
        d.close();
        for path in &paths[..2] {
            assert_eq!(std::fs::read(path).unwrap(), vec![0; 4096]);
        }
        let mut d = start();
        out(&mut d, base + 6, 0xf0);
        out(&mut d, base + 2, 1);
        out(&mut d, base + 3, 1);
        out(&mut d, base + 7, 0x20);
        let mut bytes = [0; 512];
        io.is_read = 1;
        assert_eq!(d.data_string_read_into(&io, &mut bytes), Some(512));
        assert_eq!(bytes, [0x5a; 512]);
        d.close();
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn image_lock_is_released_after_close_or_failed_start() {
        use anyos_std::fs;
        use std::{env, fs::File, process};

        let path = env::temp_dir().join(format!("avm-lock-{}.img", process::id()));
        let name = path.to_str().unwrap();
        File::create_new(&path).unwrap().set_len(4096).unwrap();
        let start = || IdeController::open_drives(name, "", "", "");
        let mut primary = start().unwrap();
        assert!(start().is_err());
        assert_eq!(
            fs::open(name, fs::O_WRITE | fs::O_EXLOCK | fs::O_TRUNC),
            u32::MAX
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 4096);
        primary.close();
        // A failed secondary open must also release the first image.
        assert!(IdeController::open_drives(name, "/dev/invalid", "", "").is_err());
        let mut restarted = start().unwrap();
        restarted.close();
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn writable_data_slots_exclude_other_machines_and_release_on_open_failure() {
        use std::{env, fs::File, process};

        let paths = [0, 1, 2, 3].map(|i| {
            let path = env::temp_dir().join(format!("avm-writer-{i}-{}.img", process::id()));
            File::create_new(&path).unwrap().set_len(4096).unwrap();
            path.to_str().unwrap().to_string()
        });
        let [system, first, second, other] = &paths;
        let mut running = IdeController::open_drives(system, first, second, "").unwrap();
        for held in [first, second] {
            assert!(IdeController::open_drives(other, held, "", "").is_err());
            assert!(IdeController::open_drives(other, "", held, "").is_err());
            // The rejected startup must not keep the other system disk locked.
            IdeController::open_drives(other, "", "", "")
                .unwrap()
                .close();
        }
        running.close();
        IdeController::open_drives(other, second, first, "")
            .unwrap()
            .close();
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sparse_disk_reopens_after_real_io_above_four_gib() {
        use std::fs::File;
        use std::io::Write;
        use std::os::unix::fs::FileExt;
        use std::{env, process};

        // Model 4 GiB of already allocated extents using a host sparse hole.
        // The next physical write and the last guest LBA are both above 4 GiB.
        const SIZE: u64 = 64 << 30;
        const PREFIX: u64 = 512 + (SIZE >> 20) * 4;
        let path = env::temp_dir().join(format!("avm-large-{}.AVMDISK", process::id()));
        let mut file = File::create_new(&path).unwrap();
        let mut metadata = vec![0; PREFIX as usize];
        metadata[..8].copy_from_slice(b"AVMDISK1");
        metadata[8..16].copy_from_slice(&SIZE.to_le_bytes());
        for id in 1..=4096u32 {
            let slot = 512 + (id as usize - 1) * 4;
            metadata[slot..slot + 4].copy_from_slice(&id.to_le_bytes());
        }
        file.write_all(&metadata).unwrap();
        file.set_len(PREFIX + (4 << 30)).unwrap();
        drop(file);
        let start = || IdeController::open_drives(path.to_str().unwrap(), "", "", "").unwrap();
        let mut d = start();
        let sectors = (SIZE / SECTOR_SIZE as u64) as u32;
        assert_eq!(d.sector_count(), sectors);
        d.set_position(sectors - 1, 1);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0x30);
        d.write_data_bytes(&[0xa6; SECTOR_SIZE]);
        assert_eq!(status(&mut d), STATUS_DRDY);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xe7);
        d.run_dma(&mut []);
        assert_eq!(status(&mut d), STATUS_DRDY);
        d.close();

        let mut boot = start();
        boot.set_position(sectors - 1, 1);
        out(&mut boot, PRIMARY_STATUS_COMMAND, 0x20);
        assert_eq!(status(&mut boot), STATUS_DRDY | STATUS_DRQ);
        let mut buf = [0; SECTOR_SIZE];
        boot.data_string_read_into(&pio(true), &mut buf);
        assert_eq!(buf, [0xa6; SECTOR_SIZE]);
        boot.close();
        let file = File::open(&path).unwrap();
        file.read_exact_at(&mut buf, PREFIX + (4097 << 20) - 512)
            .unwrap();
        assert_eq!(buf, [0xa6; SECTOR_SIZE]);
        file.read_exact_at(&mut buf, PREFIX + (1 << 20) - 512)
            .unwrap();
        assert_eq!(buf, [0; SECTOR_SIZE]);
        let renamed = path.with_extension("img");
        std::fs::hard_link(&path, &renamed).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut d = IdeController::open_drives(renamed.to_str().unwrap(), "", "", "").unwrap();
        assert_eq!(d.sector_count(), sectors);
        d.close();
        std::fs::remove_file(renamed).unwrap();
    }

    #[test]
    fn multiple_blocks_survive_split_rep_io_and_short_tail() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; 20 * SECTOR_SIZE]);
        assert_eq!(identify_word(&mut d, 47), 0x8010);
        assert_eq!(identify_word(&mut d, 59), 0x0110);
        // A 16-sector DRQ block spans two of AVM's 4 KiB string-I/O exits.
        // The last block has only three sectors.
        let data = [(4096, 0x11), (4096, 0x22), (3 * SECTOR_SIZE, 0x33)];
        for (command, read) in [(0xc5, false), (0xc4, true)] {
            out(&mut d, PRIMARY_LBA_LOW, 1);
            out(&mut d, PRIMARY_SECTOR_COUNT, 19);
            out(&mut d, PRIMARY_STATUS_COMMAND, command);
            assert_eq!(d.pending_irq(), read.then_some(14));
            assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
            for (i, (size, byte)) in data.into_iter().enumerate() {
                if read {
                    let mut buf = alloc::vec![0; size];
                    assert_eq!(d.data_string_read_into(&pio(true), &mut buf), Some(size));
                    assert!(buf.iter().all(|b| *b == byte));
                } else {
                    let buf = alloc::vec![byte; size];
                    assert_eq!(d.data_string_write_from(&pio(false), &buf), Some(size));
                }
                match i {
                    0 => assert_eq!(d.pending_irq(), None),
                    1 => {
                        assert_eq!(d.pending_irq(), Some(14));
                        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
                        assert_eq!((d.sector_count, d.lba_low), (3, 17));
                    }
                    _ => {
                        assert_eq!(d.pending_irq(), (!read).then_some(14));
                        assert_eq!(status(&mut d), STATUS_DRDY);
                        assert_eq!((d.sector_count, d.lba_low), (0, 20));
                    }
                }
            }
        }
    }

    #[test]
    fn multiple_mode_reduces_interrupts_and_respects_nien() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; 256 * SECTOR_SIZE]);
        let mut data = [0; SECTOR_SIZE];
        for (command, read, expected) in [
            (0x30, false, 256),
            (0x20, true, 256),
            (0xc5, false, 16),
            (0xc4, true, 16),
        ] {
            out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 2);
            out(&mut d, PRIMARY_LBA_LOW, 0);
            out(&mut d, super::PRIMARY_LBA_MID, 0);
            out(&mut d, PRIMARY_SECTOR_COUNT, 0);
            out(&mut d, PRIMARY_STATUS_COMMAND, command);
            assert_eq!(d.pending_irq(), None);
            assert_eq!(
                read_register(&mut d, PRIMARY_ALT_STATUS_CONTROL),
                STATUS_DRDY | STATUS_DRQ
            );
            out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 0);
            let mut irqs = 0;
            for _ in 0..256 {
                if read {
                    if d.pending_irq().is_some() {
                        irqs += 1;
                        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
                    }
                    d.data_string_read_into(&pio(true), &mut data);
                } else {
                    d.data_string_write_from(&pio(false), &data);
                    if d.pending_irq().is_some() {
                        irqs += 1;
                        status(&mut d);
                    }
                }
            }
            assert_eq!(
                (irqs, d.pending_irq(), d.status),
                (expected, None, STATUS_DRDY)
            );
        }
    }

    #[test]
    fn set_multiple_mode_is_per_device_and_zero_count_transfers_256_sectors() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; 256 * SECTOR_SIZE]);
        d.slave_storage = IdeStorage::Memory(alloc::vec![0; SECTOR_SIZE]);
        out(&mut d, PRIMARY_SECTOR_COUNT, 4);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xc6);
        assert_eq!(status(&mut d), STATUS_DRDY);
        assert_eq!(identify_word(&mut d, 59), 0x0104);
        out(&mut d, PRIMARY_DRIVE_HEAD, 0xf0);
        assert_eq!(identify_word(&mut d, 59), 0x0110);
        for count in [0, 3, 32] {
            out(&mut d, PRIMARY_SECTOR_COUNT, count);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xc6);
            assert_eq!(
                status(&mut d),
                if count == 0 {
                    STATUS_DRDY
                } else {
                    STATUS_DRDY | STATUS_ERR
                }
            );
            assert_eq!(identify_word(&mut d, 59), 0x0100);
            out(&mut d, PRIMARY_SECTOR_COUNT, 1);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xc4);
            assert_eq!((status(&mut d), d.error), (STATUS_DRDY | STATUS_ERR, 4));
        }
        out(&mut d, PRIMARY_DRIVE_HEAD, 0xe0);
        out(&mut d, PRIMARY_SECTOR_COUNT, 0);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xc4);
        for block in 0..64 {
            assert_eq!(d.pending_irq(), Some(14));
            assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
            assert_eq!(d.selected_lba(), block * 4);
            d.data_string_read_into(&pio(true), &mut [0; 4 * SECTOR_SIZE]);
        }
        assert_eq!((status(&mut d), d.pending_irq()), (STATUS_DRDY, None));
        assert_eq!((d.sector_count, d.selected_lba()), (0, 256));
    }

    #[test]
    fn reset_keeps_committed_sectors_and_discards_partial_data() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; 2 * SECTOR_SIZE]);
        out(&mut d, PRIMARY_SECTOR_COUNT, 2);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0x30);
        d.write_data_bytes(&[0x11; SECTOR_SIZE]);
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
        d.write_data_bytes(&[0x22; SECTOR_SIZE / 2]);
        out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 4);
        out(&mut d, PRIMARY_ALT_STATUS_CONTROL, 0);
        assert_eq!((status(&mut d), d.pending_irq()), (STATUS_DRDY, None));
        let IdeStorage::Memory(bytes) = &d.storage else {
            unreachable!()
        };
        assert_eq!(&bytes[..SECTOR_SIZE], &[0x11; SECTOR_SIZE]);
        assert_eq!(&bytes[SECTOR_SIZE..], &[0; SECTOR_SIZE]);
    }

    #[test]
    fn task_file_reports_address_errors_and_read_only_media_before_drq() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; 2 * SECTOR_SIZE]);
        out(&mut d, PRIMARY_LBA_LOW, 1);
        out(&mut d, PRIMARY_SECTOR_COUNT, 2);
        for command in [0x20, 0x30, 0xc4, 0xc5] {
            out(&mut d, PRIMARY_STATUS_COMMAND, command);
            assert_eq!((status(&mut d), d.error), (STATUS_DRDY | STATUS_ERR, 0x10));
        }
        d.storage = IdeStorage::File {
            fd: 1,
            sectors: 4,
            writable: false,
            sparse: None,
        };
        out(&mut d, PRIMARY_STATUS_COMMAND, 0x30);
        assert_eq!(d.pending_irq(), Some(14));
        assert_eq!((status(&mut d), d.error), (STATUS_DRDY | STATUS_ERR, 4));
        assert_eq!((d.sector_count, d.lba_low), (2, 1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn backing_errors_preserve_unwritten_lba_and_fail_flush() {
        // Use an invalid descriptor to force the host backing's error path.
        let mut d = IdeController::disabled();
        d.storage = IdeStorage::File {
            fd: u32::MAX,
            sectors: 4,
            writable: true,
            sparse: None,
        };
        out(&mut d, PRIMARY_LBA_LOW, 1);
        out(&mut d, PRIMARY_SECTOR_COUNT, 2);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0x30);
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_DRQ);
        d.write_data_bytes(&[1; SECTOR_SIZE]);
        assert_eq!(d.pending_irq(), Some(14));
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_ERR);
        assert_eq!((d.sector_count, d.lba_low), (2, 1));
        out(&mut d, PRIMARY_STATUS_COMMAND, 0x20);
        assert_eq!((status(&mut d), d.error), (STATUS_DRDY | STATUS_ERR, 0x40));
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xe7);
        d.run_dma(&mut []);
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_ERR);
        out(&mut d, PRIMARY_ERROR_FEATURES, 0x82);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xef);
        assert_eq!(status(&mut d), STATUS_DRDY | STATUS_ERR);
        assert_ne!(identify_word(&mut d, 85) & (1 << 5), 0);
    }

    #[test]
    fn write_cache_can_be_flushed_disabled_and_enabled() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; SECTOR_SIZE]);
        assert_ne!(identify_word(&mut d, 82) & (1 << 5), 0);
        assert_ne!(identify_word(&mut d, 85) & (1 << 5), 0);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xe7);
        assert_eq!(status(&mut d), STATUS_DRDY);
        for feature in [0x82, 0x02] {
            out(&mut d, PRIMARY_ERROR_FEATURES, feature);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xef);
            assert_eq!(status(&mut d), STATUS_DRDY);
            assert_eq!(identify_word(&mut d, 85) & (1 << 5) != 0, feature == 0x02);
        }
    }

    #[test]
    fn one_way_of_dma_is_active_at_a_time() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; SECTOR_SIZE]);
        for (mode, words) in [(0x22, [0x407, 7]), (0x42, [7, 0x407]), (0x08, [7, 7])] {
            out(&mut d, PRIMARY_ERROR_FEATURES, 3);
            out(&mut d, PRIMARY_SECTOR_COUNT, mode);
            out(&mut d, PRIMARY_STATUS_COMMAND, 0xef);
            assert_eq!([63, 88].map(|word| identify_word(&mut d, word)), words);
        }
        out(&mut d, PRIMARY_SECTOR_COUNT, 0x43);
        out(&mut d, PRIMARY_STATUS_COMMAND, 0xef);
        assert_ne!(status(&mut d) & STATUS_ERR, 0);
    }

    #[test]
    fn firmware_finds_a_disk_by_its_diagnosis() {
        let mut d = IdeController::with_memory_disk(alloc::vec![0; SECTOR_SIZE]);
        for (head, found) in [(0xe0, [1, 1, 0, 0]), (0xf0, [0; 4])] {
            out(&mut d, PRIMARY_DRIVE_HEAD, head);
            for port in [PRIMARY_SECTOR_COUNT, PRIMARY_LBA_LOW, PRIMARY_LBA_MID, PRIMARY_LBA_HIGH] {
                out(&mut d, port, 0x77);
            }
            out(&mut d, PRIMARY_STATUS_COMMAND, 0x90);
            out(&mut d, PRIMARY_DRIVE_HEAD, head);
            let signature = [PRIMARY_SECTOR_COUNT, PRIMARY_LBA_LOW, PRIMARY_LBA_MID, PRIMARY_LBA_HIGH]
                .map(|port| read_register(&mut d, port));
            assert_eq!(signature, found);
        }
    }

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
