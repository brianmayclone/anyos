//! Swap file registry and slot allocator. The pager in `memory::pager`
//! owns live slots and handles reclaim and fault-in.

use crate::fs::file::{FileFlags, FileType};
use crate::memory::FRAME_SIZE;
use crate::sync::mutex::Mutex;
use crate::sync::spinlock::Spinlock;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Pages read from and written to swap since the start
static MOVED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub fn moved_pages() -> (u64, u64) {
    (MOVED[0].load(Ordering::Relaxed), MOVED[1].load(Ordering::Relaxed))
}

const MAX_SWAP_AREAS: usize = 8;
const PAGE_SIZE: u64 = FRAME_SIZE as u64;
const MAX_SWAP_FILE_BYTES: u64 = i32::MAX as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwapError {
    Invalid,
    NotFound,
    AlreadyEnabled,
    TooManyAreas,
    NotRegular,
    TooSmall,
    TooLarge,
    OpenFailed,
    Io,
    Busy,
    NoSpace,
    BadSlot,
}

#[derive(Debug, Clone, Copy)]
pub struct SwapStats {
    pub areas: u32,
    pub total_pages: u64,
    pub free_pages: u64,
    pub used_pages: u64,
}

/// Stable identifier for a swap page.
///
/// Upper 16 bits: swap area index. Lower 32 bits: page index inside that file.
/// Page index 0 is reserved so future on-disk metadata / Linux mkswap headers
/// are never overwritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwapSlot(u64);

impl SwapSlot {
    fn new(area: u16, page: u32) -> Self {
        Self(((area as u64) << 32) | page as u64)
    }

    fn area(self) -> usize {
        ((self.0 >> 32) & 0xffff) as usize
    }

    fn page(self) -> u32 {
        self.0 as u32
    }
}

#[derive(Clone)]
enum Backing {
    File(u32),
    Private(Arc<crate::fs::exfat::SwapExtent>),
}

struct SwapArea {
    path: String,
    backing: Backing,
    total_slots: u32,
    free_slots: u32,
    next_slot: u32,
    slots: Vec<u8>,
}

// A slot is unreadable until its first complete write. Cloned images can
// have concurrent readers. READY + n holds n active reads, preventing reuse
// of their backing extent, even on an I/O failure.
const FREE: u8 = 0;
const RESERVED: u8 = 1;
const WRITING: u8 = 2;
const READY: u8 = 3;

impl SwapArea {
    fn begin(&mut self, page: u32, write: bool) -> Result<(), SwapError> {
        if page == 0 {
            return Err(SwapError::BadSlot);
        }
        let state = self
            .slots
            .get_mut(page as usize)
            .ok_or(SwapError::BadSlot)?;
        if write && *state == RESERVED {
            *state = WRITING;
        } else if !write && *state >= READY {
            *state = state.checked_add(1).ok_or(SwapError::Busy)?;
        } else {
            return Err(SwapError::BadSlot);
        }
        Ok(())
    }

    fn finish(&mut self, page: u32, success: bool) {
        let state = &mut self.slots[page as usize];
        *state = if *state == WRITING {
            if success {
                READY
            } else {
                RESERVED
            }
        } else {
            *state - 1
        };
    }

    fn release(&mut self, page: u32) -> Result<(), SwapError> {
        if page == 0 {
            return Err(SwapError::BadSlot);
        }
        let state = self
            .slots
            .get_mut(page as usize)
            .ok_or(SwapError::BadSlot)?;
        match *state {
            FREE => return Err(SwapError::BadSlot),
            RESERVED | READY => (),
            _ => return Err(SwapError::Busy),
        }
        *state = FREE;
        self.free_slots += 1;
        Ok(())
    }
}

static SWAP_AREAS: Spinlock<[Option<SwapArea>; MAX_SWAP_AREAS]> =
    Spinlock::new([const { None }; MAX_SWAP_AREAS]);
static CONFIG_LOCK: Mutex<()> = Mutex::new(());

