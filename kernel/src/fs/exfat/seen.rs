//! Where the latest entries were found. One change of a file looks its entry
//! up several times, and large folders are long to search.
//!
//! This is only a place to begin: whoever uses it checks the name there, and
//! searches the whole folder if it is not there any more.
use super::*;
use core::cell::Cell;

const SIZE: usize = 16;

#[derive(Clone, Copy, Default)]
struct Found {
    dir: u32,
    name: u32,
    cluster: u32,
}

#[derive(Default)]
pub(super) struct Seen([Cell<Found>; SIZE]);

impl ExFatFs {
    pub(super) fn saw(&self, dir: u32, name: &str, cluster: u32) {
        let name = DirLookupCache::name_hash(name);
        self.seen.0[name as usize % SIZE].set(Found { dir, name, cluster });
    }

    /// A cluster of this folder that had an entry with this name
    pub(super) fn seen_at(&self, dir: u32, name: &str) -> Option<u32> {
        let name = DirLookupCache::name_hash(name);
        let found = self.seen.0[name as usize % SIZE].get();
        if found.cluster < 2 || (found.dir, found.name) != (dir, name) {
            return None;
        }
        // The folder can be gone, and its clusters can belong to a file.
        let mut cur = dir;
        for _ in 0..self.cluster_count {
            if cur == found.cluster { return Some(cur); }
            cur = self.next_cluster(cur)?;
        }
        None
    }
}

#[cfg(test)]
#[test]
fn a_place_from_before_is_only_a_hint() {
    use crate::host_disk;
    let id = host_disk::attach(host_disk::format(2000), 1);
    let mut fs = ExFatFs::new(u32::from(id), 0).unwrap();
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "dir").unwrap();
    for file in 0..200 { fs.create_file(dir, &format!("f{file}")).unwrap(); }
    let before = fs.place(dir, "F150").unwrap().part.cluster();
    assert!(before != dir && fs.seen_at(dir, "f150") == Some(before));

    // The name moves to another cluster of the folder.
    for file in 0..40 { fs.delete_file(dir, &format!("f{file}")).unwrap(); }
    fs.delete_file(dir, "f150").unwrap();
    assert!(matches!(fs.place(dir, "f150"), Err(FsError::NotFound)));
    fs.set_dir_insert_hint(dir, dir);
    fs.create_file(dir, "f150").unwrap();
    fs.saw(dir, "f150", before);
    assert_eq!(fs.place(dir, "f150").unwrap().part.cluster(), dir);
    fs.saw(dir, "f150", before);
    fs.update_entry(dir, "f150", 0, 0).unwrap();

    // A cluster that is no part of the folder is not even read.
    let foreign = fs.alloc_cluster().unwrap();
    fs.saw(dir, "f150", foreign);
    assert_eq!(fs.seen_at(dir, "f150"), None);
    fs.saw(dir, "missing", before);
    assert!(matches!(fs.place(dir, "missing"), Err(FsError::NotFound)));
    assert!(matches!(fs.truncate_file(dir, "missing"), Err(FsError::NotFound)));
    host_disk::detach(id);
}
