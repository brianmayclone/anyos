//! Named and unnamed anonymous and file-backed sections. Capture the file once,
//! independently of the caller's seek position. Each view retains its own
//! references to those frames, even after both handles have been closed.
//! An image is checked at once, but only its first view reads the contents:
//! programs also create sections of very large libraries just to own them.
use super::*;
use crate::{
    fs::vfs,
    memory::{address::VirtAddr, virtual_mem, vma},
    syscall::handlers,
    task::scheduler,
};
use alloc::sync::Arc;

pub(super) const CREATE: u32 = 0x026d;
pub(super) const CREATE_A: u32 = 0x02f7;
pub(super) const OPEN: u32 = 0x02f8;
pub(super) const OPEN_A: u32 = 0x02f9;
pub(super) const MAP: u32 = 0x026e;
/// MapViewOfFileEx: MapViewOfFile with a required base address as argument 6.
pub(super) const MAP_AT: u32 = 0x0315;
pub(super) const UNMAP: u32 = 0x026f;
pub(super) const MAP_REPLACE: u32 = 0x0345;
pub(super) const UNMAP_PRESERVE: u32 = 0x0346;
const GRANULARITY: u64 = 65536;
/// Smaller files are read at once.
const ON_DEMAND: u64 = 256 << 10;
const SEC_FILE: u32 = 0x0080_0000;
const SEC_IMAGE: u32 = 0x0100_0000;
const PAGE_WRITECOPY: u32 = 8;
const FILE_MAP_COPY: u32 = 1;
const FILE_MAP_READ: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Read,
    SharedWrite,
    Copy,
}

impl ViewMode {
    fn select(requested: u32, access: u32, attributes: u32, writable: bool) -> Option<Self> {
        // FILE_MAP_COPY overlaps SECTION_QUERY numerically. A private copy
        // requires map-read rights and cannot grant writes to the section.
        if requested == FILE_MAP_COPY {
            return (attributes == SEC_FILE && access & FILE_MAP_READ != 0).then_some(Self::Copy);
        }
        // The pages of an image take their protection from the file, so its
        // caller need not ask for any. Such views are only for reading here.
        if requested == 0 && attributes & SEC_IMAGE != 0 {
            return Some(Self::Read);
        }
        match requested & 6 {
            4 if access & 4 != 0 => Some(Self::Read),
            2 | 6 if writable && access & 2 != 0 => Some(Self::SharedWrite),
            _ => None,
        }
    }

    fn protection(self) -> u32 {
        match self {
            Self::Read => 2,
            Self::SharedWrite => 4,
            Self::Copy => PAGE_WRITECOPY,
        }
    }
}

fn pair(hi: u64, lo: u64) -> u64 {
    (hi << 32) | lo as u32 as u64
}

pub(super) struct Section {
    data: Backing,
    writer: Option<Writer>,
    attributes: u32,
    writable: bool,
}

impl Section {
    pub(super) fn page_backed(&self) -> bool {
        matches!(self.attributes, 0x0800_0000 | 0x0400_0000) // SEC_COMMIT or SEC_RESERVE
    }
}

enum Backing {
    Fixed(vfs::shm::Object),
    /// Pages load on first access.
    File(vfs::mapped::Viewed),
    Image(Image),
    /// Pages get their frames on the first access.
    Reserved(u64, Arc<vma::reservation::SharedPages>),
}

struct Image {
    file: Writer,
    file_size: u64,
    size: u64,
    pages: crate::sync::spinlock::Spinlock<Option<Arc<vfs::shm::Object>>>,
}

impl Image {
    fn new(file: Writer, file_size: u64) -> Result<Self, u32> {
        let size = crate::task::loader::windows_inspection_image_size(file.0, file_size)?;
        Ok(Self { file, file_size, size, pages: crate::sync::spinlock::Spinlock::new(None) })
    }

    fn load(&self) -> Result<Arc<vfs::shm::Object>, u32> {
        if let Some(pages) = self.pages.lock().as_ref() {
            return Ok(pages.clone());
        }
        // Read without the lock. If two callers do so, the first one wins.
        let pages = Arc::new(crate::task::loader::windows_inspection_image(self.file.0, self.file_size)?);
        if pages.size != self.size {
            return Err(193);
        }
        Ok(self.pages.lock().get_or_insert(pages).clone())
    }
}

