//! One copy of each Win64 DLL and program for all processes. The image lies in memory as
//! it appears to a program and is relocated once. Processes map its frames
//! copy-on-write at the same address, so only pages they change, such as
//! import tables and data, take memory of their own. Large sections that
//! nobody writes stay in the file until a process touches them. A program
//! keeps the address that it asks for.
use super::*;
use super::image::{read_exact, File};
use super::gaps::Gaps;
use crate::fs::{file::FileFlags, vfs};
use crate::fs::vfs::mapped::{self, Layout, MappedFile};
use crate::memory::vma::lazy_files;
use crate::memory::{physical, physmap, FRAME_SIZE};
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub(super) struct Shared {
    frames: Frames,
    // Kernel address of the image.
    bytes: usize,
    // Frames this copy holds a reference to. Zero after reclaim().
    held: AtomicUsize,
    pages: usize,
    info: PeImageInfo,
    /// The whole image, if it has gaps.
    layout: Option<Layout>,
}

/// A shared copy and, if it has gaps, the file that they come from.
pub(super) struct Opened {
    pub(super) image: Arc<Shared>,
    file: Option<Arc<MappedFile>>,
}

impl Shared {
    pub(super) fn info(&self) -> PeImageInfo {
        self.info
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: the range is mapped, initialized before publication and
        // never written afterwards. Processes write to copies.
        unsafe { core::slice::from_raw_parts(self.bytes as *const u8, self.pages * FRAME_SIZE) }
    }

    /// Every process keeps the header page of an image it has mapped.
    fn mapped(&self) -> bool {
        virtual_mem::shared_frame_mapped(self.frames.get(0))
    }

    fn release(&self) {
        for i in 0..self.held.swap(0, Ordering::AcqRel) {
            virtual_mem::release_shared_frame(self.frames.get(i));
        }
    }

    fn size(&self) -> u64 {
        align_up(self.info.size_of_image as u64, PAGE_SIZE)
    }
}

impl Opened {
    /// None if the file cannot be read later. Then a copy of its own is due.
    fn new(image: Arc<Shared>, file: &File, len: u64) -> Option<Self> {
        let file = match &image.layout {
            Some(layout) => Some(mapped::library(file.0, len, layout.clone())?),
            None => None,
        };
        Some(Self { image, file })
    }

    /// Map the image writable and not executable, apart from its gaps. The
    /// caller fills the import tables, then applies the protection of the
    /// sections. Returns the number of pages that are there now.
    pub(super) fn map(&self, pd: PhysAddr) -> Result<u32, &'static str> {
        let (start, size) = (self.image.info.image_base, self.image.size());
        if virtual_mem::any_mapped_in_pd(pd, start, size / PAGE_SIZE) {
            return Err("wxe: shared image address is occupied");
        }
        reserve_image(pd, start, size / PAGE_SIZE)?;
        self.fill(pd, start, size as u32).ok_or_else(|| {
            crate::memory::vma::free_region64(pd, start, size);
            "wxe: out of memory for shared image"
        })
    }

    fn fill(&self, pd: PhysAddr, start: u64, size: u32) -> Option<u32> {
        let (image, gaps) = (&*self.image, &self.image.info.gaps);
        for i in 0..image.info.section_count as usize {
            let section = parse_section(image.bytes(), image.info.sections_offset + i * 40).ok()?;
            let Some((from, to)) = section_gap(gaps, &section) else { continue };
            let access = if section.characteristics & IMAGE_SCN_MEM_EXECUTE != 0 { 5 } else { 1 };
            let file = self.file.as_ref()?.clone();
            if !lazy_files::insert(pd, start + from as u64, start + to as u64, from as u64, access, false, file) {
                return None;
            }
        }
        let mut done = 0;
        for (from, to) in gaps.between(0, size) {
            let count = (to - from) as u64 / PAGE_SIZE;
            let mapped = virtual_mem::map_image_frames(pd, start + from as u64, |i| image.frames.get(done + i), count);
            if mapped != count {
                virtual_mem::unmap_image_frames(pd, start + from as u64, mapped);
                for (from, to) in gaps.between(0, from) {
                    virtual_mem::unmap_image_frames(pd, start + from as u64, (to - from) as u64 / PAGE_SIZE);
                }
                return None;
            }
            done += count as usize;
        }
        Some(done as u32)
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.release();
    }
}

