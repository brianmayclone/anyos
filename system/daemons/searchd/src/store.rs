//! The private folder with the index.
//!
//! `index-N` are finished ones, the largest number counts. The one before
//! stays for programs that still read it.

use crate::pace::Pace;
use anyos_std::{format, fs, println, String, Vec};
use libsearch::{build::Builder, format::{Index, Sink}, place};
use index_file::FileSource;

#[path = "../../../../libs/libsearch/src/file.rs"]
mod index_file;

pub struct Store {
    folder: String,
    /// Open as long as this program runs. A second session of the same user
    /// shares the index and must not write it, too.
    _lock: u32,
}

struct FileSink {
    fd: u32,
    pace: Pace,
}

impl Sink for FileSink {
    fn write(&mut self, data: &[u8]) -> bool {
        // Small enough that nobody waits long for the drive.
        for part in data.chunks(32 << 10) {
            if fs::write(self.fd, part) != part.len() as u32 {
                return false;
            }
            self.pace.rest();
        }
        true
    }
}

impl Store {
    pub fn open(home: &str) -> Option<Self> {
        let folder = place::folder(home);
        fs::mkdir(&folder);
        // Names and words of files are as private as the files.
        let mut stat = [0u32; 7];
        let private = fs::chmod_unix(&folder, 0o700) == 0
            && fs::lstat(&folder, &mut stat) == 0
            && stat[0] == 1
            && stat[2] & 1 == 0;
        if !private {
            return None;
        }
        let lock = place::join(&folder, "lock");
        if fs::write_bytes(&lock, b"").is_err() {
            return None;
        }
        let lock = fs::open(&lock, fs::O_EXLOCK);
        (lock != u32::MAX).then_some(Store { folder, _lock: lock })
    }

    /// Remove what a crash left behind, and a damaged index.
    pub fn check(&self) {
        let mut pace = Pace::new();
        if let Some(index) = self.current() {
            if !index.is_whole(|| pace.rest()) {
                println!("searchd: the index is damaged and will be made again");
                self.remove(|_| true);
            }
        }
        fs::unlink(&self.path("new"));
        // A file that stopped this program is left out from now on.
        if let Ok(file) = fs::read_to_string(&self.path("reading")) {
            let mut skipped = fs::read_to_string(&self.path("skipped")).unwrap_or_default();
            skipped.push_str(&file);
            skipped.push('\n');
            self.write_private("skipped", skipped.as_bytes());
            self.finished_reading();
        }
    }

    pub fn current(&self) -> Option<Index<FileSource>> {
        index_file::newest(&self.folder)
    }

    pub fn save(&self, builder: Builder, old: Option<&Index<FileSource>>) -> bool {
        let new = self.path("new");
        self.write_private("new", b"");
        let fd = fs::open(&new, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
        if fd == u32::MAX {
            return false;
        }
        let mut sink = FileSink { fd, pace: Pace::new() };
        let written = builder.finish(old, &mut sink);
        fs::close(fd);
        let last = self.generations().into_iter().max().unwrap_or(0);
        if !written || fs::rename(&new, &self.path(&format!("index-{}", last + 1))) != 0 {
            fs::unlink(&new);
            return false;
        }
        self.remove(|n| n < last);
        true
    }

    /// Remember which file is being read, in case it stops this program.
    pub fn reading(&self, path: &str) {
        self.write_private("reading", path.as_bytes());
    }

    pub fn finished_reading(&self) {
        fs::unlink(&self.path("reading"));
    }

    pub fn skipped(&self) -> Vec<String> {
        fs::read_to_string(&self.path("skipped")).map(|s| s.lines().map(String::from).collect()).unwrap_or_default()
    }

    fn write_private(&self, name: &str, data: &[u8]) {
        let path = self.path(name);
        if fs::write_bytes(&path, data).is_ok() {
            fs::chmod_unix(&path, 0o600);
        }
    }

    fn generations(&self) -> Vec<u32> {
        fs::read_dir(&self.folder).map(|d| d.filter_map(|e| place::generation(&e.name)).collect()).unwrap_or_default()
    }

    fn remove(&self, which: impl Fn(u32) -> bool) {
        for n in self.generations() {
            if which(n) {
                fs::unlink(&self.path(&format!("index-{n}")));
            }
        }
    }

    fn path(&self, name: &str) -> String {
        place::join(&self.folder, name)
    }
}
