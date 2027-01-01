//! One file with keys. A part of its pages is in memory, changes too until
//! they are written together.
//!
//! No file is read or written under `state`, which every reader needs. `gate`
//! belongs to one change at a time, `writing` to one commit.
use super::{frames::Frames, writer::resize};
use crate::fs::file::{FileDescriptor, FileFlags};
use crate::fs::vfs;
use crate::sync::mutex::{Mutex, MutexGuard};
use alloc::{boxed::Box, string::String, vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use libregstore::{commit_of, Answer, Batch, Bytes, Error, Hive, No, Store, PAGE};

/// Errors of Windows
pub(super) const DAMAGED: u32 = 1015;
const IO: u32 = 1016;
const PAGE64: u64 = PAGE as u64;
/// Largest size of a file: 2 GiB
const MOST: u32 = 1 << 19;
/// Pages by which a file grows
const STEP: u32 = 256;
/// Pages that are written at once
const RUN: usize = 16;
/// `Store::number`: when all old files were taken over, 0 before that
const COMPLETE: usize = 2;
/// `Store::number`: which table of capital letters the names were made with,
/// `wxe_uppercase` in libwxecore. A table with other letters gets another
/// number and has to rename the keys first.
const LETTERS: usize = 3;
const LETTERS_NOW: u64 = 1;
/// `Store::number`: 1 when `HKLM\SYSTEM` is one key for all programs, see `merge`
const ONE_SYSTEM: usize = 4;

pub(super) struct State {
    hive: Hive<Frames>,
    /// Counts commits. A page read before one can be out of date after it.
    commits: u64,
}
pub(super) struct Disk {
    file: FileDescriptor,
    path: String,
    state: Mutex<State>,
    gate: Mutex<()>,
    writing: Mutex<()>,
    /// There are changes that no commit has begun with.
    waiting: AtomicBool,
    /// Error of the last commit, 0 if there was none
    result: AtomicU32,
    /// A page was damaged.
    damaged: AtomicBool,
}
/// While it exists, no change is under way and nobody holds a lock of it.
pub(super) struct Quiet<'a> {
    _state: MutexGuard<'a, State>,
    _gate: MutexGuard<'a, ()>,
}

pub(super) fn code(no: No) -> u32 {
    match no {
        No::Entry => 2,
        No::Path => 3,
        No::Exists => 183,
        No::NotEmpty => 145,
        No::Name => 123,
    }
}
fn error(e: Error) -> u32 {
    match e {
        Error::Full => 1450,
        Error::Space => 112,
        Error::TooLong => 87,
        Error::Missing(_) | Error::Damaged => DAMAGED,
    }
}

fn failure(e: vfs::FsError) -> u32 { if matches!(e, vfs::FsError::NoSpace) { 112 } else { IO } }

fn read_page(file: FileDescriptor, number: u32) -> Result<Box<Bytes>, u32> {
    let mut page = Box::new([0u8; PAGE]);
    let mut done = 0;
    while done < PAGE {
        match vfs::read_at(file, u64::from(number) * PAGE64 + done as u64, &mut page[done..]) {
            Ok(0) => return Err(DAMAGED),
            Ok(n) => done += n,
            Err(_) => return Err(IO),
        }
    }
    Ok(page)
}

