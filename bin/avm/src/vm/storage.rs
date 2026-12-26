//! Where the drives of a guest keep their data: an image file, a disc of this
//! computer, or memory. `ide.rs` and `virtio/disk.rs` show it to the guest.
use super::sparse::{self, Backing};
#[cfg(any(test, not(target_os = "linux")))]
use crate::errors::VmError;
use alloc::vec::Vec;

pub(super) const SECTOR_SIZE: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Storage {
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

impl Storage {
    pub(super) fn writable(&self) -> bool {
        matches!(
            self,
            Self::Memory(_) | Self::File { writable: true, .. } | Self::Lent { writable: true, .. }
        )
    }

    /// Access may take long, so it belongs into the background.
    pub(super) fn slow(&self) -> bool {
        !matches!(self, Self::None | Self::Memory(_))
    }

    pub(super) fn lend(&mut self) -> Self {
        let lent = Self::Lent { sectors: self.sectors(), writable: self.writable() };
        core::mem::replace(self, lent)
    }

    pub(super) fn flush(&mut self) -> bool {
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

    pub(super) fn close(&mut self) {
        if let Self::File { fd, .. } = *self {
            if !self.flush() {
                anyos_std::println!("avm: failed to flush disk image before close");
            }
            if anyos_std::fs::close(fd) != 0 {
                anyos_std::println!("avm: failed to close disk image");
            }
        }
    }

    pub(super) fn sectors(&self) -> u32 {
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
pub(super) fn open_optical_block() -> Result<Storage, VmError> {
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
                return Ok(Storage::OpticalBlock {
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
pub(super) fn distinct(paths: &[&str]) -> Result<(), VmError> {
    for (i, path) in paths.iter().enumerate() {
        if !path.is_empty() && paths[..i].iter().any(|other| path.eq_ignore_ascii_case(other)) {
            return Err(VmError::InvalidState("a disk can only be attached once"));
        }
    }
    Ok(())
}

#[cfg(any(test, not(target_os = "linux")))]
pub(super) fn open_file_disk(path: &str, writable: bool) -> Result<Storage, VmError> {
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
        Some(Storage::File {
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

pub(super) fn read_storage(storage: &mut Storage, offset: usize, end: usize, data: &mut [u8]) -> bool {
    match storage {
        Storage::Memory(bytes) => {
            data.copy_from_slice(&bytes[offset..end]);
            true
        }
        Storage::File { fd, sparse, .. } => {
            if let Some(map) = sparse {
                map.read(&mut ImageFile(*fd), offset, data)
            } else {
                read_disk_file(*fd, offset, data)
            }
        }
        #[cfg(not(target_os = "linux"))]
        Storage::OpticalBlock { device, .. } => {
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
        Storage::None | Storage::Lent { .. } => false,
    }
}

pub(super) fn write_storage(storage: &mut Storage, offset: usize, data: &[u8]) -> bool {
    match storage {
        Storage::Memory(bytes) => {
            bytes[offset..offset + data.len()].copy_from_slice(data);
            true
        }
        Storage::File {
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

pub(super) fn read_disk_file(fd: u32, offset: usize, data: &mut [u8]) -> bool {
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
