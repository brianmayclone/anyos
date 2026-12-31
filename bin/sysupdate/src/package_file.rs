// SPDX-License-Identifier: MIT
//! A downloaded archive. The ones for graphics cards have a gigabyte and hold
//! several, so they are read and unpacked piece by piece.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs::{self, Read, Write};
use libcab::stream;
use libtls::crypto::sha256::Sha256;

const PIECE: usize = 1 << 20;

/// An open file with the last piece that was read
struct Archive {
    file: fs::File,
    size: u64,
    start: u64,
    piece: Vec<u8>,
}
impl Archive {
    fn open(path: &str) -> Option<Self> {
        let size = fs::full_size(path, u32::MAX);
        Some(Self { file: fs::File::open(path).ok()?, size, start: 0, piece: Vec::new() })
    }
    fn load(&mut self, at: u64) -> Option<()> {
        self.piece.clear();
        self.start = at;
        fs::lseek64(self.file.fd(), at as i64, fs::SEEK_SET)?;
        self.piece.resize(PIECE.min(self.size.checked_sub(at)? as usize), 0);
        let mut done = 0;
        while done < self.piece.len() {
            match self.file.read(&mut self.piece[done..]).ok()? {
                0 => return None,
                n => done += n,
            }
        }
        Some(())
    }
    fn read(&mut self, mut at: u64, mut to: &mut [u8]) -> Option<()> {
        while !to.is_empty() {
            if at < self.start || at >= self.start + self.piece.len() as u64 {
                self.load(at)?;
            }
            let have = self.piece.get((at - self.start) as usize..).filter(|h| !h.is_empty())?;
            let n = have.len().min(to.len());
            to[..n].copy_from_slice(&have[..n]);
            (at, to) = (at + n as u64, &mut to[n..]);
        }
        Some(())
    }
}

pub fn sha256(path: &str) -> Option<[u8; 32]> {
    let mut file = fs::File::open(path).ok()?;
    let mut sum = Sha256::new();
    let mut piece = vec![0; PIECE];
    loop {
        match file.read(&mut piece).ok()? {
            0 => return Some(sum.finalize()),
            n => sum.update(&piece[..n]),
        }
    }
}

/// Space that the files of an archive need
pub fn needed(path: &str) -> Option<u64> {
    let mut archive = Archive::open(path)?;
    stream::needed(archive.size, &mut |at, to| archive.read(at, to))
}

pub fn unpack(path: &str, folder: &str) -> Option<()> {
    let mut archive = Archive::open(path)?;
    let mut open: Option<fs::File> = None;
    stream::unpack(archive.size, &mut |at, to| archive.read(at, to), &mut |file, data| {
        if data.is_empty() {
            if let Some(last) = open.take() {
                last.finish().ok()?;
            }
            // Create the folders on the way.
            for (i, _) in file.name.match_indices('/') {
                fs::mkdir(&format!("{folder}/{}", &file.name[..i]));
            }
            let path: String = format!("{folder}/{}", file.name);
            open = Some(fs::File::create(&path).ok()?);
            return Some(());
        }
        open.as_mut()?.write_all(data).ok()
    })?;
    open.map_or(Some(()), |last| last.finish().ok())
}
