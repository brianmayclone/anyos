//! AVMDISK1. A 512-byte header is followed by a sector-aligned array of
//! one-based little-endian extent numbers. Absent extents read as zeros.
//! The table is materialized on first write. Data is flushed before the
//! mapping becomes visible, so a failed allocation never aliases block zero.
use alloc::{vec, vec::Vec};
const EXTENT: usize = 1024 * 1024;
const MAX_SIZE: usize = 128 * 1024 * 1024 * 1024;
pub(super) const MAGIC: &[u8; 8] = b"AVMDISK1";
const HEADER: usize = 512;
const ENTRIES_PER_SECTOR: usize = 512 / 4;

pub(super) trait Backing {
    fn read_at(&mut self, offset: usize, out: &mut [u8]) -> bool;
    fn write_at(&mut self, offset: usize, data: &[u8]) -> bool;
    fn flush(&mut self) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sparse {
    pub(super) size: usize,
    table: Vec<u32>,
    initialized: bool,
    allocated: usize,
    data_start: usize,
    // Kept zero between extent allocations. Allocate lazily on the first
    // nonzero write so opening an existing image needs only its index.
    scratch: Vec<u8>,
    failed_extent: Option<usize>,
}

impl Sparse {
    pub(super) fn open(file: &mut impl Backing, bytes: usize) -> Option<Self> {
        let mut header = [0; HEADER];
        if bytes < HEADER
            || !file.read_at(0, &mut header)
            || &header[..8] != MAGIC
            || header[16..].iter().any(|b| *b != 0)
        {
            return None;
        }
        let size = usize::try_from(u64::from_le_bytes(header[8..16].try_into().ok()?)).ok()?;
        if size == 0 || size % 512 != 0 || size > MAX_SIZE {
            return None;
        }
        let count = size.div_ceil(EXTENT);
        let data_start = HEADER + (count * 4).next_multiple_of(512);
        let mut disk = Self {
            size,
            table: vec![0; count],
            initialized: bytes > HEADER,
            allocated: 0,
            data_start,
            scratch: Vec::new(),
            failed_extent: None,
        };
        if !disk.initialized {
            return Some(disk);
        }
        let len = bytes.checked_sub(data_start)?;
        if len % EXTENT != 0 || len / EXTENT > count {
            return None;
        }
        disk.allocated = len / EXTENT;
        let mut raw = vec![0; count * 4];
        if !file.read_at(HEADER, &mut raw) {
            return None;
        }
        let mut used = vec![false; disk.allocated];
        for (slot, entry) in disk.table.iter_mut().zip(raw.chunks_exact(4)) {
            *slot = u32::from_le_bytes(entry.try_into().ok()?);
            if *slot != 0 {
                let seen = used.get_mut(*slot as usize - 1)?;
                if *seen {
                    return None;
                }
                *seen = true;
            }
        }
        // Never reuse an orphan without an explicit repair operation.
        if used.iter().any(|b| !*b) {
            return None;
        }
        Some(disk)
    }
    fn offset(&self, id: u32) -> usize {
        self.data_start + (id as usize - 1) * EXTENT
    }

    pub(super) fn flush(&self, file: &mut impl Backing) -> bool {
        // Still drain previous writes, but a successful sync cannot repair
        // a failed extent publication.
        file.flush() && self.failed_extent.is_none()
    }