struct Entry {
    path: String,
    /// Loaded as a program. LoadLibrary on one gets an image of its own.
    program: bool,
    len: u64,
    time: u32,
    // None while one process reads the file.
    image: Option<Arc<Shared>>,
}

static CACHE: Spinlock<Vec<Entry>> = Spinlock::new(Vec::new());
/// Relocated images get addresses above everything alloc_region64 hands out.
const AREA: u64 = 0x3000_0000_0000;
static NEXT: AtomicU64 = AtomicU64::new(0);

fn new_address(size: u64) -> Option<u64> {
    const GRANULARITY: u64 = 65536;
    let _ = NEXT.compare_exchange(
        0,
        AREA + ((unsafe { core::arch::x86_64::_rdtsc() } >> 4) & 0xf_ffff) * GRANULARITY,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
    let start = NEXT.fetch_add(align_up(size, GRANULARITY) + GRANULARITY, Ordering::AcqRel);
    (start + size < crate::memory::vma::MMAP64_LIMIT).then_some(start)
}

/// Runs of `run` contiguous frames each.
struct Frames {
    runs: Vec<PhysAddr>,
    run: usize,
    // Frames to free on drop. The image has reference counts instead.
    owned: usize,
}

impl Frames {
    fn get(&self, i: usize) -> PhysAddr {
        PhysAddr::new(self.runs[i / self.run].as_u64() + (i % self.run * FRAME_SIZE) as u64)
    }

    /// Frames for a whole image and the kernel address where they appear in
    /// order. An image beyond the largest run is joined from 2 MiB blocks.
    fn alloc(pages: usize) -> Option<(Self, *mut u8)> {
        let any = physical::FrameAllocPolicy::Any;
        let mut frames = Frames { runs: Vec::new(), run: pages, owned: 0 };
        if let Some(base) = physical::alloc_contiguous_with(pages, any) {
            if frames.runs.try_reserve_exact(1).is_err() {
                for i in 0..pages {
                    physical::free_frame(PhysAddr::new(base.as_u64() + (i * FRAME_SIZE) as u64));
                }
                return None;
            }
            frames.runs.push(base);
            frames.owned = pages;
            if base.as_u64() + (pages * FRAME_SIZE) as u64 > physmap::limit() {
                return None;
            }
            let bytes = physmap::phys_to_virt(base)?;
            return Some((frames, bytes));
        }
        frames.run = physmap::JOIN_FRAMES;
        let blocks = pages.div_ceil(frames.run);
        frames.runs.try_reserve_exact(blocks).ok()?;
        for _ in 0..blocks {
            frames.runs.push(physical::alloc_contiguous_with(frames.run, any)?);
            frames.owned += frames.run;
        }
        let bytes = physmap::join(&frames.runs)?;
        // The end of the last block is mapped but never accessed.
        for i in pages..frames.owned {
            physical::free_frame(frames.get(i));
        }
        frames.owned = pages;
        Some((frames, bytes))
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        for i in 0..self.owned {
            physical::free_frame(self.get(i));
        }
    }
}

/// The part of a section that is not loaded.
fn section_gap(gaps: &Gaps, section: &PeSection) -> Option<(u32, u32)> {
    let end = section.virtual_address.checked_add(section.virtual_size.max(section.raw_size))?;
    gaps.within(section.virtual_address, end.checked_next_multiple_of(PAGE_SIZE as u32)?)
}

fn load(file: &File, len: u64, fixed: bool, program: bool) -> Option<Shared> {
    load_parts(file, len, fixed, program, true).or_else(|| load_parts(file, len, fixed, program, false))
}

fn load_parts(file: &File, len: u64, fixed: bool, program: bool, gaps: bool) -> Option<Shared> {
    let mut head = Vec::new();
    let prefix = len.min(64 << 10) as usize;
    head.try_reserve_exact(prefix).ok()?;
    head.resize(prefix, 0);
    read_exact(file, 0, &mut head).ok()?;
    let mut info = inspect_pe_headers(&head, len, false, false).ok()?;
    if info.is_dll == program || info.image_base % PAGE_SIZE != 0 || info.size_of_headers as usize > prefix {
        return None;
    }
    if program && info.entry_rva == 0 {
        return None; // A .NET program. Its runtime starts it, see open_program.
    }
    let moves = info.dynamic_base && !fixed && info.reloc_rva != 0 && info.reloc_size != 0;
    if !moves && info.image_base < PROGRAM_LOAD_ADDR {
        return None; // The private path moves it.
    }
    if gaps {
        info.gaps = Gaps::choose(&head, &info);
        // Gaps are only possible where the kernel keeps books on addresses.
        if info.gaps.is_empty() || (!moves && info.image_base < crate::memory::user_vmap::MMAP64_BASE) {
            return None;
        }
    }
    let size = align_up(info.size_of_image as u64, PAGE_SIZE) as usize;
    let loaded = size - info.gaps.bytes();
    let pages = loaded / FRAME_SIZE;
    let (mut frames, kernel) = Frames::alloc(pages)?;
    // SAFETY: the allocation above is exclusively owned mapped RAM. All of
    // it is initialized below, in ascending order, before it is read.
    let bytes = unsafe { core::slice::from_raw_parts_mut(kernel, loaded) };
    let mut end = info.size_of_headers as usize;
    bytes[..end].copy_from_slice(&head[..end]);
    let mut parts = alloc::vec![(0, 0, end as u64)];
    let mut skipped = 0;
    for i in 0..info.section_count as usize {
        let section = parse_section(&head, info.sections_offset + i * 40).ok()?;
        let start = section.virtual_address as usize;
        if start < end || start % FRAME_SIZE != 0 {
            return None; // Unusual layouts take the private path.
        }
        bytes.get_mut(end - skipped..start - skipped)?.fill(0);
        let stored = start + section.raw_size as usize;
        if section.raw_size != 0 {
            parts.push((start as u64, section.raw_ptr as u64, section.raw_size as u64));
        }
        let read = |bytes: &mut [u8], from: usize, to: usize, skipped: usize| {
            let place = section.raw_ptr as usize + (from - start);
            read_exact(file, place, bytes.get_mut(from - skipped..to - skipped)?).ok()
        };
        end = stored;
        let Some((from, to)) = section_gap(&info.gaps, &section) else {
            read(bytes, start, stored, skipped)?;
            continue;
        };
        let (from, to) = (from as usize, to as usize);
        read(bytes, start, stored.min(from), skipped)?;
        if stored < from {
            bytes.get_mut(stored - skipped..from - skipped)?.fill(0);
        }
        skipped += to - from;
        end = stored.max(to);
        if to < stored {
            read(bytes, to, stored, skipped)?;
        }
    }
    bytes.get_mut(end - skipped..)?.fill(0);
    info.flat = true;
    let mut delta = 0;
    let mut places = Vec::new();
    // The generated system libraries have distinct addresses already.
    if moves {
        let target = new_address(size as u64)?;
        let dir = rva_to_file_offset(bytes, &info, info.reloc_rva, info.reloc_size as usize)?;
        delta = target.wrapping_sub(info.image_base);
        let first = (info.size_of_headers as usize).max(info.sections_offset + info.section_count as usize * 40);
        reloc::apply_loaded(bytes, dir..dir + info.reloc_size as usize, delta, info.size_of_image, false, |bytes, rva, len| {
            if info.gaps.contains(rva) && info.gaps.contains(rva + len as u32 - 1) {
                places.push(rva);
                return Some(None);
            }
            rva_to_file_offset(bytes, &info, rva, len).filter(|&at| at >= first).map(Some)
        }).ok()?;
        info.image_base = target;
    }
    let layout = if gaps {
        if !super::gaps::sufficient(bytes, &info) {
            return None;
        }
        places.sort_unstable();
        let layout = Layout::new(parts, size as u64, len)?.library(delta, places)?;
        // Not every file can be read later.
        mapped::library(file.0, len, layout.clone())?;
        Some(layout)
    } else {
        None
    };
    for i in 0..pages {
        if !virtual_mem::adopt_image_frame(frames.get(i)) {
            for j in 0..i {
                virtual_mem::disown_image_frame(frames.get(j));
            }
            return None;
        }
    }
    frames.owned = 0;
    Some(Shared { frames, bytes: kernel as usize, held: AtomicUsize::new(pages), pages, info, layout })
}

/// The shared copy of a DLL, or None if it has to be loaded privately. The
/// caller has checked the access to the file.
pub(super) fn open(path: &str) -> Result<Option<Opened>, &'static str> {
    open_as(path, false)
}

