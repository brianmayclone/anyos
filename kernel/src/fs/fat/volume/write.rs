//! Changes files and folders on FAT volumes.
//!
//! The order of the steps decides what a stick looks like that is pulled out
//! in the middle: content first, then the chain of clusters, then the entry of
//! the folder. What is left behind is unused space, never a file with foreign
//! content. After a failed write the volume accepts no more changes.
use super::super::datetime::{current_dos_datetime, unix_to_dos_datetime};
use super::super::lfn::lfn_store_chars;
use super::*;
use alloc::collections::BTreeSet;

pub(super) const FREE: u8 = 0xe5;
const ARCHIVE: u8 = 0x20;
const READ_ONLY: u8 = 0x01;
/// The bits that a person can change: read-only, hidden, system, archive
const CHANGEABLE: u8 = 0x27;
/// A name has up to 255 characters, 13 in each entry, and its short entry.
const LONGEST: usize = 255;

type Record = [u8; 32];

/// An entry and the folder that it is in
struct Found {
    folder: u32,
    at: u32,
    pieces: u8,
    node: Node,
}

fn folder_and_name(path: &str) -> Result<(&str, &str), FsError> {
    let path = path.trim_end_matches('/');
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    if usable(name) { Ok((folder, name)) } else { Err(FsError::InvalidPath) }
}

/// Windows cannot open files with other names.
fn allowed(name: &str) -> bool {
    usable(name)
        && name.encode_utf16().count() <= LONGEST
        && !name.ends_with(['.', ' '])
        && !name.contains(['"', '*', ':', '<', '>', '?', '\\', '|', '\u{7f}'])
}

impl<M: Medium> Volume<M> {
    /// The switch of a memory card forbids writing.
    pub(crate) fn protect(&mut self) {
        self.fixed = true;
    }

    /// Before the first change
    fn begin(&mut self) -> Result<(), FsError> {
        if self.fixed {
            return Err(FsError::ReadOnly);
        }
        if self.changed {
            return Ok(());
        }
        // The noted number may be wrong. New files need the right one.
        if !self.counted {
            self.free = Some(self.count_free()?);
            self.counted = true;
        }
        self.mark(true)?;
        self.changed = true;
        Ok(())
    }

    /// Whether the volume was put away properly stands in the second entry of
    /// the table. A volume that came damaged keeps its mark.
    fn mark(&mut self, busy: bool) -> Result<(), FsError> {
        if self.kind != Kind::Fat12 {
            let bit = if self.kind == Kind::Fat32 { 1 << 27 } else { 1 << 15 };
            let value = self.table_entry(1)?;
            if busy {
                self.damaged = value & bit == 0;
            }
            let value = if busy || self.damaged { value & !bit } else { value | bit };
            self.set_entry(1, value)?;
            self.store_window()?;
        }
        if self.info != 0 {
            let mut info = [0u8; SECTOR];
            if !self.medium.read(self.info, &mut info) {
                return Err(FsError::IoError);
            }
            if u32_at(&info, 0) == 0x4161_5252 && u32_at(&info, 484) == 0x6141_7272 {
                let free = if busy { u32::MAX } else { self.free.unwrap_or(u32::MAX) };
                info[488..492].copy_from_slice(&free.to_le_bytes());
                info[492..496].copy_from_slice(&self.search.to_le_bytes());
                self.put(self.info, &info)?;
            }
        }
        Ok(())
    }

    /// Everything is on the medium. Called before it is put away.
    pub(crate) fn close(&mut self) -> Result<(), FsError> {
        if self.changed && !self.fixed {
            self.mark(false)?;
            self.changed = false;
        }
        Ok(())
    }

    fn put(&mut self, sector: u32, bytes: &[u8]) -> Result<(), FsError> {
        if self.medium.write(sector, bytes) {
            return Ok(());
        }
        self.give_up();
        Err(FsError::IoError)
    }

    fn give_up(&mut self) {
        self.fixed = true;
        self.window_at = None;
        self.window_changed = 0..0;
        self.folders.clear();
        self.places = Default::default();
    }

