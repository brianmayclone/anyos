//! Makes the changes of one flush complete or not there at all.
//!
//! The changed pages first go into a second file next to the database. Only
//! when that is on the disk with a matching checksum are they written over the
//! old ones. If the machine stops while that happens, the next open does it
//! again. If it stops before, the database has not been touched yet.

use alloc::string::String;
use alloc::vec::Vec;

use crate::syscall;
use crate::types::*;

const MAGIC: &[u8; 8] = b"ANYDBJ01";
/// Magic, sequence, pages in the journal, pages of the database, checksum
const HEAD: usize = 32;
/// Page number and content
const RECORD: usize = 4 + PAGE_SIZE;
/// Records that are written and read with one call
const STEP: usize = 64;
/// The file system calls cut longer names.
const LONGEST_PATH: usize = 256;

pub struct Journal {
    path: String,
    fd: u32,
    sequence: u32,
    /// The journal is complete, but the database has only a part of it.
    unfinished: bool,
}

/// A page and its new content
pub type Change<'a> = (u32, &'a [u8; PAGE_SIZE]);

fn io(text: &str) -> DbError {
    DbError::Io(String::from(text))
}

fn digest(mut sum: u64, bytes: &[u8]) -> u64 {
    for part in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..part.len()].copy_from_slice(part);
        sum = (sum ^ u64::from_le_bytes(word)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    sum
}

fn head(sequence: u32, pages: u32, total_pages: u32) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..8].copy_from_slice(MAGIC);
    head[8..12].copy_from_slice(&sequence.to_le_bytes());
    head[12..16].copy_from_slice(&pages.to_le_bytes());
    head[16..20].copy_from_slice(&total_pages.to_le_bytes());
    head
}

fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn write_all(fd: u32, bytes: &[u8]) -> DbResult<()> {
    let mut done = 0;
    while done < bytes.len() {
        match syscall::write(fd, &bytes[done..]) {
            0 | u32::MAX => return Err(io("Write failed")),
            n => done += n as usize,
        }
    }
    Ok(())
}

fn read_full(fd: u32, bytes: &mut [u8]) -> bool {
    let mut done = 0;
    while done < bytes.len() {
        match syscall::read(fd, &mut bytes[done..]) {
            0 | u32::MAX => return false,
            n => done += n as usize,
        }
    }
    true
}

fn page_offset(page: u32) -> DbResult<i32> {
    i32::try_from(page as u64 * PAGE_SIZE as u64).map_err(|_| io("Database too large"))
}

pub(crate) fn seek_page(fd: u32, page: u32) -> DbResult<()> {
    let offset = page_offset(page)?;
    if syscall::lseek(fd, offset, syscall::SEEK_SET) == u32::MAX {
        return Err(io("Seek failed"));
    }
    Ok(())
}

fn sync(fd: u32) -> DbResult<()> {
    if syscall::fsync(fd) == u32::MAX {
        return Err(io("fsync failed"));
    }
    Ok(())
}

/// Writes pages to their places in the database.
fn write_pages<'a>(db: u32, pages: impl Iterator<Item = Change<'a>>) -> DbResult<()> {
    let mut next = u32::MAX;
    for (page, data) in pages {
        if page != next {
            seek_page(db, page)?;
        }
        write_all(db, data)?;
        next = page + 1;
    }
    Ok(())
}

impl Journal {
    pub fn new(database: &str) -> Self {
        let mut path = String::from(database);
        path.push_str("-journal");
        Journal { path, fd: u32::MAX, sequence: 0, unfinished: false }
    }

    pub fn close(&mut self) {
        if self.fd != u32::MAX {
            syscall::close(self.fd);
            self.fd = u32::MAX;
        }
    }

    fn open(&mut self) -> DbResult<u32> {
        if self.fd == u32::MAX {
            if self.path.len() > LONGEST_PATH {
                return Err(io("Database path too long"));
            }
            self.fd = syscall::open(&self.path, syscall::O_WRITE | syscall::O_CREATE);
            if self.fd == u32::MAX {
                return Err(io("Cannot create the journal of the database"));
            }
        }
        Ok(self.fd)
    }