/// Native boot configuration. Linux swapon flags never request file creation.
pub fn swapon_private(path: &str, size_mb: u32) -> Result<(), SwapError> {
    use crate::fs::vfs::{self, FsError};
    if !path.starts_with('/')
        || !(8..=2047).contains(&size_mb)
        || !crate::task::scheduler::current_thread_is_root()
    {
        return Err(SwapError::Invalid);
    }
    let bytes = u64::from(size_mb) << 20;
    register(path, bytes, || match vfs::reserve_swap(path, bytes, true) {
        Ok(extent) => Ok(Backing::Private(Arc::new(extent))),
        Err(FsError::NotSupported) => {
            // Other filesystems must really initialize the bytes. Do not
            // follow an untrusted final symlink or use a world-readable file.
            match vfs::lstat(path) {
                Ok(s) if s.file_type == FileType::Regular && !s.is_symlink && s.uid == 0 => (),
                Err(FsError::NotFound) => (),
                _ => return Err(SwapError::NotRegular),
            }
            let flags = FileFlags {
                create: true,
                sync: true,
                ..FileFlags::READ_WRITE
            };
            let fd = vfs::open(path, flags).map_err(|_| SwapError::OpenFailed)?;
            let prepared = vfs::set_mode(path, 0x300).and_then(|_| vfs::ftruncate_to(fd, bytes));
            if vfs::close(fd).is_err() || prepared.is_err() {
                return Err(SwapError::Io);
            }
            open_file(path)
        }
        Err(FsError::NoSpace) => Err(SwapError::NoSpace),
        Err(_) => Err(SwapError::Io),
    })
}

pub fn swapon_path(path: &str, _flags: u32) -> Result<(), SwapError> {
    if path.is_empty() {
        return Err(SwapError::Invalid);
    }
    let stat = crate::fs::vfs::lstat(path).map_err(|_| SwapError::NotFound)?;
    if stat.file_type != FileType::Regular || stat.is_symlink {
        return Err(SwapError::NotRegular);
    }
    // A boot-created private stream remains an all-zero file when disabled.
    // Reacquire its pin so a later swapon can use real pager I/O again.
    register(path, stat.size, || {
        match crate::fs::vfs::reserve_swap(path, stat.size, false) {
            Ok(extent) => Ok(Backing::Private(Arc::new(extent))),
            Err(crate::fs::vfs::FsError::NotSupported) => open_file(path),
            Err(_) => Err(SwapError::OpenFailed),
        }
    })
}

fn open_file(path: &str) -> Result<Backing, SwapError> {
    crate::fs::vfs::open(path, FileFlags::READ_WRITE)
        .map(Backing::File)
        .map_err(|_| SwapError::OpenFailed)
}

fn register(
    path: &str,
    size: u64,
    open: impl FnOnce() -> Result<Backing, SwapError>,
) -> Result<(), SwapError> {
    if size > MAX_SWAP_FILE_BYTES {
        return Err(SwapError::TooLarge);
    }
    let page_count = (size / PAGE_SIZE) as u32;
    if page_count < 2 {
        return Err(SwapError::TooSmall);
    }
    // The live system keeps changes in the same memory, or on a stick.
    #[cfg(target_arch = "x86_64")]
    if crate::drivers::storage::live::is_active() {
        return Err(SwapError::Invalid);
    }
    let _config = CONFIG_LOCK.lock();
    let idx = {
        let areas = SWAP_AREAS.lock();
        if areas.iter().flatten().any(|a| a.path == path) {
            return Err(SwapError::AlreadyEnabled);
        }
        areas
            .iter()
            .position(Option::is_none)
            .ok_or(SwapError::TooManyAreas)?
    };
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(page_count as usize)
        .map_err(|_| SwapError::NoSpace)?;
    slots.resize(page_count as usize, FREE);
    let area = SwapArea {
        path: path.to_string(),
        backing: open()?,
        total_slots: page_count - 1,
        free_slots: page_count - 1,
        next_slot: 1,
        slots,
    };
    SWAP_AREAS.lock()[idx] = Some(area);
    Ok(())
}

pub fn swapoff_path(path: &str) -> Result<(), SwapError> {
    if path.is_empty() {
        return Err(SwapError::Invalid);
    }
    let _config = CONFIG_LOCK.lock();
    let area = {
        let mut areas = SWAP_AREAS.lock();
        let entry = areas
            .iter_mut()
            .find(|a| a.as_ref().is_some_and(|a| a.path == path))
            .ok_or(SwapError::NotFound)?;
        let area = entry.as_ref().ok_or(SwapError::NotFound)?;
        if area.free_slots != area.total_slots {
            return Err(SwapError::Busy);
        }
        entry.take().ok_or(SwapError::NotFound)?
    };
    // Closing a descriptor and dropping an extent pin may both take FS
    // mutexes. Never do either while holding the slot allocator spinlock.
    if let Backing::File(fd) = area.backing {
        crate::fs::vfs::close(fd).map_err(|_| SwapError::Io)?;
    }
    Ok(())
}

pub fn allocate_slot() -> Result<SwapSlot, SwapError> {
    let mut areas = SWAP_AREAS.lock();
    for (idx, entry) in areas.iter_mut().enumerate() {
        let Some(area) = entry else { continue };
        if area.free_slots == 0 {
            continue;
        }
        let end = area.total_slots + 1;
        for page in (area.next_slot..end).chain(1..area.next_slot) {
            if area.slots[page as usize] == FREE {
                area.next_slot = if page + 1 == end { 1 } else { page + 1 };
                area.slots[page as usize] = RESERVED;
                area.free_slots -= 1;
                return Ok(SwapSlot::new(idx as u16, page));
            }
        }
    }
    Err(SwapError::NoSpace)
}

