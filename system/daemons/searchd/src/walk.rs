//! One look at all files of the user. Only new and changed ones are read.

use crate::{pace::Pace, read, store::Store};
use alloc::collections::BTreeMap;
use anyos_std::{fs, println, String, Vec};
use libsearch::{build::Builder, format::State, kind::{self, Content, Kind}, place};

extern crate alloc;

const MOST_FILES: usize = 200_000;
const DEEPEST: usize = 24;
/// Memory for new words before they are written
const WORDS_IN_MEMORY: usize = 6 << 20;

#[derive(PartialEq)]
pub enum Done {
    Complete,
    /// Some files still wait to be read.
    MoreToRead,
}

pub fn round(home: &str, store: &Store) -> Done {
    let mut pace = Pace::new();
    let old = store.current();
    let known: BTreeMap<&str, u32> =
        old.iter().flat_map(|o| (0..o.records.len()).map(move |i| (o.path(i), i as u32))).collect();
    pace.rest();
    let mounts = mounts();
    let skipped = store.skipped();
    let mut new = Builder::default();
    let mut same = 0;
    let (mut waiting, mut read) = (false, 0);
    let mut folders: Vec<(String, usize)> = Vec::from([(String::from(home), 0)]);

    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let mut entries: Vec<_> = entries.collect();
        pace.rest();
        if entries.iter().any(|e| place::LEAVE_OUT.contains(&e.name.as_str())) {
            continue;
        }
        // The same order every time keeps the index small.
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in &entries {
            let is_folder = entry.is_dir();
            if new.files() >= MOST_FILES
                || !(is_folder || entry.is_file())
                || !place::belongs(home, &folder, &entry.name, is_folder)
            {
                continue;
            }
            let path = place::join(&folder, &entry.name);
            // Other drives and network folders are not the home of the user.
            if path.len() > 255 || mounts.iter().any(|m| *m == path) {
                continue;
            }
            let mut stat = [0u32; 7];
            if fs::lstat(&path, &mut stat) != 0 {
                continue;
            }
            let (size, time) = (if is_folder { 0 } else { entry.size }, stat[6]);
            // A link leads anywhere, also to files of others.
            let link = entry.is_symlink || stat[2] & 1 != 0;
            let (kind, content) = match is_folder {
                true => (Kind::Folder, Content::None),
                false => kind::of(&entry.name),
            };
            let content = if link || read::too_large(content, size) || skipped.contains(&path) { Content::None } else { content };
            if is_folder && !link && depth < DEEPEST && !place::is_bundle(&entry.name) {
                folders.push((path.clone(), depth + 1));
            }
            let before = known.get(path.as_str()).copied();
            let record = before.and_then(|n| Some(&old.as_ref()?.records[n as usize]));
            let unchanged = record.filter(|r| (r.size, r.time, r.kind) == (size, time, kind as u8));
            let state = match unchanged {
                Some(r) => r.state,
                None if content == Content::None || size == 0 => State::Name,
                None => State::Waiting,
            };
            let Some(number) = new.add(&path, size, time, kind as u8, state) else { continue };
            if state == State::Waiting {
                if new.memory() < WORDS_IN_MEMORY {
                    let words = read::words(&path, content, store, &mut pace);
                    new.add_words(number, words);
                    read += 1;
                } else {
                    waiting = true;
                }
            } else if let (Some(_), Some(before)) = (unchanged, before) {
                new.keep(number, before);
                same += 1;
            }
            pace.rest();
        }
    }

    let total = new.files();
    if old.as_ref().is_some_and(|o| o.records.len() == total && same == total) {
        return Done::Complete;
    }
    if !store.save(new, old.as_ref()) {
        println!("searchd: could not write the index");
        return Done::Complete;
    }
    // No names of files here: everybody can read the log.
    println!("searchd: {} entries, {} files read", total, read);
    if waiting { Done::MoreToRead } else { Done::Complete }
}

/// Folders where another file system starts.
fn mounts() -> Vec<String> {
    let mut buf = alloc::vec![0u8; 16 << 10];
    let n = fs::list_mounts(&mut buf) as usize;
    let text = buf.get(..n).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    text.lines().filter_map(|l| l.split('\t').next()).map(String::from).collect()
}
