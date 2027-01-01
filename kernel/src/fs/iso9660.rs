//! ISO 9660 filesystem driver (read-only).
//!
//! Supports reading files and directories from CD-ROM/DVD-ROM media.
//! ISO 9660 uses 2048-byte logical blocks. The Primary Volume Descriptor
//! is at LBA 16 and contains the root directory record.

#[cfg(target_arch = "x86_64")]
use crate::drivers::storage::optical::Drive;
use crate::fs::file::{DirEntry, FileType};
use crate::fs::vfs::FsError;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// ISO 9660 logical block size.
const ISO_BLOCK_SIZE: usize = 2048;
/// Keep large file reads chunky so IDE ATAPI does not pay PACKET setup cost
/// for every 64 KiB of data when booting from CD-ROM.
const ISO_READ_BATCH_BLOCKS: usize = 256; // 512 KiB

/// Primary Volume Descriptor type.
const VD_TYPE_PRIMARY: u8 = 1;
/// Volume Descriptor Set Terminator.
const VD_TYPE_TERMINATOR: u8 = 255;
/// Standard identifier for ISO 9660 Volume Descriptors.
const ISO_STANDARD_ID: &[u8; 5] = b"CD001";

/// Largest directory that is read, enough for over 100,000 entries
const MAX_DIRECTORY: u32 = 8 << 20;

/// Where the blocks come from
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A disk with 512-byte sectors, by its block device
    Disk(u8),
    #[cfg(target_arch = "x86_64")]
    Disc(Drive),
}

/// Parsed ISO 9660 filesystem state.
pub struct Iso9660Fs {
    /// Stable block device ID for a raw ISO on disk, or None for optical media.
    source: Source,
    /// Root directory extent (LBA).
    root_lba: u32,
    /// Root directory extent size in bytes.
    root_size: u32,
    /// Volume identifier string.
    pub volume_id: String,
    /// Total number of logical blocks.
    pub total_blocks: u32,
}

/// A parsed directory record.
struct DirRecord {
    lba: u32,
    data_length: u32,
    flags: u8,
    name: String,
}