pub fn free_slot(slot: SwapSlot) -> Result<(), SwapError> {
    SWAP_AREAS
        .lock()
        .get_mut(slot.area())
        .and_then(Option::as_mut)
        .ok_or(SwapError::BadSlot)?
        .release(slot.page())
}

pub fn write_page(slot: SwapSlot, page: &[u8; FRAME_SIZE]) -> Result<(), SwapError> {
    let (backing, off) = begin_slot_io(slot, true)?;
    let result = match backing {
        Backing::Private(extent) => extent.write_page(off, page),
        Backing::File(fd) => crate::fs::vfs::write_at(fd, off, page),
    };
    finish_slot_io(slot, matches!(result, Ok(FRAME_SIZE)))
}

pub fn read_page(slot: SwapSlot, page: &mut [u8; FRAME_SIZE]) -> Result<(), SwapError> {
    let (backing, off) = begin_slot_io(slot, false)?;
    let result = match backing {
        Backing::Private(extent) => extent.read_page(off, page),
        Backing::File(fd) => crate::fs::vfs::read_at(fd, off, page),
    };
    finish_slot_io(slot, matches!(result, Ok(FRAME_SIZE)))
}

fn begin_slot_io(slot: SwapSlot, write: bool) -> Result<(Backing, u64), SwapError> {
    let mut areas = SWAP_AREAS.lock();
    let area = areas
        .get_mut(slot.area())
        .and_then(Option::as_mut)
        .ok_or(SwapError::BadSlot)?;
    area.begin(slot.page(), write)?;
    MOVED[usize::from(write)].fetch_add(1, Ordering::Relaxed);
    Ok((area.backing.clone(), u64::from(slot.page()) * PAGE_SIZE))
}

fn finish_slot_io(slot: SwapSlot, success: bool) -> Result<(), SwapError> {
    let mut areas = SWAP_AREAS.lock();
    let area = areas
        .get_mut(slot.area())
        .and_then(Option::as_mut)
        .ok_or(SwapError::BadSlot)?;
    area.finish(slot.page(), success);
    if success {
        Ok(())
    } else {
        Err(SwapError::Io)
    }
}

pub fn stats() -> SwapStats {
    let areas = SWAP_AREAS.lock();
    let mut out = SwapStats {
        areas: 0,
        total_pages: 0,
        free_pages: 0,
        used_pages: 0,
    };
    for area in areas.iter().flatten() {
        out.areas += 1;
        out.total_pages += area.total_slots as u64;
        out.free_pages += area.free_slots as u64;
    }
    out.used_pages = out.total_pages.saturating_sub(out.free_pages);
    out
}

#[cfg(feature = "kunit")]
pub(crate) fn test_slot_lifetime(ctx: &mut crate::kunit::TestContext) {
    let mut area = SwapArea {
        path: String::new(),
        backing: Backing::File(u32::MAX),
        total_slots: 1,
        free_slots: 0,
        next_slot: 1,
        slots: alloc::vec![FREE, RESERVED],
    };
    ctx.expect_true(area.begin(0, true).is_err(), "header is never a slot");
    ctx.expect_true(
        area.begin(1, false).is_err(),
        "unwritten slot is unreadable",
    );
    ctx.expect_true(area.begin(1, true).is_ok(), "writer acquired");
    ctx.expect_eq(area.release(1), Err(SwapError::Busy), "writer pins slot");
    ctx.expect_true(area.begin(1, false).is_err(), "no partial reads");
    area.finish(1, false);
    ctx.expect_true(
        area.begin(1, false).is_err(),
        "failed write stays unreadable",
    );
    ctx.expect_true(area.begin(1, true).is_ok(), "write retry");
    area.finish(1, true);
    ctx.expect_true(area.begin(1, true).is_err(), "written image is immutable");
    ctx.expect_true(area.begin(1, false).is_ok(), "parent reader");
    ctx.expect_true(area.begin(1, false).is_ok(), "fork reader");
    area.finish(1, false);
    ctx.expect_eq(
        area.release(1),
        Err(SwapError::Busy),
        "second reader pins slot",
    );
    ctx.expect_eq(area.free_slots, 0, "cannot swap off during transfer");
    area.finish(1, true);
    ctx.expect_true(area.release(1).is_ok(), "final release");
    ctx.expect_true(area.release(1).is_err(), "no double release");
    ctx.expect_eq(area.free_slots, 1, "full capacity restored");
}