    /// Brings all pages into the database. After an error either nothing has
    /// changed or the journal is complete and the next open finishes the work.
    pub fn commit(&mut self, db: u32, changes: &[Change], total_pages: u32) -> DbResult<()> {
        if changes.is_empty() {
            return Ok(());
        }
        // Sequential writes skip seeks. Check the entire range before
        // making a journal that recovery could not replay.
        if total_pages == 0 || changes.iter().any(|(page, _)| *page >= total_pages) {
            return Err(io("Page outside database"));
        }
        page_offset(total_pages - 1)?;
        let fd = self.open()?;
        self.sequence = self.sequence.wrapping_add(1);
        let mut head = head(self.sequence, changes.len() as u32, total_pages);
        let mut sum = digest(0, &head);
        if syscall::lseek(fd, HEAD as i32, syscall::SEEK_SET) == u32::MAX {
            return Err(io("Seek failed"));
        }
        let mut buffer = Vec::with_capacity(RECORD * changes.len().min(STEP));
        for step in changes.chunks(STEP) {
            buffer.clear();
            for (page, data) in step {
                buffer.extend_from_slice(&page.to_le_bytes());
                buffer.extend_from_slice(*data);
            }
            sum = digest(sum, &buffer);
            write_all(fd, &buffer)?;
        }
        // The space must be there before the journal counts. A full disk then
        // leaves the database as it was.
        let old_pages = syscall::file_size(db) / PAGE_SIZE as u32;
        if total_pages > old_pages {
            write_pages(db, (old_pages..total_pages).map(|page| (page, &[0; PAGE_SIZE])))?;
        }
        head[24..32].copy_from_slice(&sum.to_le_bytes());
        if syscall::lseek(fd, 0, syscall::SEEK_SET) == u32::MAX {
            return Err(io("Seek failed"));
        }
        write_all(fd, &head)?;
        sync(fd)?;

        self.unfinished = true;
        write_pages(db, changes.iter().copied())?;
        sync(db)?;
        self.clear();
        Ok(())
    }

    /// The journal is done. That need not reach the disk at once, because
    /// writing the same pages again would change nothing.
    fn clear(&mut self) {
        self.unfinished = false;
        if self.fd != u32::MAX && syscall::lseek(self.fd, 0, syscall::SEEK_SET) != u32::MAX {
            let _ = write_all(self.fd, &[0; HEAD]);
        }
    }

    /// An error came in the middle of the last commit. The changes count, and
    /// `recover` finishes them.
    pub fn unfinished(&self) -> bool {
        self.unfinished
    }

    /// Takes away what belongs to an earlier database with the same name.
    pub fn discard(&mut self) -> DbResult<()> {
        let fd = syscall::open(&self.path, syscall::O_WRITE);
        if self.path.len() > LONGEST_PATH || fd == u32::MAX {
            return Ok(());
        }
        let cleared = write_all(fd, &[0; HEAD]).and_then(|_| sync(fd));
        syscall::close(fd);
        cleared
    }

    /// Finishes a flush that was cut off. Call it before reading the database.
    pub fn recover(&mut self, db: u32) -> DbResult<()> {
        if self.path.len() > LONGEST_PATH {
            return Ok(());
        }
        let Some(sum) = self.complete() else { return Ok(()) };
        // Another program may be in the middle of a flush. Then the journal
        // changes in a moment, and there is nothing to finish.
        for _ in 0..if self.unfinished { 0 } else { 10 } {
            syscall::sleep(20);
            if self.complete() != Some(sum) {
                return Ok(());
            }
        }
        let fd = self.open()?;
        let mut first = [0; HEAD];
        if syscall::lseek(fd, 0, syscall::SEEK_SET) == u32::MAX || !read_full(fd, &mut first) {
            return Err(io("Read failed"));
        }
        self.sequence = number(&first, 8);
        let mut record = alloc::vec![0; RECORD];
        for _ in 0..number(&first, 12) {
            if !read_full(fd, &mut record) {
                return Err(io("Read failed"));
            }
            seek_page(db, number(&record, 0))?;
            write_all(db, &record[4..])?;
        }
        sync(db)?;
        self.clear();
        syscall::log(b"[libdb] finished an interrupted change of a database\n");
        Ok(())
    }

    /// The checksum of a journal that is complete.
    fn complete(&self) -> Option<u64> {
        let fd = syscall::open(&self.path, 0);
        if fd == u32::MAX {
            return None;
        }
        let sum = Self::check(fd);
        syscall::close(fd);
        sum
    }

    fn check(fd: u32) -> Option<u64> {
        let size = syscall::file_size(fd) as usize;
        let mut head = [0; HEAD];
        if size < HEAD || !read_full(fd, &mut head) || &head[..8] != MAGIC {
            return None;
        }
        let expected = u64::from_le_bytes(head[24..32].try_into().ok()?);
        head[24..32].fill(0);
        let pages = number(&head, 12) as usize;
        if pages == 0 || pages > (size - HEAD) / RECORD {
            return None;
        }
        let mut sum = digest(0, &head);
        let mut buffer = alloc::vec![0; RECORD * pages.min(STEP)];
        let mut left = pages;
        while left > 0 {
            let part = &mut buffer[..RECORD * left.min(STEP)];
            if !read_full(fd, part) {
                return None;
            }
            sum = digest(sum, part);
            left -= left.min(STEP);
        }
        (sum == expected).then_some(sum)
    }
}
