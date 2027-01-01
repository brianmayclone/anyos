//! Programs that save by renaming `a` to `a~`, writing a new `a` and deleting
//! `a~`. Then the content of `a~` is the version of `a` before.
use super::*;

const SECONDS: u32 = 15;
const MOST: usize = 32;

pub(super) struct Renamed {
    from: (u32, String),
    to: (u32, String),
    first: u32,
    at: u32,
}

impl ExFatFs {
    /// The file at `from`, whose versions are wanted, is at `to` now.
    pub(in crate::fs::exfat) fn note_renamed(&mut self, from: (u32, &str), to: (u32, &str)) {
        let Some((at, _)) = timestamps::changed_now(false).mtime else { return };
        let Ok(place) = self.place(to.0, to.1) else { return };
        let recent = &mut self.versions.recent;
        recent.retain(|other| at.abs_diff(other.at) <= SECONDS);
        if recent.len() == MOST {
            recent.remove(0);
        }
        let own = |(folder, name): (u32, &str)| (folder, String::from(name));
        recent.push(Renamed { from: own(from), to: own(to), first: place.found.first_cluster, at });
    }

    /// Delete a file that is such an `a~`. Returns false if it is none. Then
    /// nothing has changed, and it is deleted with its history as any other.
    pub(in crate::fs::exfat) fn delete_renamed(&mut self, folder: u32, name: &str) -> Result<bool, FsError> {
        if self.versions.recent.is_empty() {
            return Ok(false);
        }
        let Some(at) = self.versions.recent.iter()
            .position(|file| file.to.0 == folder && file.to.1.eq_ignore_ascii_case(name)) else { return Ok(false) };
        let Renamed { from, first, at, .. } = self.versions.recent.remove(at);
        let recent = timestamps::changed_now(false).mtime.is_some_and(|(now, _)| now.abs_diff(at) <= SECONDS);
        let (Ok(old), Ok(new)) = (self.place(folder, name), self.place(from.0, &from.1)) else { return Ok(false) };
        let plain = |set: &[u8]| u16::from_le_bytes([set[4], set[5]]) & !u16::from(DOS_MASK) == 0;
        // Somebody else must not get to read what was in there.
        if !recent || first < 2 || old.found.first_cluster != first || new.found.first_cluster == first
            || !plain(old.set()) || !plain(new.set()) || old.set()[6..8] != new.set()[6..8] || mark_of(new.set()).0 != 0
        {
            return Ok(false);
        }
        let set = old.set().to_vec();
        let chain = (first, old.found.contiguous, old.found.data_length);
        let version = self.keeping(true, |fs| fs.begin_version(&set, chain, false));
        let mark = version.as_ref().map_or(mark_of(&set), |version| version.mark());
        if mark.0 == 0 {
            return Ok(false);
        }
        let marked = self.edit_entry(from.0, &from.1, |set| {
            set_mark(set, mark);
            Ok(())
        });
        // The new file has to be on the medium before the old one goes.
        let cleared = marked.and_then(|()| self.link_barrier()).and_then(|()| {
            // Both can be in one cluster.
            let mut old = self.place(folder, name)?;
            let cleared = self.clear(&mut old);
            self.changed(&[folder], cleared)
        });
        if let Err(e) = cleared {
            self.cancel_version(version);
            return Err(e);
        }
        self.dir_cache_remove(folder, name);
        match version {
            Some(version) => self.finish_version(version),
            None => self.free_chain(chain.0, chain.1, chain.2)?,
        }
        Ok(true)
    }
}
