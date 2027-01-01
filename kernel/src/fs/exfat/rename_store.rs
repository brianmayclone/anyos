//! Some formatters leave no space between the boot area, FAT and heap.
//! In that case use an ordinary, fixed-size file in the protected store.
//! Older kernels ignore non-directory entries there except the link marker.
use super::*;

const FILE: &str = "rename";
const SIZE: u64 = 7 * 512;

fn header(serial: u32, first: u32) -> [u8; 512] {
    let mut sector = [0; 512];
    sector[..8].copy_from_slice(b"anyOSrn1");
    sector[8..12].copy_from_slice(&serial.to_le_bytes());
    sector[12..16].copy_from_slice(&first.to_le_bytes());
    sector
}

impl ExFatFs {
    // Follow the FAT also on fragmented volumes with small clusters.
    fn note_sectors(&self, mut cluster: u32) -> Result<[u32; 7], FsError> {
        let mut sectors = [0; 7];
        let mut seen = BTreeSet::new();
        for part in sectors.chunks_mut(self.sectors_per_cluster() as usize) {
            if !self.is_valid_cluster(cluster) || self.is_cluster_free_idx(cluster - 2)
                || !seen.insert(cluster) {
                return Err(FsError::IoError);
            }
            let start = self.cluster_to_lba(cluster)?;
            for (i, sector) in part.iter_mut().enumerate() {
                *sector = start + i as u32;
            }
            let at = cluster as usize * 4;
            let bytes = self.fat_cache.get(at..at + 4).ok_or(FsError::IoError)?;
            cluster = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        if cluster != EXFAT_EOC { return Err(FsError::IoError); }
        Ok(sectors)
    }

    pub(super) fn note_file(&self) -> Result<[u32; 6], FsError> {
        let store = self.child_dir(self.root_cluster, links::STORE)?.ok_or(FsError::NotFound)?;
        let place = self.place(store, FILE)?;
        let entry = place.found;
        if entry.attributes != ATTR_ARCHIVE || entry.contiguous || entry.unwritten
            || entry.data_length != SIZE || entry.uid != 0 || entry.gid != 0 {
            return Err(FsError::NotSupported);
        }
        if !links::sealed(&place.part.data[place.range()]) { return Err(FsError::IoError); }
        let sectors = self.note_sectors(entry.first_cluster)?;
        let mut sector = [0; 512];
        self.read_sectors(sectors[6], 1, &mut sector)?;
        if sector != header(self.volume_serial, entry.first_cluster) { return Err(FsError::NotSupported); }
        Ok(sectors[..6].try_into().unwrap())
    }

    /// Allocate only on the first rename that needs a note. Publish the
    /// directory entry after the initialized data and chain are durable.
    pub(super) fn create_note_file(&mut self) -> Result<[u32; 6], FsError> {
        let store = self.link_directory()?;
        match self.place(store, FILE) {
            Err(FsError::NotFound) => {}
            Ok(_) => {
                self.link_barrier()?;
                return self.note_file();
            }
            Err(e) => return Err(e),
        }
        let first = self.alloc_clusters((SIZE as u32).div_ceil(self.cluster_size()))?;
        let init = self.note_sectors(first).and_then(|sectors| {
            for sector in &sectors[..6] { self.write_sectors(*sector, 1, &[0; 512])?; }
            self.write_sectors(sectors[6], 1, &header(self.volume_serial, first))?;
            self.link_barrier()
        });
        if let Err(e) = init {
            let _ = self.free_chain(first, false, SIZE);
            return Err(e);
        }
        let published = self.create_entry_with_mode(store, FILE, false, first, SIZE, false, Some(0xF00), (0, 0));
        // NoSpace means the directory could not grow. On an I/O error
        // the entry might already be visible, so keep its chain allocated.
        if matches!(published, Err(FsError::NoSpace)) {
            self.free_chain(first, false, SIZE)?;
        }
        published?;
        self.link_barrier()?;
        self.note_file()
    }
}