/// The same for a program that needs no runtime to start it.
pub(super) fn open_program(path: &str) -> Option<Opened> {
    let opened = open_as(path, true).ok()??;
    (!managed::needs_shim(opened.image.bytes(), &opened.image.info)).then_some(opened)
}

fn open_as(path: &str, program: bool) -> Result<Option<Opened>, &'static str> {
    let file = File(vfs::open(path, FileFlags::READ_ONLY).map_err(|error| match error {
        vfs::FsError::NotFound => "wxe: imported DLL missing",
        _ => "wxe: cannot open DLL",
    })?);
    let Ok((_, len, _, time)) = vfs::fstat(file.0) else { return Ok(None) };
    loop {
        let mut retired = Vec::new();
        let mut cache = CACHE.lock();
        let found = cache.iter().position(|e| e.path == path && e.program == program && e.len == len && e.time == time);
        match found.map(|i| cache[i].image.clone()) {
            Some(Some(image)) if image.held.load(Ordering::Acquire) != 0 => {
                // Most recently used entries are at the end.
                let entry = cache.remove(found.unwrap());
                cache.push(entry);
                drop(cache);
                // A replaced file can keep its size and second of change.
                let mut head = [0u8; 1024];
                let n = head.len().min(image.info.size_of_headers as usize);
                if read_exact(&file, 0, &mut head[..n]).is_ok() && head[..n] == image.bytes()[..n] {
                    return Ok(Opened::new(image, &file, len));
                }
                forget(path);
                continue;
            }
            Some(Some(_)) => {
                retired.push(cache.remove(found.unwrap()));
                drop(cache);
                continue;
            }
            Some(None) => {
                drop(cache);
                crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
                continue;
            }
            None => {}
        }
        if cache.try_reserve(1).is_err() {
            return Ok(None);
        }
        cache.push(Entry { path: path.into(), program, len, time, image: None });
        // Older versions of the file, and unused images over the budget.
        let mut room = physical::total_frames() / 8;
        let mut i = cache.len();
        while i > 0 {
            i -= 1;
            let Some(image) = cache[i].image.as_ref() else { continue };
            let unused = Arc::strong_count(image) == 1 && !image.mapped();
            if (cache[i].path == path && cache[i].program == program) || (unused && room < image.pages) {
                retired.push(cache.remove(i));
            } else if unused {
                room -= image.pages;
            }
        }
        drop(cache);
        drop(retired);
        let image = load(&file, len, program || path.starts_with(WXE_SYSTEM32), program).map(Arc::new);
        let mut cache = CACHE.lock();
        let slot = cache.iter().position(|e| e.path == path && e.program == program && e.len == len && e.time == time && e.image.is_none());
        let mut old = None;
        if let Some(i) = slot {
            if image.is_some() { cache[i].image = image.clone(); } else { old = Some(cache.remove(i)); }
        }
        drop(cache);
        drop(old);
        return Ok(image.and_then(|image| Opened::new(image, &file, len)));
    }
}

