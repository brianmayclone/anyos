//! Linux-visible mapping boundaries. The allocation registry coalesces
//! adjacent reservations regardless of their protection and file provenance.
//! Retain those distinctions separately for /proc/self/maps.
use alloc::{sync::Arc, vec::Vec};

#[derive(Clone, Debug)]
pub(crate) struct Mapping {
    pub start: u64,
    pub end: u64,
    pub prot: u8,
    pub shared: bool,
    pub offset: u64,
    pub name: Option<Arc<str>>,
}

#[derive(Default, Clone)]
pub(crate) struct Maps {
    pub regions: Vec<Mapping>,
    /// Original ELF auxiliary vector in the process ABI. Share immutable
    /// bytes across fork, replace with the rest of the address space on exec.
    pub auxv: Option<Arc<[u8]>>,
    /// Exact initial stack span for argv, excluding envp and AT_EXECFN.
    pub argv: Option<(u64, usize)>,
    /// Anonymous executable inode for procfs. This belongs to the address
    /// space, independent of CLOEXEC descriptors and thread credentials.
    #[cfg(target_arch = "x86_64")]
    pub executable: Option<crate::fs::vfs::shm::Executable>,
}

impl Maps {
    /// Resolve a virtual address to a file offset without touching user memory.
    pub fn file_at(&self, addr: u64) -> Option<(&str, u64)> {
        let i = self.regions.partition_point(|m| m.end <= addr);
        let m = self.regions.get(i)?;
        let name = m.name.as_deref()?.strip_prefix('/')?.rsplit('/').next()?;
        let offset = m.offset.checked_add(addr.checked_sub(m.start)?)?;
        Some((name, offset))
    }

    // Split only at the two affected edges. A suffix of a mapped file
    // starts at the corresponding offset in that file.
    fn split(&mut self, addr: u64) -> usize {
        let i = self.regions.partition_point(|x| x.end <= addr);
        if i < self.regions.len() && self.regions[i].start < addr {
            let mut right = self.regions[i].clone();
            self.regions[i].end = addr;
            if right.name.as_deref().is_some_and(|s| s.starts_with('/')) {
                right.offset = right.offset.saturating_add(addr - right.start);
            }
            right.start = addr;
            self.regions.insert(i + 1, right);
            return i + 1;
        }
        i
    }

    pub fn remove(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        let first = self.split(start);
        let last = self.split(end);
        self.regions.drain(first..last);
    }

    fn coalesce(&mut self, start: usize, end: u64) {
        let mut i = start.max(1);
        while i < self.regions.len() && self.regions[i].start <= end {
            let (a, b) = (&self.regions[i - 1], &self.regions[i]);
            if a.end == b.start
                && a.prot == b.prot
                && a.shared == b.shared
                && a.name == b.name
                && (a.name.is_none() || a.offset.checked_add(a.end - a.start) == Some(b.offset))
            {
                self.regions[i - 1].end = b.end;
                self.regions.remove(i);
            } else {
                i += 1;
            }
        }
    }

    pub fn insert(
        &mut self,
        start: u64,
        len: u64,
        prot: u8,
        shared: bool,
        offset: u64,
        name: Option<Arc<str>>,
    ) {
        let Some(end) = start
            .checked_add(len)
            .and_then(|v| v.checked_add(4095))
            .map(|n| n & !4095)
        else {
            return;
        };
        if len == 0 || end > 1 << 47 {
            return;
        }
        let start = start & !4095;
        self.remove(start, end);
        let idx = self.regions.partition_point(|x| x.end <= start);
        self.regions.insert(
            idx,
            Mapping {
                start,
                end,
                prot,
                shared,
                offset,
                name,
            },
        );
        self.coalesce(idx, end);
    }

    pub fn protect(&mut self, start: u64, end: u64, prot: u8) {
        if start >= end {
            return;
        }
        let i = self.split(start);
        let j = self.split(end);
        for m in &mut self.regions[i..j] {
            m.prot = prot;
        }
        self.coalesce(i, end);
    }

    pub fn remap(&mut self, old: u64, size: u64, new: u64, len: u64) {
        let i = self.split(old);
        let j = self.split(old + size);
        let old_maps = self.regions[i..j].to_vec();
        for m in old_maps {
            let end = if m.end == old + size {
                len
            } else {
                (m.end - old).min(len)
            };
            let pos = m.start - old;
            self.insert(
                new + pos,
                end.saturating_sub(pos),
                m.prot,
                m.shared,
                m.offset,
                m.name,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_offsets_and_holes_survive_partial_operations() {
        let mut maps = Maps::default();
        maps.insert(4096, 4 * 4096, 5, false, 8192, Some(Arc::from("/a")));
        maps.protect(8192, 12288, 1);
        assert_eq!(maps.file_at(4095), None);
        assert_eq!(maps.file_at(8195), Some(("a", 12291)));
        assert_eq!(maps.regions[1].offset, 12288);
        assert_eq!(maps.regions[2].offset, 16384);
        maps.protect(8192, 12288, 5);
        assert_eq!(maps.regions.len(), 1);
        maps.remove(8192, 12288);
        assert_eq!(maps.file_at(8192), None);
        assert_eq!(maps.file_at(12288), Some(("a", 16384)));
        assert_eq!(maps.regions[1].offset, 16384);
        maps.insert(8192, 4096, 3, true, 0, None);
        maps.remap(12288, 8192, 32768, 16384);
        maps.remove(12288, 20480);
        assert_eq!(maps.regions.len(), 3);
        assert!(maps.regions[1].shared);
        assert_eq!((maps.regions[2].offset, maps.regions[2].end), (16384, 49152));
    }
    #[test]
    fn adjacent_anonymous_maps_are_compact() {
        let mut maps = Maps::default();
        for i in 1..10000 {
            maps.insert(i * 4096, 4096, 3, false, 0, None);
        }
        assert_eq!(maps.regions.len(), 1);
        maps.protect(4096 * 2, 4096 * 3, 0);
        let mut child = maps.clone();
        child.remove(4096, 4096 * 4);
        assert_eq!(child.regions.len(), 1);
        assert_eq!(maps.regions.len(), 3);
    }
}