impl Disk {
    /// Opens the file, or makes it. The second result tells that nothing was
    /// taken over yet: the file is new, or that was interrupted.
    pub(super) fn open(path: &str, limit: usize) -> Result<(Self, bool), u32> {
        let flags = FileFlags { read: true, write: true, ..FileFlags::READ_ONLY };
        let present = vfs::open_registry(path, flags);
        let file = match present {
            Ok(file) => match Self::present(file, limit) {
                Ok(Some(hive)) => return Ok((Self::with(file, path, hive), false)),
                // Take over from the beginning.
                Ok(None) => file,
                Err(e) => {
                    let _ = vfs::close(file);
                    return Err(e);
                }
            },
            Err(vfs::FsError::NotFound) => {
                let file = vfs::open_registry(path, FileFlags { create: true, ..flags }).map_err(failure)?;
                if let Err(e) = super::writer::private(path, false) {
                    let _ = vfs::close(file);
                    return Err(e);
                }
                file
            }
            Err(_) => return Err(IO),
        };
        let fresh = resize(path, 0)
            .and_then(|_| resize(path, u64::from(STEP) * PAGE64))
            .map_err(failure)
            .and_then(|_| Store::create(Frames, limit, STEP).map_err(error));
        match fresh {
            Ok(store) => Ok((Self::with(file, path, Hive::create(store)), true)),
            Err(e) => {
                let _ = vfs::close(file);
                Err(e)
            }
        }
    }
    fn with(file: FileDescriptor, path: &str, hive: Hive<Frames>) -> Self {
        Self {
            file,
            path: path.into(),
            state: Mutex::new(State { hive, commits: 0 }),
            gate: Mutex::new(()),
            writing: Mutex::new(()),
            waiting: AtomicBool::new(false),
            result: AtomicU32::new(0),
            damaged: AtomicBool::new(false),
        }
    }
    /// `None` if the file never became complete
    fn present(file: FileDescriptor, limit: usize) -> Result<Option<Hive<Frames>>, u32> {
        let size = vfs::fstat(file).map_err(|_| IO)?.1;
        if size < 2 * PAGE64 {
            return Ok(None);
        }
        // One head that can be read is enough.
        let (heads, unread) = match (read_page(file, 0), read_page(file, 1)) {
            (Ok(a), Ok(b)) => ([a, b], false),
            (Ok(a), Err(_)) => ([a, Box::new([0; PAGE])], true),
            (Err(_), Ok(b)) => ([Box::new([0; PAGE]), b], true),
            (Err(e), Err(_)) => return Err(e),
        };
        if commit_of(&heads[0], 0) == 0 && commit_of(&heads[1], 1) == 0 {
            // Either the first commit did not end, then nothing is lost, or
            // both heads are damaged. Such a file is not written over.
            // The first commit writes one head, the other one is empty then.
            if heads.iter().all(|head| head.iter().any(|byte| *byte != 0)) {
                return Err(DAMAGED);
            }
            for number in libregstore::HEADS..(size / PAGE64).min(MOST.into()) as u32 {
                if unread || commit_of(&*read_page(file, number)?, number) > 1 {
                    return Err(DAMAGED);
                }
            }
            return Ok(None);
        }
        let store = Store::open(Frames, limit, (size / PAGE64).min(MOST.into()) as u32, [&heads[0], &heads[1]]).map_err(error)?;
        if store.number(COMPLETE) == 0 {
            return Ok(None);
        }
        if store.number(LETTERS) != LETTERS_NOW {
            crate::serial_println!("wxe registry: the names are those of another version");
            return Err(DAMAGED);
        }
        Hive::open(store).map(Some).map_err(error)
    }
    pub(super) fn complete(&self) -> Result<(), u32> {
        {
            let store = &mut self.state.lock().hive.store;
            store.set_number(LETTERS, LETTERS_NOW);
            store.set_number(COMPLETE, crate::syscall::windows::filetime_now().max(1));
        }
        self.commit()
    }
    pub(super) fn merged(&self) -> bool { self.state.lock().hive.store.number(ONE_SYSTEM) != 0 }
    pub(super) fn set_merged(&self) -> Result<(), u32> {
        self.state.lock().hive.store.set_number(ONE_SYSTEM, 1);
        self.commit()
    }
    pub(super) fn completed(&self) -> u64 { self.state.lock().hive.store.number(COMPLETE) }
    /// Later changes of old files count from now on.
    pub(super) fn reported(&self) {
        self.state.lock().hive.store.set_number(COMPLETE, crate::syscall::windows::filetime_now().max(1));
        self.waiting.store(true, Ordering::Release);
    }
    pub(super) fn waits(&self) -> bool { self.waiting.load(Ordering::Acquire) }
    /// What the last commit gave
    pub(super) fn result(&self) -> Result<(), u32> {
        match self.result.load(Ordering::Acquire) {
            0 => Ok(()),
            e => Err(e),
        }
    }
    pub(super) fn quiet(&self) -> Option<Quiet<'_>> {
        let gate = self.gate.try_lock()?;
        Some(Quiet { _state: self.state.try_lock()?, _gate: gate })
    }
    /// Pages of the file in use
    pub(super) fn size(&self) -> u32 { self.state.lock().hive.store.size() }
    /// Pages in memory
    pub(super) fn pages(&self) -> usize { self.state.lock().hive.store.pages() }
    pub(super) fn shrink(&self, most: usize) { self.state.lock().hive.store.shrink(most) }

    fn load(&self, number: u32, seen: u64) -> Result<(), u32> {
        let page = read_page(self.file, number)?;
        let mut state = self.state.lock();
        // The page may have been written anew meanwhile. The caller asks again.
        if state.commits != seen {
            return Ok(());
        }
        state.hive.store.supply(number, &page).map_err(error)
    }
    fn run<T>(&self, f: impl FnMut(&mut Hive<Frames>) -> Answer<T>) -> Result<T, u32> {
        let result = self.run_all(f);
        if matches!(result, Err(DAMAGED)) && !self.damaged.swap(true, Ordering::Relaxed) {
            crate::serial_println!("wxe registry: {} is damaged", self.path);
        }
        result
    }
    pub(super) fn damaged(&self) -> bool { self.damaged.load(Ordering::Relaxed) }
    /// `f` runs again after each page that it needed from the disk.
    fn run_all<T>(&self, mut f: impl FnMut(&mut Hive<Frames>) -> Answer<T>) -> Result<T, u32> {
        // With too little memory for all pages of `f`, each one that comes
        // drives out another one that is needed.
        const AGAIN: u8 = 8;
        let mut loaded = alloc::collections::BTreeMap::new();
        loop {
            let (number, seen) = {
                let mut state = self.state.lock();
                match f(&mut state.hive) {
                    Ok(answer) => return answer.map_err(code),
                    Err(Error::Missing(number)) => (number, state.commits),
                    Err(e) => return Err(error(e)),
                }
            };
            let times = loaded.entry(number).or_insert(0u8);
            *times += 1;
            if *times > AGAIN {
                return Err(1450);
            }
            self.load(number, seen)?;
        }
    }
    pub(super) fn read<T>(&self, mut f: impl FnMut(&Hive<Frames>) -> Answer<T>) -> Result<T, u32> {
        self.run(|hive| f(hive))
    }

    /// Makes the file longer before a change could need that. What a program
    /// was told to be stored must not fail later because the disk is full.
    /// Without more place the store itself refuses all but removals.
    fn grow(&self, bytes: usize) -> Result<(), u32> {
        self.run(|hive| hive.store.load_map().map(Ok))?;
        let most = {
            let state = self.state.lock();
            if state.hive.fits(bytes) {
                return Ok(());
            }
            state.hive.store.most()
        };
        let data = (bytes / PAGE) as u32;
        for step in [STEP, STEP / 4, STEP / 16] {
            let more = (most + step + data).min(MOST);
            if more > most && resize(&self.path, u64::from(more) * PAGE64).is_ok() {
                self.state.lock().hive.store.set_most(more);
                break;
            }
        }
        Ok(())
    }

    /// A change with this much data. It is visible at once. `write` brings
    /// waiting changes to the disk when there is no room for more.
    pub(super) fn change<T>(
        &self, bytes: usize, write: impl Fn() -> Result<(), u32>, mut f: impl FnMut(&mut Hive<Frames>) -> Answer<T>,
    ) -> Result<T, u32> {
        for _ in 0..64 {
            {
                let _change = self.gate.lock();
                if self.state.lock().hive.room(bytes) {
                    self.grow(bytes)?;
                    let result = self.run(&mut f);
                    if self.state.lock().hive.store.changed() {
                        self.waiting.store(true, Ordering::Release);
                    }
                    // A commit gives back the pages of what was removed, and
                    // the memory of what waits.
                    if !matches!(result, Err(112 | 1450)) || !self.waits() {
                        return result;
                    }
                }
            }
            write()?;
        }
        Err(1450)
    }

    /// Writes everything that was changed before this call.
    pub(super) fn commit(&self) -> Result<(), u32> {
        let result = self.commit_all();
        self.result.store(result.err().unwrap_or(0), Ordering::Release);
        result
    }
    fn commit_all(&self) -> Result<(), u32> {
        let _one = self.writing.lock();
        let batch = {
            let _change = self.gate.lock();
            self.waiting.store(false, Ordering::Release);
            match self.run(|hive| hive.store.begin().map(Ok)) {
                Ok(Some(batch)) => batch,
                Ok(None) => return Ok(()),
                Err(e) => {
                    self.waiting.store(true, Ordering::Release);
                    return Err(e);
                }
            }
        };
        let written = self.write(&batch);
        if written.is_err() {
            // `begin` returns the same batch again.
            self.waiting.store(true, Ordering::Release);
            return written;
        }
        let mut state = self.state.lock();
        state.hive.store.finish(&batch);
        state.commits += 1;
        // After an error, changes since then are not in this batch.
        if state.hive.store.changed() {
            self.waiting.store(true, Ordering::Release);
        }
        Ok(())
    }
    fn write(&self, batch: &Batch) -> Result<(), u32> {
        let put = |at: u64, mut bytes: &[u8]| {
            let mut at = at;
            while !bytes.is_empty() {
                match vfs::write_at(self.file, at, bytes) {
                    Ok(0) => return Err(IO),
                    Ok(n) => (at, bytes) = (at + n as u64, &bytes[n..]),
                    Err(e) => return Err(failure(e)),
                }
            }
            Ok(())
        };
        let mut buffer = vec![0u8; RUN * PAGE];
        let mut pages = &batch.pages[..];
        while let Some(&first) = pages.first() {
            let n = pages.iter().take(RUN).enumerate().take_while(|(i, p)| **p == first + *i as u32).count();
            {
                let state = self.state.lock();
                for (i, out) in buffer.chunks_exact_mut(PAGE).take(n).enumerate() {
                    out.copy_from_slice(state.hive.store.outgoing(first + i as u32).map_err(error)?);
                }
            }
            put(u64::from(first) * PAGE64, &buffer[..n * PAGE])?;
            pages = &pages[n..];
        }
        vfs::fdatasync(self.file).map_err(failure)?;
        put(u64::from(batch.slot) * PAGE64, &batch.head[..])?;
        vfs::fdatasync(self.file).map_err(failure)
    }
}
impl Drop for Disk {
    fn drop(&mut self) { let _ = vfs::close(self.file); }
}