impl Iso9660Fs {
    /// Mount the disc of the first optical drive that has one with files.
    pub fn new() -> Result<Self, FsError> {
        #[cfg(target_arch = "x86_64")]
        for drive in crate::drivers::storage::optical::drives() {
            if let Ok(fs) = Self::on_disc(drive) {
                return Ok(fs);
            }
        }
        Err(FsError::NotFound)
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn on_disc(drive: Drive) -> Result<Self, FsError> {
        Self::new_on(Source::Disc(drive))
    }

    /// Mount an ISO stored directly on a 512-byte-sector disk.
    pub fn new_on_disk(device_id: u8) -> Result<Self, FsError> {
        Self::new_on(Source::Disk(device_id))
    }

    /// Whether this mount is backed by a raw disk, rather than an optical drive.
    pub(crate) fn is_raw_disk(&self) -> bool {
        matches!(self.source, Source::Disk(_))
    }

    /// The optical drive that holds this disc.
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn drive(&self) -> Option<Drive> {
        match self.source {
            Source::Disc(drive) => Some(drive),
            Source::Disk(_) => None,
        }
    }

    fn new_on(source: Source) -> Result<Self, FsError> {
        let mut buf = vec![0u8; ISO_BLOCK_SIZE];

        for lba in 16u32..32 {
            if !read_iso_blocks(source, lba, 1, &mut buf) {
                return Err(FsError::IoError);
            }

            let vd_type = buf[0];
            if &buf[1..6] != ISO_STANDARD_ID {
                return Err(FsError::IoError);
            }

            if vd_type == VD_TYPE_TERMINATOR {
                break;
            }

            if vd_type == VD_TYPE_PRIMARY {
                return Self::parse_pvd(&buf, source);
            }
        }

        Err(FsError::NotFound)
    }

    fn parse_pvd(pvd: &[u8], source: Source) -> Result<Self, FsError> {
        let total_blocks = u32::from_le_bytes([pvd[80], pvd[81], pvd[82], pvd[83]]);

        let block_size = u16::from_le_bytes([pvd[128], pvd[129]]);
        if block_size != ISO_BLOCK_SIZE as u16 {
            crate::serial_verbose_println!("  ISO9660: unexpected block size {}", block_size);
            return Err(FsError::IoError);
        }

        // Root directory record at offset 156 (34 bytes)
        let rr = &pvd[156..190];
        let root_lba = u32::from_le_bytes([rr[2], rr[3], rr[4], rr[5]]);
        let root_size = u32::from_le_bytes([rr[10], rr[11], rr[12], rr[13]]);

        // Volume identifier (32 bytes at offset 40, space-padded ASCII)
        let vol_id = core::str::from_utf8(&pvd[40..72]).unwrap_or("").trim();

        crate::serial_verbose_println!(
            "[OK] ISO 9660: '{}', {} blocks, root at LBA {}",
            vol_id,
            total_blocks,
            root_lba
        );

        Ok(Iso9660Fs {
            source,
            root_lba,
            root_size,
            volume_id: String::from(vol_id),
            total_blocks,
        })
    }

    /// Read all directory records from a directory extent.
    fn read_directory(&self, extent_lba: u32, extent_size: u32) -> Result<Vec<DirRecord>, FsError> {
        // The size comes from the disc. A damaged one must not take the memory.
        if extent_size > MAX_DIRECTORY {
            return Err(FsError::IoError);
        }
        let blocks_needed = (extent_size as usize + ISO_BLOCK_SIZE - 1) / ISO_BLOCK_SIZE;
        let mut data = vec![0u8; blocks_needed * ISO_BLOCK_SIZE];

        if !read_iso_blocks(self.source, extent_lba, blocks_needed as u32, &mut data) {
            return Err(FsError::IoError);
        }

        let mut records = Vec::new();
        let mut offset = 0usize;

        while offset < extent_size as usize {
            if offset >= data.len() {
                break;
            }
            let record_len = data[offset] as usize;
            if record_len == 0 {
                // Skip to next block boundary
                let next_block = ((offset / ISO_BLOCK_SIZE) + 1) * ISO_BLOCK_SIZE;
                if next_block >= extent_size as usize {
                    break;
                }
                offset = next_block;
                continue;
            }

            if offset + record_len > data.len() || record_len < 33 {
                break;
            }

            let record = &data[offset..offset + record_len];
            let lba = u32::from_le_bytes([record[2], record[3], record[4], record[5]]);
            let data_length = u32::from_le_bytes([record[10], record[11], record[12], record[13]]);
            let flags = record[25];
            let name_len = record[32] as usize;

            if name_len > 0 && 33 + name_len <= record_len {
                let name_bytes = &record[33..33 + name_len];

                // Skip "." (0x00) and ".." (0x01) entries
                if name_len == 1 && (name_bytes[0] == 0 || name_bytes[0] == 1) {
                    offset += record_len;
                    continue;
                }

                let name = iso_name_to_string(name_bytes);

                records.push(DirRecord {
                    lba,
                    data_length,
                    flags,
                    name,
                });
            }

            offset += record_len;
        }

        Ok(records)
    }

    /// Resolve a full path to (LBA, size, is_directory).
    fn resolve_path(&self, path: &str) -> Result<(u32, u32, bool), FsError> {
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            return Ok((self.root_lba, self.root_size, true));
        }

        let mut cur_lba = self.root_lba;
        let mut cur_size = self.root_size;
        let mut is_dir = true;

        for component in path.split('/') {
            if component.is_empty() {
                continue;
            }
            if !is_dir {
                return Err(FsError::NotADirectory);
            }

            let records = self.read_directory(cur_lba, cur_size)?;
            let name_upper = component.to_uppercase();

            let mut found = false;
            for record in records {
                if record.name.to_uppercase() == name_upper {
                    cur_lba = record.lba;
                    cur_size = record.data_length;
                    is_dir = record.flags & 0x02 != 0;
                    found = true;
                    break;
                }
            }

            if !found {
                return Err(FsError::NotFound);
            }
        }

        Ok((cur_lba, cur_size, is_dir))
    }

    /// Look up a path and return (inode=LBA, file_type, size).
    pub fn lookup(&self, path: &str) -> Result<(u32, FileType, u32), FsError> {
        let (lba, size, is_dir) = self.resolve_path(path)?;
        let file_type = if is_dir {
            FileType::Directory
        } else {
            FileType::Regular
        };
        Ok((lba, file_type, size))
    }