/// Keeps a file open.
struct Writer(u32);

impl Drop for Writer {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}

#[derive(Clone)]
pub(super) struct View {
    base: u64,
    size: u64,
    bytes: u64,
    offset: u64,
    // A read-only view also keeps the object alive in the namespace.
    section: Arc<Section>,
    mode: ViewMode,
    busy: bool,
    // A replacement uses a shared reservation even for a small fixed section.
    replacement: bool,
    // VirtualProtect was used. Pages may differ in their protection.
    changed: bool,
}

fn publish(object: handles::Object, inherit: bool, error: u32) -> Result<u64, u32> {
    // Drop any final file reference outside the process table lock.
    let handle = handles::open_slot(object.clone(), Some(inherit));
    if handle == 0 {
        return Err(4);
    }
    write_user_u32(last_error_address(), error);
    Ok(handle)
}

fn reopen(name: String, access: u32) -> Result<handles::Object, u32> {
    let (object, _) = handles::named_object(name, security::Kind::Section, access, || Err(2))?;
    Ok(object)
}

pub(super) fn open(regs: &SyscallRegs, nr: u32) -> Result<u64, u32> {
    if matches!(nr, CREATE | CREATE_A) {
        return create(regs, nr == CREATE);
    }
    let requested = regs.r10 as u32;
    let access = security::Kind::Section
        .access(if requested == FILE_MAP_COPY { FILE_MAP_READ } else { requested })
        .filter(|mask| mask & 6 != 0)
        .ok_or(87u32)?;
    let name = handles::object_name(regs.r8, nr == OPEN)?;
    let object = reopen(name, access)?;
    publish(object, regs.rdx as u32 != 0, 0)
}

/// The protection of a new section. Runtimes ask for PAGE_EXECUTE_READ to read
/// a library. A section of a file then has PAGE_READONLY: its views stay NX.
fn readable(protection: u32, of_file: bool) -> u32 {
    match protection {
        0x20 if of_file => 2,
        other => other,
    }
}

fn create(regs: &SyscallRegs, wide: bool) -> Result<u64, u32> {
    const SEC_RESERVE: u32 = 0x0400_0000;
    const SEC_COMMIT: u32 = 0x0800_0000;
    const SEC_IMAGE_NO_EXECUTE: u32 = 0x1100_0000;
    let flags = regs.r8 as u32;
    let narrow = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    let invalid_handle = if narrow { u32::MAX as u64 } else { u64::MAX };
    let image = matches!(flags & !2, SEC_IMAGE | SEC_IMAGE_NO_EXECUTE) && flags & 2 != 0;
    let reserved = flags & SEC_RESERVE != 0;
    if reserved && flags & SEC_COMMIT != 0 {
        return Err(87);
    }
    let protection = if image {
        2
    } else {
        readable(flags & !(SEC_COMMIT | SEC_RESERVE), regs.r10 != invalid_handle)
    };
    if !matches!(protection, 2 | 4 | PAGE_WRITECOPY) {
        return Err(87);
    }
    let (descriptor, inherit) = security::attributes(regs.rdx)?;
    let kind = security::Kind::Section;
    let access = kind.all();
    let name = match stack_arg(regs, 6).ok_or(87u32)? {
        ptr if handles::nameless(ptr, wide) => None,
        ptr => {
            let name = handles::object_name(ptr, wide)?;
            // Reopening never reallocates the backing store or applies the
            // caller's descriptor. Recheck after preparation to handle races.
            match reopen(name.clone(), access) {
                Ok(object) => return publish(object, inherit, 183),
                Err(2) => Some(name),
                Err(e) => return Err(e),
            }
        }
    };
    let policy = security::Policy::capture(descriptor, kind)?;
    let limit = pair(regs.r9, stack_arg(regs, 5).ok_or(87u32)?);
    if (image && (regs.r10 == invalid_handle || limit != 0))
        || (protection == PAGE_WRITECOPY && regs.r10 == invalid_handle)
    {
        return Err(87);
    }
    let writable = protection == 4;
    let (data, writer) = if regs.r10 == invalid_handle {
        if limit == 0 {
            return Err(87);
        }
        if reserved {
            if limit > vfs::shm::MAX_SHM_BYTES {
                return Err(8);
            }
            let pages = vma::reservation::SharedPages::new(limit).ok_or(8u32)?;
            (Backing::Reserved(limit, pages), None)
        } else if limit > vfs::shm::MAX_SHM_BYTES {
            let pages = vma::reservation::SharedPages::committed(limit).ok_or(8u32)?;
            (Backing::Reserved(limit, pages), None)
        } else {
            (
                Backing::Fixed(vfs::shm::Object::zeroed(limit).map_err(|_| 8u32)?),
                None,
            )
        }
    } else {
        let (data, writer) = file_section(regs.r10, limit, writable, image)?;
        (data, writer)
    };
    let attributes = if image {
        flags & !2
    } else if regs.r10 != invalid_handle {
        SEC_FILE
    } else if reserved {
        SEC_RESERVE
    } else {
        SEC_COMMIT
    };
    let section = Arc::new(Section {
        attributes,
        data,
        writer,
        writable,
    });
    let object = handles::Object::Section(section.clone(), access);
    let Some(name) = name else {
        return publish(object, inherit, 0);
    };
    let (object, existed) = handles::named_object(name, kind, access, || {
        Ok((
            object,
            handles::WeakObject::Section(Arc::downgrade(&section)),
            policy,
        ))
    })?;
    publish(object, inherit, if existed { 183 } else { 0 })
}

