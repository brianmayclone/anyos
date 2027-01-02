//! The hidden folder with the versions. Each is a normal file that owns its
//! clusters alone, so other systems see a valid volume and leave them alone.
use super::{index::Version, pending, *};
use alloc::format;

pub(super) fn file_name((history, number): Id) -> String {
    format!("{history:08x}.{number:08x}")
}

fn id_of(name: &str) -> Option<Id> {
    let (history, number) = name.split_once('.')?;
    let id = (u32::from_str_radix(history, 16).ok()?, u32::from_str_radix(number, 16).ok()?);
    (file_name(id) == name).then_some(id)
}

impl ExFatFs {
    fn version_folder(&self, id: Id) -> Result<u32, FsError> {
        self.versions.folders.get(id.0 as usize % FOLDERS).copied().ok_or(FsError::NotFound)
    }

    /// Create the store if it does not exist. From then on files of this
    /// volume can have versions.
    pub(crate) fn enable_versions(&mut self) -> Result<(), FsError> {
        if !self.ordered_entries() {
            return Err(FsError::NotSupported);
        }
        // The live system can store much less than its volume has clusters, and
        // would be full before versions give way.
        #[cfg(target_arch = "x86_64")]
        if crate::drivers::storage::live::owns(self.device_id as u8) {
            return Err(FsError::NotSupported);
        }
        if self.versions.records.is_none() {
            let store = self.system_dir(self.root_cluster, STORE)?;
            for folder in 0..FOLDERS {
                self.system_dir(store, &format!("{folder:x}"))?;
            }
            match self.lookup_in_dir(store, pending::NAME) {
                Ok(_) => {}
                Err(FsError::NotFound) => self.create_records(store)?,
                Err(e) => return Err(e),
            }
            self.hide_store()?;
            // A change must not rely on records that nobody finds.
            self.link_barrier()?;
            self.load_versions()?;
        }
        self.versions.enabled = self.versions.records.is_some();
        Ok(())
    }

    fn create_records(&mut self, store: u32) -> Result<(), FsError> {
        let zeros = vec![0; pending::BYTES.next_multiple_of(self.cluster_size() as usize)];
        let (first, size) = self.write_file(0, 0, &zeros, 0)?;
        // Old data in there could look like a record.
        let created = self.link_barrier().and_then(|()| self.create_entry_with_mode(
            store, pending::NAME, false, first, size, false, Some(0xF00), (0, 0),
        ));
        if created.is_err() {
            let _ = self.free_chain(first, false, size);
        }
        created
    }

    pub(super) fn hide_store(&mut self) -> Result<(), FsError> {
        self.patch_metadata(STORE, |entry, _| {
            entry[4] |= 0x06; // Hidden, system
            entry[6..10].fill(0);
            Ok(())
        }).map(|_| ())
    }

    /// Called once per mount, and when the store was created.
    pub(in crate::fs::exfat) fn load_versions(&mut self) -> Result<(), FsError> {
        let (store, records) = match self.lookup_in_dir(self.root_cluster, STORE) {
            Ok((inode, FileType::Directory, ..)) => {
                let store = decode_inode(inode).0;
                match self.lookup_in_dir(store, pending::NAME) {
                    Ok((inode, FileType::Regular, ..)) => (store, self.open_records(decode_inode(inode).0)?),
                    // Interrupted while it was created
                    Ok(_) | Err(FsError::NotFound) => return Ok(()),
                    Err(e) => return Err(e),
                }
            }
            Ok(_) | Err(FsError::NotFound) => return Ok(()),
            Err(e) => return Err(e),
        };
        let mut folders = Vec::new();
        for folder in 0..FOLDERS {
            let (inode, ..) = self.lookup_in_dir(store, &format!("{folder:x}"))?;
            folders.push(decode_inode(inode).0);
        }
        for &folder in &folders {
            let mut found = Vec::new();
            links::each_entry(&self.read_dir_raw(folder)?, |_, set, attributes, first| {
                let name = Self::collect_name(set, 0, set[1], set[35] as usize);
                let id = Self::utf16_name_to_string(&name).and_then(|name| id_of(&name));
                if let Some(id) = id.filter(|_| attributes & (ATTR_DIRECTORY | ATTR_SYMLINK) == 0) {
                    let size = u64::from_le_bytes(set[56..64].try_into().unwrap());
                    let saved = timestamps::read(set).atime;
                    found.push((id, pending::describe(set, (first, set[33] & FLAG_CONTIGUOUS != 0, size), saved)));
                }
            });
            for (id, version) in found {
                let clusters = version.size.div_ceil(u64::from(self.cluster_size())) as u32;
                if self.is_valid_cluster(version.first) && version.size != 0 {
                    self.versions.index.add(id, Version { clusters, ..version });
                }
            }
        }
        self.versions.folders = folders;
        // Some of the reserved ones can be in use.
        let next = records.histories().unwrap_or_else(|| crate::random::next_u64() as u32);
        self.versions.histories = (next, next);
        self.versions.records = Some(records);
        self.show_free();
        self.recover_records()
    }

    /// Add the entry of a version whose chain no other entry has.
    pub(super) fn enter_version(&mut self, id: Id, version: &Version, file: &[u8; 32]) -> Result<(), FsError> {
        let folder = self.version_folder(id)?;
        let name = file_name(id);
        let mut set = Self::build_entry_set_from_utf16(
            &Self::encode_name_utf16(&name), ATTR_ARCHIVE, version.first, version.size, version.contiguous,
            version.uid, version.gid, version.mode,
        );
        set[12..25].copy_from_slice(&file[12..25]);
        timestamps::apply(&mut set[..32], TimeUpdate { atime: Some(version.saved), mtime: None });
        let checksum = Self::entry_set_checksum(&set, set.len() / 32);
        set[2..4].copy_from_slice(&checksum.to_le_bytes());
        let entry = self.find_entry_in_buf(&set, &name).ok_or(FsError::IoError)?;
        self.insert_entry_set(folder, &name, &set, entry)
    }

    /// Remove the entry of a version, but keep its clusters.
    pub(super) fn leave_version(&mut self, id: Id) -> Result<(), FsError> {
        let folder = self.version_folder(id)?;
        let name = file_name(id);
        let mut place = self.place(folder, &name)?;
        let cleared = self.clear(&mut place);
        self.changed(&[folder], cleared)?;
        self.dir_cache_remove(folder, &name);
        Ok(())
    }
}