    fn allocate(&mut self, file: &mut impl Backing, i: usize, start: usize, src: &[u8]) -> bool {
        // A fresh 1 MiB allocation goes through mmap on anyOS. Reuse the
        // same page range instead of mapping and unmapping it for each MiB.
        if self.scratch.is_empty() {
            if self.scratch.try_reserve_exact(EXTENT).is_err() {
                return false;
            }
            self.scratch.resize(EXTENT, 0);
        }
        if !self.initialized {
            if !file.write_at(HEADER, &self.scratch[..self.data_start - HEADER]) {
                return false;
            }
            self.initialized = true;
        }
        let id = self.allocated as u32 + 1;
        self.scratch[start..start + src.len()].copy_from_slice(src);
        let written = file.write_at(self.offset(id), &self.scratch);
        self.scratch[start..start + src.len()].fill(0);
        if !written || !file.flush() {
            return false;
        }

        // Publish the containing sector from the exclusively locked table.
        // A four-byte write would read and rewrite an entire exFAT cluster.
        let first = i / ENTRIES_PER_SECTOR * ENTRIES_PER_SECTOR;
        let mut sector = [0; 512];
        for (dst, entry) in sector.chunks_exact_mut(4).zip(&self.table[first..]) {
            dst.copy_from_slice(&entry.to_le_bytes());
        }
        let slot = (i - first) * 4;
        sector[slot..slot + 4].copy_from_slice(&id.to_le_bytes());
        if !file.write_at(HEADER + first * 4, &sector) || !file.flush() {
            return false;
        }
        self.table[i] = id;
        self.allocated += 1;
        true
    }
    pub(super) fn write(
        &mut self,
        file: &mut impl Backing,
        mut pos: usize,
        mut data: &[u8],
    ) -> bool {
        if self.failed_extent.is_some()
            || pos
                .checked_add(data.len())
                .is_none_or(|end| end > self.size)
        {
            return false;
        }
        while !data.is_empty() {
            let i = pos / EXTENT;
            let start = pos % EXTENT;
            let n = data.len().min(EXTENT - start);
            let id = self.table[i];
            let ok = if id == 0 {
                data[..n].iter().all(|b| *b == 0) || self.allocate(file, i, start, &data[..n])
            } else {
                file.write_at(self.offset(id) + start, &data[..n])
            };
            if !ok {
                self.failed_extent = Some(i);
                return false;
            }
            pos += n;
            data = &data[n..];
        }
        true
    }
    pub(super) fn read(&self, file: &mut impl Backing, mut pos: usize, mut out: &mut [u8]) -> bool {
        if pos.checked_add(out.len()).is_none_or(|end| end > self.size) {
            return false;
        }
        while !out.is_empty() {
            // A failed metadata barrier leaves this one mapping uncertain.
            // Returning a fabricated hole could hide data already on disk.
            if self.failed_extent == Some(pos / EXTENT) {
                return false;
            }
            let start = pos % EXTENT;
            let n = out.len().min(EXTENT - start);
            let id = self.table[pos / EXTENT];
            if id == 0 {
                out[..n].fill(0);
            } else if !file.read_at(self.offset(id) + start, &mut out[..n]) {
                return false;
            }
            pos += n;
            out = &mut out[n..];
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Image {
        data: Vec<u8>,
        operations: Vec<(usize, usize)>,
        fail_flush: Option<usize>,
        flush_count: usize,
    }
    impl Backing for Image {
        fn read_at(&mut self, o: usize, v: &mut [u8]) -> bool {
            let Some(src) = self.data.get(o..o + v.len()) else {
                return false;
            };
            v.copy_from_slice(src);
            true
        }
        fn write_at(&mut self, o: usize, v: &[u8]) -> bool {
            self.operations.push((o, v.len()));
            self.data.resize(self.data.len().max(o + v.len()), 0);
            self.data[o..o + v.len()].copy_from_slice(v);
            true
        }
        fn flush(&mut self) -> bool {
            self.operations.push((0, 0));
            self.flush_count += 1;
            self.fail_flush != Some(self.flush_count)
        }
    }
    fn image() -> Image {
        let mut data = vec![0; HEADER];
        data[..8].copy_from_slice(b"AVMDISK1");
        data[8..16].copy_from_slice(&(64u64 << 30).to_le_bytes());
        Image {
            data,
            ..Default::default()
        }
    }
    #[test]
    fn publishes_one_sector_and_flushes_data_first() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        assert!(disk.write(&mut file, 0, &[0; 512]));
        assert!(file.operations.is_empty());
        assert!(disk.write(&mut file, 127 * EXTENT, &[0xaa; 512]));
        let scratch = disk.scratch.as_ptr();
        assert!(disk.write(&mut file, 126 * EXTENT + 512, &[0xbb; 512]));
        assert!(disk.write(&mut file, 128 * EXTENT + 512, &[0xcc; 512]));
        assert_eq!(disk.scratch.as_ptr(), scratch);
        assert_eq!(file.operations[0], (HEADER, disk.data_start - HEADER));
        for (i, metadata) in [512, 512, 1024].into_iter().enumerate() {
            let start = 1 + 4 * i;
            assert_eq!(
                &file.operations[start..start + 4],
                &[
                    (disk.data_start + i * EXTENT, EXTENT),
                    (0, 0),
                    (metadata, 512),
                    (0, 0)
                ]
            );
        }
        let len = file.data.len();
        let disk = Sparse::open(&mut file, len).unwrap();
        let mut data = [0; 1024];
        for (i, first, second) in [(126, 0, 0xbb), (127, 0xaa, 0), (128, 0, 0xcc)] {
            assert!(disk.read(&mut file, i * EXTENT, &mut data));
            assert_eq!(data[..512], [first; 512]);
            assert_eq!(data[512..], [second; 512]);
        }
    }
    #[test]
    fn persistent_64gib_cross_extent() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, 512).unwrap();
        let pos = (32usize << 30) - 512;
        let mut data = [42; 1024];
        assert!(disk.read(&mut file, pos, &mut data));
        assert_eq!(data, [0; 1024]);
        assert!(disk.write(&mut file, pos, &[42; 1024]));
        assert!(disk.write(&mut file, pos + 512, &[17; 512]));
        let bytes = file.data.len();
        assert!(bytes < 3 * EXTENT);
        let disk = Sparse::open(&mut file, bytes).unwrap();
        assert!(disk.read(&mut file, pos, &mut data));
        assert_eq!(&data[0..512], &[42; 512]);
        assert_eq!(&data[512..], &[17; 512]);
        assert!(!disk.read(&mut file, disk.size - 512, &mut data));
        file.data[512..516].copy_from_slice(&1u32.to_le_bytes());
        assert!(Sparse::open(&mut file, bytes).is_none());
    }
    #[test]
    fn failed_metadata_flush_stops_further_publications() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        file.fail_flush = Some(2);
        assert!(!disk.write(&mut file, 0, &[1; 512]));
        assert_eq!(disk.allocated, 0);
        assert_eq!(disk.table[0], 0);
        assert!(!disk.flush(&mut file));
        let mut buf = [1; 512];
        assert!(!disk.read(&mut file, 0, &mut buf));
        assert!(disk.read(&mut file, EXTENT, &mut buf));
        assert_eq!(buf, [0; 512]);
        let before = file.operations.len();
        assert!(!disk.write(&mut file, EXTENT, &[2; 512]));
        assert_eq!(before, file.operations.len());
    }

    #[test]
    fn failed_flush_does_not_publish() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, 512).unwrap();
        file.fail_flush = Some(1);
        assert!(!disk.write(&mut file, 0, &[1; 512]));
        assert_eq!(&file.data[512..516], &[0; 4]);
        file.fail_flush = None;
        assert!(!disk.flush(&mut file));
        assert!(!disk.write(&mut file, 512, &[1; 512]));
    }
}