/// Win64 SECTION_BASIC_INFORMATION describes the section, not one of its
/// views. No preferred address is assigned to these objects.
pub(super) fn query_basic(regs: &SyscallRegs) -> u32 {
    if regs.rdx as u32 != 0 {
        return 0xc0000003; // STATUS_INVALID_INFO_CLASS
    }
    let Some(returned) = stack_arg(regs, 5) else { return STATUS_ACCESS_VIOLATION };
    let mut info = [0u8; 24];
    if regs.r9 < info.len() as u64 {
        return 0xc0000004; // STATUS_INFO_LENGTH_MISMATCH
    }
    let (section, rights) = match handles::lookup(regs.r10) {
        Some(handles::Object::Section(section, rights)) => (section, rights),
        Some(_) => return 0xc0000024, // STATUS_OBJECT_TYPE_MISMATCH
        None => return STATUS_INVALID_HANDLE,
    };
    if rights & 1 == 0 { // SECTION_QUERY
        return STATUS_ACCESS_DENIED;
    }
    let size = match &section.data {
        Backing::Fixed(data) => data.size,
        Backing::File(viewed) => viewed.file().size(),
        Backing::Image(image) => image.size,
        Backing::Reserved(limit, _) => *limit,
    };
    info[8..12].copy_from_slice(&section.attributes.to_le_bytes());
    info[16..24].copy_from_slice(&size.to_le_bytes());
    if !handlers::helpers::copy_to_user_bytes(regs.r8, &info, info.len())
        || (returned != 0 && !write_user_u64(returned, info.len() as u64))
    {
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}

fn file_section(
    handle: u64,
    limit: u64,
    writable: bool,
    image: bool,
) -> Result<(Backing, Option<Writer>), u32> {
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    let id = files::regular_file(fd).ok_or(6u32)?;
    if !vfs::try_incref(id) {
        return Err(6);
    }
    let pin = Writer(id);
    if files::regular_file(fd) != Some(id) {
        return Err(6);
    }
    let flags = vfs::get_fd_flags(id).map_err(|_| 6u32)?;
    if !flags.read || (writable && !flags.write) {
        return Err(5);
    }
    let (kind, mut len, _, _) = vfs::fstat(id).map_err(|_| 6u32)?;
    if kind != crate::fs::file::FileType::Regular {
        return Err(87);
    }
    let filled = len;
    if limit > len {
        // A writable section extends the file with zeros. Other sections
        // cannot be larger than the file: ERROR_NOT_ENOUGH_MEMORY.
        if !writable || !vfs::shm::large_fits(limit) {
            return Err(8);
        }
        vfs::ftruncate_to(id, limit).map_err(files::file_error)?;
        len = limit;
    }
    if len == 0 {
        return Err(1006);
    }
    if image {
        if len >= ON_DEMAND && virtual_mem::file_cow::prepare() {
            let layout = crate::task::loader::windows_inspection_layout(id, len)?;
            if let Some(viewed) = layout.and_then(|layout| vfs::mapped::Viewed::new(id, len, Some(layout))) {
                return Ok((Backing::File(viewed), None));
            }
        }
        // MapViewOfFile maps the immutable frames of the image with the
        // regular read-only NX flags.
        return Ok((Backing::Image(Image::new(pin, len)?), None));
    }
    let size = if limit == 0 { len } else { limit };
    // Views of a writable section share their pages with those that write.
    if !writable && size == len && len >= ON_DEMAND && virtual_mem::file_cow::prepare() {
        if let Some(viewed) = vfs::mapped::Viewed::new(id, len, None) {
            return Ok((Backing::File(viewed), None));
        }
    }
    let data = vfs::shm::Object::load_section(id, size, filled).map_err(|_| 8u32)?;
    Ok((Backing::Fixed(data), writable.then_some(pin)))
}

fn unmap(base: u64, size: u64) -> bool {
    if base <= u32::MAX as u64 {
        handlers::sys_munmap(base as u32, size as u32) == 0
    } else {
        handlers::sys_munmap_u64(base, size) == 0
    }
}

fn with_modules<T>(f: impl FnOnce(&[WxeProcessModule]) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    let processes = WXE_PROCESSES.lock();
    Some(f(&processes.iter().find(|p| p.pd == pd)?.modules))
}

fn with_views<T>(f: impl FnOnce(&mut Vec<View>) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    let mut processes = WXE_PROCESSES.lock();
    Some(f(&mut processes.iter_mut().find(|p| p.pd == pd)?.views))
}

/// The protection of one page of a fixed view.
fn page_protection(pte: u64) -> u32 {
    match super::entry_protection(pte) {
        0 => 1, // PAGE_NOACCESS
        known => known,
    }
}

/// The view of a section with fixed pages: base, end, first protection, type.
fn fixed(pd: u64, page: u64) -> Option<(u64, u64, u32, u32, bool)> {
    let processes = WXE_PROCESSES.lock();
    let views = &processes.iter().find(|p| p.pd == pd)?.views;
    let v = views.iter().find(|v| {
        page >= v.base && page - v.base < v.size && !v.replacement && !matches!(v.section.data, Backing::Reserved(..))
    })?;
    // SEC_IMAGE_NO_EXECUTE also contains SEC_IMAGE. VirtualQuery
    // reports both as MEM_IMAGE, independent of page protections.
    let kind = if v.section.attributes & SEC_IMAGE != 0 { SEC_IMAGE } else { 0x40000 };
    Some((v.base, v.base + v.size, v.mode.protection(), kind, v.changed))
}

/// End of the view that begins at `base`, and whether it maps an image.
pub(super) fn view_end(pd: u64, base: u64) -> Option<(u64, bool)> {
    fixed(pd, base).filter(|v| v.0 == base).map(|v| (v.1, v.3 == SEC_IMAGE))
}

/// Base, end of the run of equal pages, first and current protection, type.
/// Reserved views expose their per-range commit state through reservation::query.
pub(super) fn query_fixed(pd: u64, page: u64) -> Option<(u64, u64, u32, u32, u32)> {
    let (base, end, initial, kind, changed) = fixed(pd, page)?;
    if !changed {
        return Some((base, end, initial, initial, kind));
    }
    let space = crate::memory::address::PhysAddr::new(pd);
    let protection = |page| match if virtual_mem::foreign::is_foreign(space) {
        vma::with_space(space, || virtual_mem::foreign::entry(space, page)).unwrap_or(0)
    } else {
        virtual_mem::read_pte(VirtAddr::new(page))
    } {
        // Not loaded so far, so nobody has changed it.
        0 => initial,
        entry => page_protection(entry),
    };
    let first = protection(page);
    let run = (page + PAGE_SIZE..end).step_by(PAGE_SIZE as usize).find(|&p| protection(p) != first);
    Some((base, run.unwrap_or(end), initial, first, kind))
}

/// VirtualProtect within one view. `None` when the address is in no such view.
/// Writes to an image never reach its file, a page is copied before the first.
/// A view of data gains no right that its section or the call that mapped it
/// did not give.
pub(super) fn protect(pd: u64, addr: u64, size: u64, wanted: u32) -> Option<Result<u32, u32>> {
    const INVALID_PROTECTION: u32 = 0xc000_0045;
    const SECTION_PROTECTION: u32 = 0xc000_004e;
    let start = addr & !(PAGE_SIZE - 1);
    let (_, limit, initial, kind, _) = fixed(pd, start)?;
    if size == 0 || size > limit - addr {
        return Some(Err(super::STATUS_INVALID_PARAMETER));
    }
    let end = align_up(addr + size, PAGE_SIZE);
    let access = match wanted {
        1 => 0,
        _ => match super::image_access(wanted) {
            Some(access) => access,
            None => return Some(Err(INVALID_PROTECTION)),
        },
    };
    let image = kind == SEC_IMAGE;
    if !image && (access & 4 != 0 || (access & 2 != 0 && wanted != initial)) {
        return Some(Err(SECTION_PROTECTION));
    }
    if !vma::lazy_files::settle(crate::memory::address::PhysAddr::new(pd), start, end) {
        return Some(Err(0xc000_0006)); // STATUS_IN_PAGE_ERROR
    }
    let old = page_protection(virtual_mem::read_pte(VirtAddr::new(start)));
    let known = with_views(|views| {
        views.iter_mut().find(|v| start >= v.base && start - v.base < v.size).map(|v| v.changed = true)
    });
    known.flatten()?;
    if image && access & 2 != 0 {
        virtual_mem::privatize_shared_pages(start, end);
    }
    Some(if virtual_mem::protect_user_pages(start, end, access) { Ok(old) } else { Err(super::STATUS_ACCESS_DENIED) })
}

pub(super) fn overlaps(base: u64, size: u64) -> bool {
    with_views(|views| {
        views
            .iter()
            .any(|v| base < v.base + v.size && v.base < base.saturating_add(size))
    })
    .unwrap_or(false)
}

pub(super) fn map(regs: &SyscallRegs, wanted: u64) -> Option<u64> {
    map_ex(regs, wanted, false)
}

pub(super) fn map_ex(regs: &SyscallRegs, wanted: u64, replace: bool) -> Option<u64> {
    let Some(handles::Object::Section(section, access)) = handles::lookup(regs.r10) else {
        write_user_u32(last_error_address(), 6);
        return None;
    };
    let offset = pair(regs.r8, regs.r9);
    let capacity = match &section.data {
        Backing::Fixed(data) => data.size,
        Backing::File(viewed) => viewed.file().size(),
        Backing::Image(image) => image.size,
        Backing::Reserved(limit, _) => *limit,
    };
    if replace && offset > capacity {
        write_user_u32(last_error_address(), 87);
        return None;
    }
    let remain = capacity.checked_sub(offset)?;
    let bytes = match stack_arg(regs, 5)? {
        0 if !replace => remain,
        n => n,
    };
    // A view selects its protection with FILE_MAP_READ / WRITE / COPY. Callers
    // may include standard object rights, e.g. READ_CONTROL, in the mask.
    // FILE_MAP_EXECUTE is not a section right and all mappings stay NX.
    let requested = security::Kind::Section.access(regs.rdx as u32);
    let Some(mode) = requested.and_then(|rights| {
        ViewMode::select(rights, access, section.attributes, section.writable)
    }) else {
        write_user_u32(last_error_address(), 5);
        return None;
    };
    // MapViewOfFile uses the existing handle. All current duplicates
    // and inherited handles retain its access and protection ceiling.
    let alignment = if replace { PAGE_SIZE } else { GRANULARITY };
    if offset % alignment != 0 || bytes == 0 || bytes > remain
        || (replace && (wanted == 0 || bytes % PAGE_SIZE != 0 || wanted.checked_add(bytes).is_none()))
    {
        write_user_u32(last_error_address(), 87);
        return None;
    }
    let size = align_up(bytes, PAGE_SIZE);
    if wanted % alignment != 0 {
        write_user_u32(last_error_address(), 1132); // ERROR_MAPPED_ALIGNMENT
        return None;
    }
    let wanted = (wanted != 0).then_some(wanted);
    // A replacement uses shared pages and cannot provide a private CoW view.
    if replace && mode == ViewMode::Copy {
        write_user_u32(last_error_address(), 50);
        return None;
    }
    // Large read-only snapshots retain their existing writable-view limit.
    if mode == ViewMode::Copy && size > vfs::shm::MAX_SHM_BYTES {
        write_user_u32(last_error_address(), 8);
        return None;
    }
    let pd = scheduler::current_thread_page_directory()?;
    let narrow = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    if replace && (narrow || !section.page_backed()) {
        write_user_u32(last_error_address(), 50);
        return None;
    }
    let base = match &section.data {
        backing if replace => {
            let Some((pages, from)) = replacement_pages(backing, offset, size) else {
                write_user_u32(last_error_address(), 8);
                return None;
            };
            vma::reservation::map_placeholder(pd, wanted?, size, pages, from, mode == ViewMode::SharedWrite)
        }
        Backing::Fixed(data) => map_fixed(pd, size, data, offset, mode, narrow, wanted),
        Backing::File(viewed) => reserve(pd, size, narrow, wanted).and_then(|base| {
            let prot = if mode == ViewMode::Copy { 3 } else { 1 };
            let known = vma::lazy_files::insert(pd, base, base + size, offset, prot, true, viewed.file().clone());
            if !known {
                vma::free_region64(pd, base, size);
            }
            known.then_some(base)
        }),
        Backing::Image(image) => match image.load() {
            Ok(pages) => map_fixed(pd, size, &pages, offset, mode, narrow, wanted),
            Err(error) => {
                write_user_u32(last_error_address(), error);
                return None;
            }
        },
        Backing::Reserved(_, pages) => vma::reservation::map_shared(
            pd, wanted, size, pages.clone(), offset, mode == ViewMode::SharedWrite, narrow,
        ),
    }
    .or_else(|| {
        // An occupied address is ERROR_INVALID_ADDRESS; nothing moves there.
        write_user_u32(last_error_address(), if wanted.is_some() { 487 } else { 8 });
        None
    })?;
    let view = View {
        base,
        size,
        offset,
        bytes,
        busy: false,
        replacement: replace,
        changed: false,
        section,
        mode,
    };
    if with_views(|views| {
        views.try_reserve(1).ok()?;
        views.push(view.clone());
        Some(())
    })
    .flatten()
    .is_none()
    {
        // Publishing the view failed. Restore the original placeholder in
        // place, without a gap another reservation could occupy.
        view.unmap(replace);
        write_user_u32(last_error_address(), 8);
        return None;
    }
    Some(base)
}

/// Reuse the same frames as ordinary aliases of a pagefile section. The
/// retained slice starts at the requested offset, so it maps from zero.
fn replacement_pages(
    backing: &Backing, offset: u64, size: u64,
) -> Option<(Arc<vma::reservation::SharedPages>, u64)> {
    match backing {
        Backing::Reserved(_, pages) => Some((pages.clone(), offset)),
        Backing::Fixed(data) => {
            let first = usize::try_from(offset / PAGE_SIZE).ok()?;
            let count = usize::try_from(size / PAGE_SIZE).ok()?;
            let frames = data.frames().get(first..first.checked_add(count)?)?;
            Some((vma::reservation::SharedPages::from_frames(frames)?, 0))
        }
        _ => None,
    }
}

/// Address space for a view, at `wanted` or anywhere.
fn reserve(pd: crate::memory::address::PhysAddr, size: u64, narrow: bool, wanted: Option<u64>) -> Option<u64> {
    let total = size + GRANULARITY - PAGE_SIZE;
    // A PE32 view must be addressable by the caller. Truncating a
    // high mapping would also leak its reservation and frame references.
    if let Some(base) = wanted {
        let end = base.checked_add(size)?;
        let image = with_modules(|modules| {
            modules.iter().any(|m| m.base < end && base < m.base + u64::from(m.size))
        })?;
        if image || !vma::alloc_fixed_region64(pd, base, size) {
            return None;
        }
        if virtual_mem::first_occupied_user_page(base, end) != end {
            vma::free_region64(pd, base, size);
            return None;
        }
        Some(base)
    } else {
        let start = if narrow {
            vma::alloc_region(pd, u32::try_from(total).ok()?).map(u64::from)
        } else {
            vma::alloc_region64(pd, total)
        }?;
        let base = align_up(start, GRANULARITY);
        vma::free_region64(pd, start, base - start);
        vma::free_region64(pd, base + size, start + total - (base + size));
        Some(base)
    }
}

fn map_fixed(
    pd: crate::memory::address::PhysAddr,
    size: u64,
    data: &vfs::shm::Object,
    offset: u64,
    mode: ViewMode,
    narrow: bool,
    wanted: Option<u64>,
) -> Option<u64> {
    let base = reserve(pd, size, narrow, wanted)?;

    // retain_shared_frame uses the same reference count as the fault
    // handler. The section keeps a separate pin while the first write
    // replaces the read-only CoW PTE with a private writable page.
    let flags = 4 | virtual_mem::page_nx_flag() | match mode {
        ViewMode::Read => virtual_mem::PTE_SHARED | virtual_mem::PTE_SHARED_READONLY,
        ViewMode::SharedWrite => virtual_mem::PTE_SHARED | 2,
        ViewMode::Copy => virtual_mem::PTE_COW,
    };
    for off in (0..size).step_by(PAGE_SIZE as usize) {
        let frame = data.frames()[((offset + off) / PAGE_SIZE) as usize];
        let pinned = virtual_mem::retain_shared_frame(frame);
        if !pinned || !virtual_mem::map_page(VirtAddr::new(base + off), frame, flags) {
            if pinned {
                virtual_mem::release_shared_frame(frame);
            }
            handlers::discard_process_pages(base, base + off);
            vma::free_region64(pd, base, size);
            return None;
        }
    }
    scheduler::adjust_current_user_pages((size / PAGE_SIZE) as i32);
    Some(base)
}

impl View {
    fn unmap(&self, preserve: bool) -> bool {
        if self.replacement {
            return scheduler::current_thread_page_directory().is_some_and(|pd| {
                if preserve {
                    vma::reservation::preserve_shared(pd, self.base)
                } else {
                    vma::reservation::unmap_shared(pd, self.base)
                }
            });
        }
        match &self.section.data {
            Backing::Fixed(_) | Backing::File(_) | Backing::Image(_) => unmap(self.base, self.size),
            Backing::Reserved(..) => scheduler::current_thread_page_directory()
                .is_some_and(|pd| vma::reservation::unmap_shared(pd, self.base)),
        }
    }

    // The pinned object survives CloseHandle. Only persist dirty pages and
    // never copy the zero-filled tail past the requested file range.
    /// The view as VirtualQuery reports it, in whole pages.
    fn pages(&self) -> u64 {
        self.bytes.next_multiple_of(PAGE_SIZE)
    }

    fn flush(&self, start: u64, end: u64) -> Option<()> {
        if self.mode != ViewMode::SharedWrite {
            return Some(());
        }
        let Some(Writer(id)) = self.section.writer.as_ref() else {
            return Some(()); // Anonymous views already share physical frames.
        };
        let Backing::Fixed(data) = &self.section.data else {
            return None;
        };
        let id = *id;
        // Neighbouring dirty pages go to the disk together.
        const BATCH: usize = 256 << 10;
        let mut buf = Vec::new();
        buf.try_reserve_exact(BATCH.min((end - start) as usize + 2 * PAGE_SIZE as usize)).ok()?;
        let mut first = 0;
        let mut store = |buf: &mut Vec<u8>, first: u64| {
            let done = buf.is_empty() || vfs::write_mapped(id, first, buf).ok() == Some(buf.len());
            buf.clear();
            done.then_some(())
        };
        for off in (start & !(PAGE_SIZE - 1)..end).step_by(PAGE_SIZE as usize) {
            if !virtual_mem::pte_is_dirty(VirtAddr::new(self.base + off))? {
                store(&mut buf, first)?;
                continue;
            }
            let n = (self.bytes - off).min(PAGE_SIZE) as usize;
            let pos = self.offset + off;
            let frame = data.frames()[(pos / PAGE_SIZE) as usize];
            let src = crate::memory::physmap::phys_to_virt(frame)?;
            if buf.is_empty() {
                first = pos;
            }
            // SAFETY: the Arc pins this frame throughout the copy. Disk I/O
            // gets a kernel-owned snapshot, never a borrowed user slice.
            buf.extend_from_slice(unsafe { core::slice::from_raw_parts(src, n) });
            if buf.len() + PAGE_SIZE as usize > buf.capacity().min(BATCH) {
                store(&mut buf, first)?;
            }
        }
        store(&mut buf, first)
    }
}

// Keep the reservation visible to VirtualFree throughout I/O. A concurrent
// unmap must not recycle a virtual address while we inspect its dirty bits.
fn writeback(addr: u64, count: u64, remove: bool, preserve: bool) -> Result<u64, u32> {
    let v = with_views(|views| {
        let v = views
            .iter_mut()
            .find(|v| addr >= v.base && addr - v.base < v.pages())
            .ok_or(487u32)?;
        if v.busy {
            return Err(170u32);
        }
        if (remove && addr != v.base) || count > v.pages() - (addr - v.base)
            || (preserve && !v.replacement)
        {
            return Err(87);
        }
        v.busy = true;
        Ok(v.clone())
    })
    .ok_or(487u32)??;
    let start = addr - v.base;
    let end = if count == 0 { v.bytes } else { (start + count).min(v.bytes) };
    let result = if v.flush(start, end).is_none() {
        Err(29)
    } else if remove && !v.unmap(preserve) {
        Err(487)
    } else {
        Ok(1)
    };
    with_views(|views| {
        if let Some(i) = views
            .iter()
            .position(|entry| entry.busy && entry.base == v.base)
        {
            if remove && result.is_ok() {
                views.swap_remove(i);
            } else {
                views[i].busy = false;
            }
        }
    });
    result
}

fn write_error(error: u32) -> u64 {
    write_user_u32(last_error_address(), error);
    0
}

pub(super) fn flush(addr: u64, count: u64, remove: bool) -> u64 {
    writeback(addr, count, remove, false).unwrap_or_else(write_error)
}

pub(super) fn unmap_ex(addr: u64, preserve: bool) -> u64 {
    writeback(addr, 0, true, preserve).unwrap_or_else(write_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_requires_read_access_and_a_file_section() {
        for writable in [false, true] {
            let select = |rights, kind| ViewMode::select(FILE_MAP_COPY, rights, kind, writable);
            assert_eq!(select(FILE_MAP_READ, SEC_FILE), Some(ViewMode::Copy));
            assert_eq!(select(1, SEC_FILE), None); // SECTION_QUERY
            assert_eq!(select(2, SEC_FILE), None); // SECTION_MAP_WRITE
            for kind in [0x0100_0000, 0x1100_0000, 0x0400_0000, 0x0800_0000] {
                assert_eq!(select(FILE_MAP_READ, kind), None);
            }
        }
        assert_eq!(ViewMode::Copy.protection(), PAGE_WRITECOPY);
    }

    #[test]
    fn only_an_image_can_be_mapped_without_rights() {
        for kind in [SEC_IMAGE, 0x1100_0000] {
            assert_eq!(ViewMode::select(0, 0xf001f, kind, false), Some(ViewMode::Read));
        }
        for kind in [SEC_FILE, 0x0400_0000, 0x0800_0000] {
            assert_eq!(ViewMode::select(0, 0xf001f, kind, true), None);
        }
    }

    #[test]
    fn only_a_file_can_be_read_with_the_right_to_execute() {
        assert_eq!(readable(0x20, true), 2);
        assert_eq!(readable(0x20, false), 0x20); // refused by its caller
        for protection in [0x10, 0x40, 0x80, 0x22] {
            assert_eq!(readable(protection, true), protection);
        }
    }

    #[test]
    fn copy_does_not_change_shared_access_checks() {
        let select = |requested, writable| ViewMode::select(requested, 0xf001f, SEC_FILE, writable);
        assert_eq!(select(4, false), Some(ViewMode::Read));
        assert_eq!(select(2, false), None);
        assert_eq!(select(0xf001f, false), None);
        assert_eq!(select(0xf001f, true), Some(ViewMode::SharedWrite));
    }
}