    /// One change as a whole. The table is stored at its end.
    fn change<T>(&mut self, step: impl FnOnce(&mut Self) -> Result<T, FsError>) -> Result<T, FsError> {
        self.begin()?;
        let result = step(self).and_then(|value| self.store_window().map(|_| value));
        if matches!(result, Err(FsError::IoError)) {
            // Damage in the middle of a change. More of them make it worse.
            self.give_up();
        }
        result
    }

    /// Write the changed part of the table to all its copies.
    pub(super) fn store_window(&mut self) -> Result<(), FsError> {
        let changed = core::mem::replace(&mut self.window_changed, 0..0);
        let (false, Some(at)) = (changed.is_empty(), self.window_at) else { return Ok(()) };
        let window = core::mem::take(&mut self.window);
        let mut result = Ok(());
        for copy in 0..self.copies {
            result = result.and_then(|_| self.put(self.fat + copy * self.fat_sectors + at + changed.start as u32, &window[changed.start * SECTOR..changed.end * SECTOR]));
        }
        self.window = window;
        result
    }

    fn set_entry(&mut self, cluster: u32, value: u32) -> Result<(), FsError> {
        self.table_entry(cluster)?;
        let at = self.window_offset(cluster);
        let old = u16_at(&self.window, at);
        match self.kind {
            Kind::Fat12 => {
                let new = if cluster & 1 != 0 { old & 0xf | value << 4 } else { old & 0xf000 | value & 0xfff };
                self.window[at..at + 2].copy_from_slice(&(new as u16).to_le_bytes());
            }
            Kind::Fat16 => self.window[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes()),
            Kind::Fat32 => {
                // The upper four bits belong to somebody else.
                let value = u32_at(&self.window, at) & 0xf000_0000 | value & 0x0fff_ffff;
                self.window[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        // Only the sectors that changed are written.
        let last = at + if self.kind == Kind::Fat32 { 3 } else { 1 };
        let (from, to) = (at / SECTOR, last / SECTOR + 1);
        self.window_changed = match &self.window_changed {
            old if old.is_empty() => from..to,
            old => old.start.min(from)..old.end.max(to),
        };
        Ok(())
    }

    fn end_mark(&self) -> u32 {
        match self.kind {
            Kind::Fat12 => 0xfff,
            Kind::Fat16 => 0xffff,
            Kind::Fat32 => 0x0fff_ffff,
        }
    }

    /// Take a free cluster, near the last one. It ends a chain.
    fn allocate(&mut self) -> Result<u32, FsError> {
        let free = self.free.unwrap_or(0).checked_sub(1).ok_or(FsError::NoSpace)?;
        let mut cluster = self.search;
        for _ in 0..self.clusters {
            if !(2..self.clusters + 2).contains(&cluster) {
                cluster = 2;
            }
            if self.table_entry(cluster)? == 0 {
                self.set_entry(cluster, self.end_mark())?;
                self.free = Some(free);
                self.search = cluster + 1;
                return Ok(cluster);
            }
            cluster += 1;
        }
        Err(FsError::IoError)
    }

    /// Give a chain back from this cluster on.
    fn release(&mut self, first: u32) -> Result<(), FsError> {
        self.places = Default::default();
        let mut next = Some(first).filter(|first| *first != 0);
        while let Some(cluster) = next {
            // Freed clusters read as 0. So a circle ends here with an error.
            next = self.next(cluster)?;
            self.set_entry(cluster, 0)?;
            self.free = self.free.map(|free| free + 1);
        }
        Ok(())
    }

    /// Let a chain have at least `count` clusters. `known` of them exist.
    fn extend(&mut self, first: u32, known: u32, count: u32) -> Result<u32, FsError> {
        let known = if first == 0 { 0 } else { known };
        if known >= count {
            return Ok(first);
        }
        // Clusters behind the end of the file are used first.
        let mut have = known.max((first != 0) as u32);
        let mut last = if first == 0 { 0 } else { self.cluster_at(first, have - 1)? };
        while have < count && last != 0 {
            let Some(next) = self.next(last)? else { break };
            last = next;
            have += 1;
        }
        if count - have > self.free.unwrap_or(0) {
            return Err(FsError::NoSpace);
        }
        let mut first = first;
        while have < count {
            let new = self.allocate()?;
            if last == 0 { first = new } else { self.set_entry(last, new)? }
            last = new;
            have += 1;
        }
        Ok(first)
    }

    /// Change content. The clusters exist. `None` writes zeros.
    fn fill(&mut self, first: u32, offset: u64, length: u64, data: Option<&[u8]>) -> Result<(), FsError> {
        let cluster_bytes = self.cluster_bytes() as u64;
        let zeros = if data.is_none() { vec![0u8; TRANSFER.min(length.max(SECTOR as u64) as usize).next_multiple_of(SECTOR)] } else { Vec::new() };
        let mut done = 0;
        while done < length {
            let position = offset + done;
            let inside = position % cluster_bytes;
            let mut last = self.cluster_at(first, (position / cluster_bytes) as u32)?;
            let sector = self.sector_of(last)? + (inside / SECTOR as u64) as u32;
            let skip = position as usize % SECTOR;
            let rest = length - done;
            let part = |count: usize| match data {
                Some(data) => &data[done as usize..done as usize + count],
                None => &zeros[..count],
            };
            if skip != 0 || rest < SECTOR as u64 {
                let mut one = [0u8; SECTOR];
                if !self.medium.read(sector, &mut one) {
                    return Err(FsError::IoError);
                }
                let count = rest.min((SECTOR - skip) as u64) as usize;
                one[skip..skip + count].copy_from_slice(part(count));
                self.put(sector, &one)?;
                done += count as u64;
                continue;
            }
            let wanted = rest.min(TRANSFER as u64) / SECTOR as u64 * SECTOR as u64;
            let mut run = cluster_bytes - inside;
            while run < wanted {
                match self.next(last)? {
                    Some(next) if next == last + 1 => last = next,
                    _ => break,
                }
                run += cluster_bytes;
            }
            let count = run.min(wanted);
            self.put(sector, part(count as usize))?;
            done += count;
        }
        Ok(())
    }

    fn zero_cluster(&mut self, cluster: u32) -> Result<(), FsError> {
        let sector = self.sector_of(cluster)?;
        self.put(sector, &vec![0; self.cluster_bytes()])
    }

    fn look_up(&mut self, path: &str) -> Result<Found, FsError> {
        let (parent, name) = folder_and_name(path)?;
        let folder = self.find(parent)?;
        if !folder.directory {
            return Err(FsError::NotADirectory);
        }
        let entries = self.folder(folder.cluster)?;
        let entry = entries.iter().find(|e| same(&e.name, name))
            .or_else(|| entries.iter().find(|e| same(&e.short, name)))
            .ok_or(FsError::NotFound)?;
        Ok(Found { folder: folder.cluster, at: entry.at, pieces: entry.pieces, node: entry.node })
    }

    fn forget_folder(&mut self, folder: u32) {
        self.folders.retain(|(at, _)| *at != folder);
    }

    fn folder_sector(&mut self, folder: u32, at: u32) -> Result<u32, FsError> {
        let sector = at / SECTOR as u32;
        if folder == 0 && self.kind != Kind::Fat32 {
            let (first, count) = self.main_area;
            return if sector < count { Ok(first + sector) } else { Err(FsError::IoError) };
        }
        let first = if folder == 0 { self.main_cluster } else { folder };
        let cluster = self.cluster_at(first, sector / self.sectors_per_cluster)?;
        Ok(self.sector_of(cluster)? + sector % self.sectors_per_cluster)
    }

    /// Change the entries of a folder from this place on.
    fn edit(&mut self, folder: u32, at: u32, count: usize, mut each: impl FnMut(usize, &mut [u8])) -> Result<(), FsError> {
        let mut done = 0;
        while done < count {
            let place = at + done as u32 * 32;
            let sector = self.folder_sector(folder, place)?;
            let mut bytes = [0u8; SECTOR];
            if !self.medium.read(sector, &mut bytes) {
                return Err(FsError::IoError);
            }
            for entry in bytes[place as usize % SECTOR..].chunks_exact_mut(32) {
                if done == count {
                    break;
                }
                each(done, entry);
                done += 1;
            }
            self.put(sector, &bytes)?;
        }
        Ok(())
    }

    /// Store where a file is and how large. The kept folder stays valid, so
    /// that writing in small steps does not read the folder again each time.
    fn store_node(&mut self, found: &Found, node: Node) -> Result<(), FsError> {
        let (date, time) = unix_to_dos_datetime(node.modified);
        let wide = self.kind == Kind::Fat32;
        self.edit(found.folder, found.at, 1, |_, entry| {
            entry[11] = node.attributes;
            entry[18..20].copy_from_slice(&date.to_le_bytes());
            if wide {
                entry[20..22].copy_from_slice(&((node.cluster >> 16) as u16).to_le_bytes());
            }
            entry[22..24].copy_from_slice(&time.to_le_bytes());
            entry[24..26].copy_from_slice(&date.to_le_bytes());
            entry[26..28].copy_from_slice(&(node.cluster as u16).to_le_bytes());
            entry[28..].copy_from_slice(&if node.directory { 0 } else { node.size }.to_le_bytes());
        })?;
        let kept = self.folders.iter_mut().find(|(at, _)| *at == found.folder);
        if let Some(entries) = kept.and_then(|(_, entries)| Arc::get_mut(entries)) {
            if let Some(entry) = entries.iter_mut().find(|e| e.at == found.at) {
                entry.node = node;
                return Ok(());
            }
        }
        self.forget_folder(found.folder);
        Ok(())
    }

    /// Put a new entry into a folder. The name does not exist there.
    fn add(&mut self, folder: u32, name: &str, node: Node) -> Result<(), FsError> {
        let mut bytes = self.folder_bytes(folder)?;
        let taken: BTreeSet<[u8; 11]> = bytes.chunks_exact(32)
            .take_while(|e| e[0] != 0)
            .filter(|e| e[0] != FREE && e[11] & 0x3f != LONG_NAME)
            .map(|e| core::array::from_fn(|i| e[i]))
            .collect();
        let short = short_for(name, &taken).ok_or(FsError::NoSpace)?;
        let records = records(name, &short, &node, self.kind);

        let mut run = 0;
        let mut end = false;
        let mut slot = None;
        for (i, entry) in bytes.chunks_exact(32).enumerate() {
            end |= entry[0] == 0;
            run = if end || entry[0] == FREE { run + 1 } else { 0 };
            if run == records.len() {
                slot = Some(i + 1 - run);
                break;
            }
        }
        let fixed = folder == 0 && self.kind != Kind::Fat32;
        let slot = match slot {
            Some(slot) => slot,
            None if fixed => return Err(FsError::NoSpace),
            None => {
                let slot = bytes.len() / 32 - run;
                let size = (slot + records.len()) * 32;
                if size > FOLDER_LIMIT {
                    return Err(FsError::NoSpace);
                }
                let first = if folder == 0 { self.main_cluster } else { folder };
                let (known, count) = (bytes.len() / self.cluster_bytes(), size.div_ceil(self.cluster_bytes()));
                self.extend(first, known as u32, count as u32)?;
                for index in known..count {
                    let cluster = self.cluster_at(first, index as u32)?;
                    self.zero_cluster(cluster)?;
                }
                self.store_window()?;
                bytes.resize(count * self.cluster_bytes(), 0);
                end = true;
                slot
            }
        };
        // Behind the last entry anything can stand. Move the end mark first.
        let after = slot + records.len();
        if end && after * 32 < bytes.len() {
            if bytes[after * 32] != 0 {
                self.edit(folder, after as u32 * 32, 1, |_, entry| entry.fill(0))?;
            }
        } else if end && !fixed {
            let last = self.cluster_at(if folder == 0 { self.main_cluster } else { folder }, (bytes.len() / self.cluster_bytes()) as u32 - 1)?;
            if let Some(next) = self.next(last)? {
                self.zero_cluster(next)?;
            }
        }
        self.edit(folder, slot as u32 * 32, records.len(), |i, entry| entry.copy_from_slice(&records[i]))?;
        self.forget_folder(folder);
        Ok(())
    }

    /// Take an entry out of its folder. Its clusters stay.
    fn take_out(&mut self, found: &Found) -> Result<(), FsError> {
        let first = found.at - found.pieces as u32 * 32;
        self.edit(found.folder, first, found.pieces as usize + 1, |_, entry| entry[0] = FREE)?;
        self.forget_folder(found.folder);
        Ok(())
    }

    fn new_node(cluster: u32, directory: bool) -> Node {
        let (date, time) = current_dos_datetime();
        let attributes = if directory { DIRECTORY } else { ARCHIVE };
        Node { cluster, size: 0, directory, modified: dos_datetime_to_unix(date, time), attributes }
    }

    /// Make an empty file or folder.
    pub(crate) fn create(&mut self, path: &str, directory: bool) -> Result<Node, FsError> {
        let (parent, name) = folder_and_name(path)?;
        match self.look_up(path) {
            Err(FsError::NotFound) => {}
            Ok(_) => return Err(FsError::AlreadyExists),
            Err(e) => return Err(e),
        }
        if !allowed(name) {
            return Err(FsError::InvalidPath);
        }
        let folder = self.find(parent)?.cluster;
        self.change(|v| {
            let mut node = Self::new_node(0, directory);
            if directory {
                node.cluster = v.allocate()?;
                v.zero_cluster(node.cluster)?;
                let up = Node { cluster: folder, ..node };
                let kind = v.kind;
                v.edit(node.cluster, 0, 2, |i, entry| {
                    let (name, node) = if i == 0 { (b".          ", &node) } else { (b"..         ", &up) };
                    entry.copy_from_slice(&record(name, node, kind));
                })?;
                v.store_window()?;
            }
            let added = v.add(folder, name, node);
            if directory && matches!(added, Err(FsError::NoSpace)) {
                v.release(node.cluster)?;
            }
            added.map(|_| node)
        })
    }

    fn file(&mut self, path: &str) -> Result<Found, FsError> {
        let found = self.look_up(path)?;
        if found.node.directory {
            return Err(FsError::IsADirectory);
        }
        if found.node.attributes & READ_ONLY != 0 {
            return Err(FsError::PermissionDenied);
        }
        Ok(found)
    }

    fn clusters_for(&self, size: u32) -> u32 {
        (size as u64).div_ceil(self.cluster_bytes() as u64) as u32
    }

    /// Write into a file and return where it is now. A gap becomes zeros.
    pub(crate) fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<Node, FsError> {
        let found = self.file(path)?;
        if data.is_empty() {
            return Ok(found.node);
        }
        // No file is larger than 4 GiB on FAT.
        let end = offset.checked_add(data.len() as u64).and_then(|end| u32::try_from(end).ok()).ok_or(FsError::NoSpace)?;
        self.change(|v| {
            let mut node = found.node;
            let old = node.size;
            node.cluster = v.extend(node.cluster, v.clusters_for(old), v.clusters_for(end.max(old)))?;
            if offset > old as u64 {
                v.fill(node.cluster, old as u64, offset - old as u64, None)?;
            }
            v.fill(node.cluster, offset, data.len() as u64, Some(data))?;
            v.store_window()?;
            node.size = end.max(old);
            node.modified = Self::new_node(0, false).modified;
            node.attributes |= ARCHIVE;
            if (node.cluster, node.size, node.modified, node.attributes)
                != (found.node.cluster, old, found.node.modified, found.node.attributes)
            {
                v.store_node(&found, node)?;
            }
            Ok(node)
        })
    }

    /// Make a file shorter or longer.
    pub(crate) fn resize(&mut self, path: &str, size: u64) -> Result<Node, FsError> {
        let found = self.file(path)?;
        let size = u32::try_from(size).map_err(|_| FsError::NoSpace)?;
        self.change(|v| {
            let mut node = found.node;
            let old = node.size;
            let (had, keep) = (v.clusters_for(old), v.clusters_for(size));
            node.size = size;
            node.modified = Self::new_node(0, false).modified;
            node.attributes |= ARCHIVE;
            if size > old {
                node.cluster = v.extend(node.cluster, had, keep)?;
                v.fill(node.cluster, old as u64, (size - old) as u64, None)?;
                v.store_window()?;
                v.store_node(&found, node)?;
                return Ok(node);
            }
            // The entry first: a file must not be longer than its chain.
            let first = node.cluster;
            if size == 0 {
                node.cluster = 0;
            }
            v.store_node(&found, node)?;
            if size == 0 {
                v.release(first)?;
            } else if keep < had {
                let last = v.cluster_at(first, keep - 1)?;
                let rest = v.next(last)?;
                v.set_entry(last, v.end_mark())?;
                v.release(rest.unwrap_or(0))?;
            }
            Ok(node)
        })
    }

    pub(crate) fn remove(&mut self, path: &str) -> Result<(), FsError> {
        let found = self.look_up(path)?;
        if found.node.attributes & READ_ONLY != 0 && !found.node.directory {
            return Err(FsError::PermissionDenied);
        }
        if found.node.directory && !self.folder(found.node.cluster)?.is_empty() {
            return Err(FsError::DirectoryNotEmpty);
        }
        self.change(|v| {
            v.take_out(&found)?;
            v.forget_folder(found.node.cluster);
            v.release(found.node.cluster)
        })
    }

    /// Give a file or folder another name or place. A file replaces another.
    pub(crate) fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let old = self.look_up(from)?;
        let (parent, name) = folder_and_name(to)?;
        let folder = self.find(parent)?;
        if !folder.directory {
            return Err(FsError::NotADirectory);
        }
        let folder = folder.cluster;
        if old.node.directory && self.inside(folder, old.node.cluster)? {
            return Err(FsError::InvalidPath);
        }
        let target = match self.look_up(to) {
            Ok(new) if (new.folder, new.at) == (old.folder, old.at) => None,
            Ok(new) => Some(new),
            Err(FsError::NotFound) => None,
            Err(e) => return Err(e),
        };
        if let Some(new) = &target {
            match (old.node.directory, new.node.directory) {
                (false, false) if new.node.attributes & READ_ONLY != 0 => return Err(FsError::PermissionDenied),
                (false, false) => {}
                (true, false) => return Err(FsError::NotADirectory),
                (false, true) => return Err(FsError::IsADirectory),
                (true, true) => return Err(FsError::AlreadyExists),
            }
        } else if !allowed(name) {
            return Err(FsError::InvalidPath);
        }
        self.change(|v| {
            if let Some(new) = &target {
                // One sector: afterwards the name has either content.
                v.store_node(new, old.node)?;
                v.take_out(&old)?;
                return v.release(new.node.cluster);
            }
            v.add(folder, name, old.node)?;
            v.take_out(&old)?;
            if old.node.directory && folder != old.folder {
                let wide = v.kind == Kind::Fat32;
                v.edit(old.node.cluster, 32, 1, |_, entry| {
                    if entry.starts_with(b"..") {
                        if wide {
                            entry[20..22].copy_from_slice(&((folder >> 16) as u16).to_le_bytes());
                        }
                        entry[26..28].copy_from_slice(&(folder as u16).to_le_bytes());
                    }
                })?;
            }
            Ok(())
        })
    }

    /// Whether `folder` is `outer` or lies in it. Each folder names the one
    /// above it.
    fn inside(&mut self, mut folder: u32, outer: u32) -> Result<bool, FsError> {
        for _ in 0..1024 {
            if folder == outer {
                return Ok(true);
            }
            if folder == 0 {
                return Ok(false);
            }
            let bytes = self.folder_bytes(folder)?;
            let up = bytes.get(32..64).filter(|e| e.starts_with(b"..")).ok_or(FsError::NotSupported)?;
            let high = if self.kind == Kind::Fat32 { u16_at(up, 20) } else { 0 };
            folder = high << 16 | u16_at(up, 26);
            if folder == self.main_cluster {
                folder = 0;
            }
        }
        Err(FsError::NotSupported)
    }

    pub(crate) fn set_modified(&mut self, path: &str, seconds: u32) -> Result<(), FsError> {
        let found = self.look_up(path)?;
        // The format begins in 1980.
        let node = Node { modified: seconds.max(315_532_800), ..found.node };
        self.change(|v| v.store_node(&found, node))
    }

    pub(crate) fn set_attributes(&mut self, path: &str, bits: u8) -> Result<(), FsError> {
        let found = self.look_up(path)?;
        let attributes = found.node.attributes & !CHANGEABLE | bits & CHANGEABLE;
        self.change(|v| v.store_node(&found, Node { attributes, ..found.node }))
    }
}

fn record(short: &[u8; 11], node: &Node, kind: Kind) -> Record {
    let (date, time) = unix_to_dos_datetime(node.modified);
    let (date, time) = (date.to_le_bytes(), time.to_le_bytes());
    let mut entry = [0u8; 32];
    entry[..11].copy_from_slice(short);
    entry[11] = node.attributes;
    entry[14..16].copy_from_slice(&time);
    entry[16..18].copy_from_slice(&date);
    entry[18..20].copy_from_slice(&date);
    if kind == Kind::Fat32 {
        entry[20..22].copy_from_slice(&((node.cluster >> 16) as u16).to_le_bytes());
    }
    entry[22..24].copy_from_slice(&time);
    entry[24..26].copy_from_slice(&date);
    entry[26..28].copy_from_slice(&(node.cluster as u16).to_le_bytes());
    entry[28..].copy_from_slice(&if node.directory { 0 } else { node.size }.to_le_bytes());
    entry
}

/// All entries of a name as they stand in the folder
fn records(name: &str, short: &[u8; 11], node: &Node, kind: Kind) -> Vec<Record> {
    let last = record(short, node, kind);
    if short_name(&last) == name {
        return vec![last];
    }
    let mut units: Vec<u16> = name.encode_utf16().collect();
    if units.len() % 13 != 0 {
        units.push(0);
        units.resize(units.len().next_multiple_of(13), 0xffff);
    }
    let count = units.len() / 13;
    let mut all: Vec<Record> = units.chunks_exact(13).enumerate().rev().map(|(i, part)| {
        let mut entry = [0u8; 32];
        entry[0] = (i + 1) as u8 | if i + 1 == count { 0x40 } else { 0 };
        entry[11] = LONG_NAME;
        entry[13] = lfn_checksum(short);
        lfn_store_chars(&mut entry, &core::array::from_fn(|k| part[k]));
        entry
    }).collect();
    all.push(last);
    all
}

/// A name with eight and three characters that the folder does not have yet
fn short_for(name: &str, taken: &BTreeSet<[u8; 11]>) -> Option<[u8; 11]> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "$%'-_@~`!(){}^#&".contains(c);
    let trimmed = name.trim_start_matches(['.', ' ']);
    let (stem, extension) = trimmed.rsplit_once('.').unwrap_or((trimmed, ""));
    let convert = |part: &str, most: usize| -> Vec<u8> {
        part.chars().filter(|c| !matches!(c, ' ' | '.'))
            .map(|c| if plain(c) { c.to_ascii_uppercase() as u8 } else { b'_' })
            .take(most).collect()
    };
    let mut base = convert(stem, 8);
    let end = convert(extension, 3);
    let build = |base: &[u8]| {
        let mut short = [b' '; 11];
        short[..base.len()].copy_from_slice(base);
        short[8..8 + end.len()].copy_from_slice(&end);
        short
    };
    let exact = |part: &str, most: usize| part.len() <= most && part.chars().all(plain);
    if trimmed == name && !base.is_empty() && exact(stem, 8) && exact(extension, 3) {
        let short = build(&base);
        if !taken.contains(&short) {
            return Some(short);
        }
    }
    if base.is_empty() {
        base.push(b'_');
    }
    // Many similar names: a number from the whole name finds a place at once.
    let sum = name.encode_utf16().fold(0x811cu32, |sum, unit| (sum ^ unit as u32).wrapping_mul(0x0100_0193));
    let numbered = |base: &[u8], number: u32| {
        let tail = alloc::format!("~{number}");
        let mut all = base[..base.len().min(8 - tail.len())].to_vec();
        all.extend_from_slice(tail.as_bytes());
        build(&all)
    };
    let mixed = |round: u32| {
        let mut all = base[..base.len().min(2)].to_vec();
        all.extend_from_slice(alloc::format!("{:04X}", (sum >> 8).wrapping_add(round) as u16).as_bytes());
        all
    };
    (1..5).map(|n| numbered(&base, n))
        .chain((0..0x1_0000).map(|round| numbered(&mixed(round), 1)))
        .find(|short| !taken.contains(short))
}
