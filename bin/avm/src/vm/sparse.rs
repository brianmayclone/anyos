//! AVMDISK1. A 512-byte header is followed by a sector-aligned array of
//! one-based little-endian extent numbers. Absent extents read as zeros.
//! The table is materialized on first write.
//!
//! New extents behave like the write cache of a disk. The newest one collects
//! its data in memory and is written in one piece. The table follows when the
//! guest asks for a flush, or after [`MAX_UNPUBLISHED`] extents, and always
//! after the data. A crash before that leaves extents that nothing refers to.
//! The guest was never told that they are safe, so they are used again.
use alloc::{vec, vec::Vec};
const EXTENT: usize = 1024 * 1024;
const MAX_SIZE: usize = 128 * 1024 * 1024 * 1024;
pub(super) const MAGIC: &[u8; 8] = b"AVMDISK1";
const HEADER: usize = 512;
const ENTRIES_PER_SECTOR: usize = 512 / 4;
/// So much new data may get lost if the guest never asks for a flush.
const MAX_UNPUBLISHED: usize = 64;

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
    /// Places in the file that no entry of the table refers to.
    free: Vec<u32>,
    /// The extent whose content is only in `scratch`.
    pending: Option<usize>,
    // Kept zero while nothing is pending. Allocated on the first nonzero
    // write so that opening an existing image needs only its index.
    scratch: Vec<u8>,
    /// Extents whose entry is not in the file yet.
    unpublished: Vec<usize>,
    /// The file refused a write. Reads continue, nothing more is written.
    failed: bool,
    /// Its content in the file is unknown since then.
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
            initialized: bytes >= data_start,
            allocated: 0,
            data_start,
            free: Vec::new(),
            pending: None,
            scratch: Vec::new(),
            unpublished: Vec::new(),
            failed: false,
            failed_extent: None,
        };
        let mut raw = vec![0; count * 4];
        if !disk.initialized {
            // A crash can end the first write within the empty table.
            let part = raw.len().min(bytes - HEADER);
            let empty = file.read_at(HEADER, &mut raw[..part]) && raw.iter().all(|b| *b == 0);
            return empty.then_some(disk);
        }
        // The end of the file may be an extent that was never completed.
        disk.allocated = (bytes - data_start) / EXTENT;
        if disk.allocated > count || !file.read_at(HEADER, &mut raw) {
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
        disk.free = (1..=disk.allocated as u32).rev().filter(|id| !used[*id as usize - 1]).collect();
        Some(disk)
    }

    fn offset(&self, id: u32) -> usize {
        self.data_start + (id as usize - 1) * EXTENT
    }

    /// Everything written so far is safe afterwards.
    pub(super) fn flush(&mut self, file: &mut impl Backing) -> bool {
        // Still drain previous writes, but a successful sync cannot repair
        // what was refused before.
        let ok = !self.failed && self.settle(file);
        if !file.flush() || !ok {
            self.failed = true;
            return false;
        }
        if self.unpublished.is_empty() {
            return true;
        }
        self.unpublished.sort_unstable();
        let mut done = None;
        for &extent in &self.unpublished {
            // A four-byte write would read and rewrite an entire exFAT cluster.
            let first = extent / ENTRIES_PER_SECTOR * ENTRIES_PER_SECTOR;
            if done == Some(first) {
                continue;
            }
            done = Some(first);
            let mut sector = [0; 512];
            for (dst, entry) in sector.chunks_exact_mut(4).zip(&self.table[first..]) {
                dst.copy_from_slice(&entry.to_le_bytes());
            }
            if !file.write_at(HEADER + first * 4, &sector) {
                self.failed = true;
                return false;
            }
        }
        if !file.flush() {
            self.failed = true;
            return false;
        }
        self.unpublished.clear();
        true
    }

    /// Writes the pending extent to its place in the file.
    fn settle(&mut self, file: &mut impl Backing) -> bool {
        let Some(extent) = self.pending else {
            return true;
        };
        if !self.initialized {
            if !file.write_at(HEADER, &vec![0; self.data_start - HEADER]) {
                self.failed = true;
                return false;
            }
            self.initialized = true;
        }
        if !file.write_at(self.offset(self.table[extent]), &self.scratch) {
            // It stays pending, so the guest can still read it.
            self.failed = true;
            return false;
        }
        self.scratch.fill(0);
        self.pending = None;
        true
    }

    fn allocate(&mut self, file: &mut impl Backing, extent: usize) -> bool {
        if !self.settle(file) || (self.unpublished.len() >= MAX_UNPUBLISHED && !self.flush(file)) {
            return false;
        }
        if self.scratch.is_empty() {
            if self.scratch.try_reserve_exact(EXTENT).is_err() {
                return false;
            }
            self.scratch.resize(EXTENT, 0);
        }
        self.table[extent] = self.free.pop().unwrap_or_else(|| {
            self.allocated += 1;
            self.allocated as u32
        });
        self.unpublished.push(extent);
        self.pending = Some(extent);
        true
    }

    pub(super) fn write(
        &mut self,
        file: &mut impl Backing,
        mut pos: usize,
        mut data: &[u8],
    ) -> bool {
        if self.failed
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
            let (part, rest) = data.split_at(n);
            if self.table[i] == 0 && part.iter().any(|b| *b != 0) && !self.allocate(file, i) {
                return false;
            }
            if self.pending == Some(i) {
                self.scratch[start..start + n].copy_from_slice(part);
            } else if self.table[i] != 0 && !file.write_at(self.offset(self.table[i]) + start, part) {
                self.failed = true;
                self.failed_extent = Some(i);
                return false;
            }
            pos += n;
            data = rest;
        }
        true
    }

    pub(super) fn read(&self, file: &mut impl Backing, mut pos: usize, mut out: &mut [u8]) -> bool {
        if pos.checked_add(out.len()).is_none_or(|end| end > self.size) {
            return false;
        }
        while !out.is_empty() {
            let i = pos / EXTENT;
            // Its old and new content may be mixed.
            if self.failed_extent == Some(i) {
                return false;
            }
            let start = pos % EXTENT;
            let n = out.len().min(EXTENT - start);
            let id = self.table[i];
            if self.pending == Some(i) {
                out[..n].copy_from_slice(&self.scratch[start..start + n]);
            } else if id == 0 {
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
    fn a_flush_writes_the_data_before_the_table() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        assert!(disk.write(&mut file, 0, &[0; 512]));
        assert!(disk.flush(&mut file));
        assert_eq!(file.operations, [(0, 0)]);
        file.operations.clear();
        for (extent, start, byte) in [(127, 0, 0xaa), (126, 512, 0xbb), (128, 512, 0xcc)] {
            assert!(disk.write(&mut file, extent * EXTENT + start, &[byte; 512]));
        }
        assert!(disk.flush(&mut file));
        let data = |n| (disk.data_start + n * EXTENT, EXTENT);
        assert_eq!(
            file.operations,
            [
                (HEADER, disk.data_start - HEADER),
                data(0),
                data(1),
                data(2),
                (0, 0),
                (512, 512),
                (1024, 512),
                (0, 0),
            ]
        );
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
    fn sequential_writes_reach_the_file_in_whole_extents() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        for i in 0..32 {
            assert!(disk.write(&mut file, i * 65536, &[i as u8 + 1; 65536]));
            let mut back = [0; 512];
            assert!(disk.read(&mut file, i * 65536 + 512, &mut back));
            assert_eq!(back, [i as u8 + 1; 512]);
        }
        assert_eq!(file.operations.len(), 2);
        assert!(disk.flush(&mut file));
        // Two extents, the empty table, one sector of it and two barriers.
        assert_eq!(file.operations.len(), 6);
    }

    #[test]
    fn a_guest_without_flushes_loses_little() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        for i in 0..=MAX_UNPUBLISHED {
            assert!(disk.write(&mut file, i * EXTENT, &[9; 512]));
        }
        let len = file.data.len();
        let disk = Sparse::open(&mut file, len).unwrap();
        let mut back = [0; 512];
        assert!(disk.read(&mut file, (MAX_UNPUBLISHED - 1) * EXTENT, &mut back));
        assert_eq!(back, [9; 512]);
    }

    #[test]
    fn an_image_opens_after_a_crash_at_any_point() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        assert!(disk.write(&mut file, 5 * EXTENT, &[5; 512]));
        assert!(disk.flush(&mut file));
        // Two more extents reach the file, their entries do not.
        assert!(disk.write(&mut file, 6 * EXTENT, &[6; EXTENT]));
        assert!(disk.write(&mut file, 7 * EXTENT, &[7; EXTENT]));
        assert!(disk.settle(&mut file));
        let full = file.data.len();
        let mut back = [1; 512];
        for lost in [0, 1, 512, EXTENT, EXTENT + 512] {
            let mut file = Image { data: file.data[..full - lost].to_vec(), ..Default::default() };
            let len = file.data.len();
            let mut disk = Sparse::open(&mut file, len).unwrap();
            assert!(disk.read(&mut file, 6 * EXTENT, &mut back));
            assert_eq!(back, [0; 512]);
            // The place is used again, without the old content around it.
            assert!(disk.write(&mut file, 9 * EXTENT, &[9; 512]));
            assert!(disk.flush(&mut file));
            assert!(file.data.len() <= full);
            let len = file.data.len();
            let disk = Sparse::open(&mut file, len).unwrap();
            for (at, byte) in [(5 * EXTENT, 5), (9 * EXTENT, 9), (9 * EXTENT + 512, 0)] {
                assert!(disk.read(&mut file, at, &mut back));
                assert_eq!(back, [byte; 512]);
            }
        }
        // The very first write ended within the table.
        let mut file = image();
        file.data.resize(HEADER + 700, 0);
        assert!(Sparse::open(&mut file, HEADER + 700).is_some());
        file.data[HEADER + 4] = 1;
        assert!(Sparse::open(&mut file, HEADER + 700).is_none());
    }

    #[test]
    fn an_entry_behind_the_end_is_refused() {
        let mut file = image();
        let mut disk = Sparse::open(&mut file, HEADER).unwrap();
        assert!(disk.write(&mut file, 0, &[5; 512]));
        assert!(disk.flush(&mut file));
        let len = file.data.len() - 1;
        file.data.truncate(len);
        assert!(Sparse::open(&mut file, len).is_none());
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
        assert!(disk.flush(&mut file));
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
    fn a_failed_flush_stops_all_writes() {
        // The barrier behind the data, then the one behind the table.
        for barrier in [1, 2] {
            let mut file = image();
            let mut disk = Sparse::open(&mut file, HEADER).unwrap();
            file.fail_flush = Some(barrier);
            assert!(disk.write(&mut file, 0, &[1; 512]));
            assert!(!disk.flush(&mut file));
            assert_eq!(file.data[512..516] == [0; 4], barrier == 1);
            assert!(!disk.flush(&mut file));
            assert!(!disk.write(&mut file, EXTENT, &[2; 512]));
            let mut buf = [0; 512];
            assert!(disk.read(&mut file, 0, &mut buf));
            assert_eq!(buf, [1; 512]);
        }
    }
}
