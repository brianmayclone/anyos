//! Changing an entry set in place. anyOS keeps every set within one cluster,
//! other systems let it continue in the next one.
use super::*;

/// One cluster of a directory, with the next one if a set continues there.
pub(super) struct DirPart {
    pub(super) data: Vec<u8>,
    clusters: [u32; 2],
}

/// Whether the last entry set continues behind the end of `data`.
fn is_cut(data: &[u8]) -> bool {
    let mut at = 0;
    while at < data.len() {
        at += if data[at] == ENTRY_FILE { (1 + data[at + 1] as usize) * 32 } else { 32 };
    }
    at > data.len()
}

impl DirPart {
    pub(super) fn cluster(&self) -> u32 {
        self.clusters[0]
    }
}

impl ExFatFs {
    pub(super) fn read_dir_part(&self, cluster: u32) -> Result<DirPart, FsError> {
        let size = self.cluster_size() as usize;
        let mut data = vec![0u8; size];
        self.read_cluster(cluster, &mut data)?;
        let mut clusters = [cluster, 0];
        if is_cut(&data) {
            if let Some(next) = self.next_cluster(cluster) {
                data.resize(2 * size, 0);
                self.read_cluster(next, &mut data[size..])?;
                clusters[1] = next;
            }
        }
        Ok(DirPart { data, clusters })
    }

    pub(super) fn write_dir_part(&mut self, part: &DirPart) -> Result<(), FsError> {
        let size = self.cluster_size() as usize;
        for (data, &cluster) in part.data.chunks(size).zip(&part.clusters) {
            self.write_cluster(cluster, data)?;
        }
        Ok(())
    }
}
