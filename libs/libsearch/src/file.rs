//! The index as a file of anyOS. Not part of the crate, which knows no
//! system calls: `searchd` and the quick search include this file.

use anyos_std::{format, fs};
use libsearch::{format::{Index, Source}, place};

pub struct FileSource {
    fd: u32,
    length: u32,
}

impl Source for FileSource {
    fn len(&self) -> u32 {
        self.length
    }

    fn read(&self, offset: u32, buf: &mut [u8]) -> bool {
        if fs::lseek64(self.fd, i64::from(offset), 0) != Some(u64::from(offset)) {
            return false;
        }
        let mut done = 0;
        while done < buf.len() {
            let n = fs::read(self.fd, &mut buf[done..]);
            if n == 0 || n == u32::MAX {
                return false;
            }
            done += n as usize;
        }
        true
    }
}

impl Drop for FileSource {
    fn drop(&mut self) {
        fs::close(self.fd);
    }
}

/// The latest index in this folder.
pub fn newest(folder: &str) -> Option<Index<FileSource>> {
    let number = fs::read_dir(folder).ok()?.filter_map(|e| place::generation(&e.name)).max()?;
    let fd = fs::open(&place::join(folder, &format!("index-{number}")), 0);
    if fd == u32::MAX {
        return None;
    }
    let mut stat = [0u32; 4];
    let known = fs::fstat(fd, &mut stat) == 0;
    // Closes the file in every case.
    let source = FileSource { fd, length: stat[1] };
    if known { Index::open(source) } else { None }
}
