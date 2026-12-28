//! A program that lies in a folder of the user, as an archive leaves it.
use crate::install::Progress;
use anyos_std::{format, fs, Box, String, Vec};
use core::cell::RefCell;
use libdmg::folder::{self, Item};
use libdmg::{Error, Kind, Source, Volume};


/// More files than any program has.
const FILES: usize = 1 << 20;

/// All files one after the other. One of them is open at a time.
struct Files {
    /// Start and path of each file that has content.
    list: Vec<(u64, String)>,
    len: u64,
    open: RefCell<Option<(usize, u32)>>,
}

impl Files {
    fn part(&self, index: usize, at: u64, buf: &mut [u8]) -> libdmg::Result<()> {
        let mut open = self.open.borrow_mut();
        let fd = match *open {
            Some((i, fd)) if i == index => fd,
            old => {
                if let Some((_, fd)) = old {
                    fs::close(fd);
                }
                *open = None;
                let fd = fs::open(&self.list[index].1, 0);
                if fd == u32::MAX {
                    return Err(Error::Io);
                }
                *open = Some((index, fd));
                fd
            }
        };
        if fs::lseek64(fd, at as i64, fs::SEEK_SET) != Some(at) {
            return Err(Error::Io);
        }
        let mut done = 0;
        while done < buf.len() {
            match fs::read(fd, &mut buf[done..]) {
                0 | u32::MAX => return Err(Error::Io),
                n => done += n as usize,
            }
        }
        Ok(())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        if let Some((_, fd)) = self.open.borrow_mut().take() {
            fs::close(fd);
        }
    }
}

impl Source for Files {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, mut at: u64, mut buf: &mut [u8]) -> libdmg::Result<()> {
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(Error::Truncated);
        }
        while !buf.is_empty() {
            let index = self.list.partition_point(|(start, _)| *start <= at).checked_sub(1).ok_or(Error::Truncated)?;
            let start = self.list[index].0;
            let end = self.list.get(index + 1).map_or(self.len, |next| next.0);
            let (now, rest) = buf.split_at_mut((end - at).min(buf.len() as u64) as usize);
            self.part(index, at - start, now)?;
            at += now.len() as u64;
            buf = rest;
        }
        Ok(())
    }
}

/// Whether this is the folder of a macOS program.
pub fn is(path: &str) -> bool {
    path.trim_end_matches('/').ends_with(".app") && fs::stat(&format!("{}/Contents/Info.plist", path), &mut [0; 7]) == 0
}

pub fn open(path: &str, progress: &Progress) -> Result<Volume, String> {
    let path = path.trim_end_matches('/');
    let name = path.rsplit('/').next().unwrap_or(path);
    let failed = |path: &str| format!("{}: cannot open the file", path);
    let mut items = Vec::from([Item { path: name.into(), kind: Kind::Folder, size: 0, executable: false, target: String::new() }]);
    let (mut list, mut len) = (Vec::new(), 0u64);
    let mut folders = Vec::from([(String::from(path), String::from(name))]);
    while let Some((folder, below)) = folders.pop() {
        progress.check()?;
        for entry in fs::read_dir(&folder).map_err(|_| failed(&folder))? {
            if matches!(entry.name.as_str(), "." | "..") {
                continue;
            }
            let (full, below) = (format!("{}/{}", folder, entry.name), format!("{}/{}", below, entry.name));
            let (mut kind, mut target, mut stat) = (Kind::File, String::new(), [0u32; 7]);
            if fs::lstat(&full, &mut stat) != 0 || items.len() == FILES {
                return Err(failed(&full));
            }
            let mut size = 0;
            if stat[2] & 1 != 0 {
                let mut buf = [0u8; 1024];
                let n = fs::readlink(&full, &mut buf) as usize;
                target = buf.get(..n).and_then(|t| core::str::from_utf8(t).ok()).ok_or_else(|| failed(&full))?.into();
                kind = Kind::Link;
            } else if stat[0] == 1 {
                kind = Kind::Folder;
                folders.push((full.clone(), below.clone()));
            } else {
                size = fs::full_size(&full, stat[1]);
                if size != 0 {
                    list.push((len, full));
                    len += size;
                }
            }
            // An archive may have lost the mark of a program.
            let executable = kind == Kind::File && (stat[5] & 0x111 != 0 || below.contains("/Contents/MacOS/"));
            items.push(Item { path: below, kind, size, executable, target });
        }
    }
    folder::open(&items, Box::new(Files { list, len, open: RefCell::new(None) })).map_err(|e| format!("{}", e))
}
