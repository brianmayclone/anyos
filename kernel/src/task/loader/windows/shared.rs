//! One copy of each Win64 DLL for all processes. The image lies in memory as
//! it appears to a program and is relocated once. Processes map its frames
//! copy-on-write at the same address, so only pages they change, such as
//! import tables and data, take memory of their own.
use super::*;
use super::image::{read_exact, File};
use crate::fs::{file::FileFlags, vfs};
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

    /// Map the whole image writable and not executable. The caller fills the
    /// import tables, then applies the protection of the sections.
    pub(super) fn map(&self, pd: PhysAddr) -> Result<u32, &'static str> {
        let start = self.info.image_base;
        let pages = self.pages as u64;
        if (0..pages).any(|i| virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(start + i * PAGE_SIZE))) {
            return Err("wxe: shared image address is occupied");
        }
        reserve_image(pd, start, pages)?;
        let mapped = virtual_mem::map_image_frames(pd, start, |i| self.frames.get(i), pages);
        if mapped == pages {
            return Ok(pages as u32);
        }
        virtual_mem::unmap_image_frames(pd, start, mapped);
        crate::memory::vma::free_region64(pd, start, pages * PAGE_SIZE);
        Err("wxe: out of memory for shared image")
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.release();
    }
}

struct Entry {
    path: String,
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

fn load(file: &File, len: u64, system: bool) -> Option<Shared> {
    let mut head = Vec::new();
    let prefix = len.min(64 << 10) as usize;
    head.try_reserve_exact(prefix).ok()?;
    head.resize(prefix, 0);
    read_exact(file, 0, &mut head).ok()?;
    let mut info = inspect_pe_headers(&head, len, false, false).ok()?;
    if !info.is_dll || info.image_base % PAGE_SIZE != 0 || info.size_of_headers as usize > prefix {
        return None;
    }
    let size = align_up(info.size_of_image as u64, PAGE_SIZE) as usize;
    let pages = size / FRAME_SIZE;
    let (mut frames, kernel) = Frames::alloc(pages)?;
    // SAFETY: the allocation above is exclusively owned mapped RAM. All of
    // it is initialized below, in ascending order, before it is read.
    let bytes = unsafe { core::slice::from_raw_parts_mut(kernel, size) };
    let mut end = info.size_of_headers as usize;
    bytes[..end].copy_from_slice(&head[..end]);
    for i in 0..info.section_count as usize {
        let section = parse_section(&head, info.sections_offset + i * 40).ok()?;
        let start = section.virtual_address as usize;
        if start < end || start % FRAME_SIZE != 0 {
            return None; // Unusual layouts take the private path.
        }
        bytes[end..start].fill(0);
        end = start + section.raw_size as usize;
        read_exact(file, section.raw_ptr as usize, bytes.get_mut(start..end)?).ok()?;
    }
    bytes[end..].fill(0);
    info.flat = true;
    // The generated system libraries have distinct addresses already.
    if info.dynamic_base && !system && info.reloc_rva != 0 && info.reloc_size != 0 {
        let target = new_address(size as u64)?;
        let dir = rva_to_file_offset(bytes, &info, info.reloc_rva, info.reloc_size as usize)?;
        relocate_pe64(bytes, &info, dir, target).ok()?;
        info.image_base = target;
    }
    for i in 0..pages {
        if !virtual_mem::adopt_image_frame(frames.get(i)) {
            for j in 0..i {
                virtual_mem::disown_image_frame(frames.get(j));
            }
            return None;
        }
    }
    frames.owned = 0;
    Some(Shared { frames, bytes: kernel as usize, held: AtomicUsize::new(pages), pages, info })
}

/// The shared copy of a DLL, or None if it has to be loaded privately. The
/// caller has checked the access to the file.
pub(super) fn open(path: &str) -> Result<Option<Arc<Shared>>, &'static str> {
    let file = File(vfs::open(path, FileFlags::READ_ONLY).map_err(|error| match error {
        vfs::FsError::NotFound => "wxe: imported DLL missing",
        _ => "wxe: cannot open DLL",
    })?);
    let Ok((_, len, _, time)) = vfs::fstat(file.0) else { return Ok(None) };
    loop {
        let mut retired = Vec::new();
        let mut cache = CACHE.lock();
        let found = cache.iter().position(|e| e.path == path && e.len == len && e.time == time);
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
                    return Ok(Some(image));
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
        cache.push(Entry { path: path.into(), len, time, image: None });
        // Older versions of the file, and unused images over the budget.
        let mut room = physical::total_frames() / 8;
        let mut i = cache.len();
        while i > 0 {
            i -= 1;
            let Some(image) = cache[i].image.as_ref() else { continue };
            let unused = Arc::strong_count(image) == 1 && !image.mapped();
            if cache[i].path == path || (unused && room < image.pages) {
                retired.push(cache.remove(i));
            } else if unused {
                room -= image.pages;
            }
        }
        drop(cache);
        drop(retired);
        let image = load(&file, len, path.starts_with(WXE_SYSTEM32)).map(Arc::new);
        let mut cache = CACHE.lock();
        let slot = cache.iter().position(|e| e.path == path && e.len == len && e.time == time && e.image.is_none());
        let mut old = None;
        if let Some(i) = slot {
            if image.is_some() { cache[i].image = image.clone(); } else { old = Some(cache.remove(i)); }
        }
        drop(cache);
        drop(old);
        return Ok(image);
    }
}

fn forget(path: &str) {
    let mut cache = CACHE.lock();
    let old = cache.iter().position(|e| e.path == path && e.image.is_some()).map(|i| cache.remove(i));
    drop(cache);
    drop(old);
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