/// This file has new content.
pub(crate) fn forget(path: &str) {
    for program in [false, true] {
        let mut cache = CACHE.lock();
        let old = cache.iter().position(|e| e.path == path && e.program == program && e.image.is_some())
            .map(|i| cache.remove(i));
        drop(cache);
        drop(old);
    }
}

/// Pages of all images that are kept, and of those that no process uses. For tests.
#[cfg(feature = "display-real-card-test")]
pub(crate) fn kept() -> (usize, usize) {
    let cache = CACHE.lock();
    let images = || cache.iter().filter_map(|e| e.image.as_ref()).filter(|i| i.held.load(Ordering::Acquire) != 0);
    (images().map(|i| i.pages).sum(), images().filter(|i| Arc::strong_count(i) == 1 && !i.mapped()).map(|i| i.pages).sum())
}

/// Give the memory of one unused image back. Called by the allocator, so
/// this neither waits nor touches the kernel heap.
pub(crate) fn reclaim() -> bool {
    let Some(cache) = CACHE.try_lock() else { return false };
    for image in cache.iter().filter_map(|e| e.image.as_ref()) {
        if Arc::strong_count(image) == 1 && image.held.load(Ordering::Acquire) != 0 && !image.mapped() {
            image.release();
            return true;
        }
    }
    false
}