    /// Read bytes from a file at a given offset. inode = extent LBA.
    pub fn read_file(
        &self,
        extent_lba: u32,
        offset: u32,
        buf: &mut [u8],
        file_size: u32,
    ) -> Result<usize, FsError> {
        if offset >= file_size {
            return Ok(0);
        }

        if extent_lba.checked_add(file_size.div_ceil(ISO_BLOCK_SIZE as u32)).is_none() {
            return Err(FsError::IoError);
        }

        let remaining = (file_size - offset) as usize;
        let to_read = buf.len().min(remaining);
        if to_read == 0 {
            return Ok(0);
        }

        let block_start = offset as usize / ISO_BLOCK_SIZE;
        let offset_in_block = offset as usize % ISO_BLOCK_SIZE;

        let mut bytes_read = 0usize;
        let mut cur_block = block_start;

        // Handle first partial block (if offset is not block-aligned)
        if offset_in_block != 0 {
            let mut block_buf = [0u8; ISO_BLOCK_SIZE];
            if !read_iso_blocks(self.source, extent_lba + cur_block as u32, 1, &mut block_buf) {
                return Err(FsError::IoError);
            }
            let available = ISO_BLOCK_SIZE - offset_in_block;
            let to_copy = available.min(to_read);
            buf[..to_copy].copy_from_slice(&block_buf[offset_in_block..offset_in_block + to_copy]);
            bytes_read += to_copy;
            cur_block += 1;
        }

        // Read remaining full blocks directly into destination buffer in large
        // batches so ATAPI can stream multiple DRQ phases per READ(10).
        while bytes_read + ISO_BLOCK_SIZE <= to_read {
            let blocks_left = (to_read - bytes_read) / ISO_BLOCK_SIZE;
            let batch = blocks_left.min(ISO_READ_BATCH_BLOCKS);
            let batch_bytes = batch * ISO_BLOCK_SIZE;
            if !read_iso_blocks(
                self.source,
                extent_lba + cur_block as u32,
                batch as u32,
                &mut buf[bytes_read..bytes_read + batch_bytes],
            ) {
                if bytes_read > 0 {
                    return Ok(bytes_read);
                }
                return Err(FsError::IoError);
            }
            bytes_read += batch_bytes;
            cur_block += batch;
        }

        // Handle last partial block
        if bytes_read < to_read {
            let mut block_buf = [0u8; ISO_BLOCK_SIZE];
            if !read_iso_blocks(self.source, extent_lba + cur_block as u32, 1, &mut block_buf) {
                if bytes_read > 0 {
                    return Ok(bytes_read);
                }
                return Err(FsError::IoError);
            }
            let remainder = to_read - bytes_read;
            buf[bytes_read..bytes_read + remainder].copy_from_slice(&block_buf[..remainder]);
            bytes_read += remainder;
        }

        Ok(bytes_read)
    }

    /// Read all directory entries at a given path.
    pub fn read_dir(&self, extent_lba: u32, extent_size: u32) -> Result<Vec<DirEntry>, FsError> {
        let records = self.read_directory(extent_lba, extent_size)?;
        Ok(records
            .into_iter()
            .map(|r| DirEntry {
                atime: 0,
                mtime_nsec: 0,
                mtime: 0,
                dos_attrs: 0,
                name: r.name,
                file_type: if r.flags & 0x02 != 0 {
                    FileType::Directory
                } else {
                    FileType::Regular
                },
                size: r.data_length as u64,
                is_symlink: false,
                uid: 0,
                gid: 0,
                mode: 0xFFF,
            })
            .collect())
    }

    /// Read an entire file into a Vec<u8>.
    pub fn read_file_to_vec(&self, path: &str) -> Result<Vec<u8>, FsError> {
        let (lba, file_type, size) = self.lookup(path)?;
        if file_type == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if size == 0 {
            return Ok(Vec::new());
        }

        // A file cannot be larger than its disc.
        if size.div_ceil(ISO_BLOCK_SIZE as u32) > self.total_blocks {
            return Err(FsError::IoError);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size as usize).map_err(|_| FsError::NoSpace)?;
        data.resize(size as usize, 0);
        let read = self.read_file(lba, 0, &mut data, size)?;
        data.truncate(read);
        Ok(data)
    }
}

/// Convert ISO 9660 filename to a clean string.
/// Strips version number (";1") and trailing dots, converts to lowercase.
fn iso_name_to_string(bytes: &[u8]) -> String {
    let s = core::str::from_utf8(bytes).unwrap_or("");
    // Strip version number (;N)
    let name = if let Some(pos) = s.find(';') {
        &s[..pos]
    } else {
        s
    };
    // Strip trailing dot
    let name = name.trim_end_matches('.');
    // Convert to lowercase
    let mut result = String::with_capacity(name.len());
    for c in name.chars() {
        result.push(if c.is_ascii_uppercase() {
            (c as u8 + 32) as char
        } else {
            c
        });
    }
    result
}

/// Read `count` ISO blocks of 2048 bytes.
fn read_iso_blocks(source: Source, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let id = match source {
        Source::Disk(id) => id,
        #[cfg(target_arch = "x86_64")]
        Source::Disc(drive) => return drive.read(lba, count, buf),
    };
    let Some(dev) = crate::drivers::storage::blockdev::get_device(id) else {
        return false;
    };
    let (Some(start), Some(sectors)) = (lba.checked_mul(4), count.checked_mul(4)) else {
        return false;
    };
    // A detached USB transport slot may be reused, but a retired
    // block-device ID never identifies its replacement.
    dev.read_sectors(start, sectors, buf)
        && crate::drivers::storage::blockdev::get_device(id).is_some()
}
