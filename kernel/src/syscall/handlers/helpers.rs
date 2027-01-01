//! Shared helper functions used by all syscall handler modules.
//!
//! These are `pub(super)` so they're accessible within the `handlers` module
//! but not exported outside it.

use crate::memory::address::VirtAddr;
use alloc::string::String;
use alloc::vec::Vec;

/// Make a relative path absolute using the current thread's working directory.
/// Normalizes `.` and `..` components so e.g. `"."` resolves to the CWD itself.
pub(crate) fn resolve_path(path: &str) -> String {
    let abs = if path.starts_with('/') {
        String::from(path)
    } else {
        let mut cwd_buf = [0u8; 512];
        let cwd_len = crate::task::scheduler::current_thread_cwd(&mut cwd_buf);
        let cwd = core::str::from_utf8(&cwd_buf[..cwd_len]).unwrap_or("/");
        if cwd == "/" || cwd.is_empty() {
            alloc::format!("/{}", path)
        } else {
            alloc::format!("{}/{}", cwd, path)
        }
    };
    let path = crate::fs::path::normalize(&abs);
    former_place(&path).unwrap_or(path)
}

/// The personal folders of the administrator were in `/` before. The old names
/// lead to the new place. A folder that is still there has not been taken over
/// yet and stays reachable.
fn former_place(path: &str) -> Option<String> {
    use crate::task::{abi::AbiPersonality, scheduler};
    let real = libuserdirs::former(path)?;
    if scheduler::current_thread_uid() != 0 || scheduler::current_thread_abi() != AbiPersonality::AnyOs {
        return None;
    }
    let end = path[1..].find('/').map_or(path.len(), |at| at + 1);
    matches!(crate::fs::vfs::lstat(&path[..end]), Err(crate::fs::vfs::FsError::NotFound)).then_some(real)
}

/// The same for a file whose content a program changes. Links are
/// followed here, so that the checks see the file behind them.
pub(crate) fn resolve_target(path: &str) -> Result<String, u32> {
    crate::fs::vfs::follow::target(&resolve_path(path)).map_err(fs_err)
}

/// The same for a name that a program creates, renames or removes, or gives
/// other rights. A link at the end is such a name itself.
pub(crate) fn resolve_name(path: &str) -> Result<String, u32> {
    crate::fs::vfs::follow::name(&resolve_path(path)).map_err(fs_err)
}

/// Convert an FsError into a negated-errno return value.
/// Convention: success = 0, error = (-errno) as u32.
/// The libc side checks `(int)ret < 0` and does `errno = -(int)ret`.
pub(crate) fn fs_err(e: crate::fs::vfs::FsError) -> u32 {
    use crate::fs::vfs::FsError;
    let errno: i32 = match e {
        FsError::NotFound => 2,           // ENOENT
        FsError::PermissionDenied => 13,  // EACCES
        FsError::ReadOnly => 30, // EROFS
        FsError::Sealed => 1, // EPERM
        FsError::Busy => 16, // EBUSY
        FsError::AlreadyExists => 17,     // EEXIST
        FsError::NotADirectory => 20,     // ENOTDIR
        FsError::IsADirectory => 21,      // EISDIR
        FsError::NoSpace => 28,           // ENOSPC
        FsError::IoError | FsError::HardLink(_) => 5,            // EIO
        FsError::InvalidPath => 22,       // EINVAL
        FsError::TooManyOpenFiles => 24,  // EMFILE
        FsError::BadFd => 9,              // EBADF
        FsError::DirectoryNotEmpty => 39, // ENOTEMPTY
        FsError::NotSupported => 95,      // ENOTSUP / EOPNOTSUPP
    };
    (-errno) as u32
}

/// Validate that a user pointer is in user address space (below kernel half).
/// Returns false if the pointer is NULL, in kernel space, or if ptr+len overflows.
#[inline]
pub(crate) fn is_valid_user_ptr(ptr: u64, len: u64) -> bool {
    if ptr == 0 {
        return false;
    }
    // User space is below 0x0000_8000_0000_0000 (canonical lower half)
    let end = ptr.checked_add(len);
    match end {
        Some(e) => e <= 0x0000_8000_0000_0000,
        None => false, // overflow
    }
}

/// Another thread can give a page back with MADV_DONTNEED as soon as it is
/// there. So often is it brought back before the check fails.
const RETRIES: usize = 8;

/// Check that a user-space address is both in valid user range AND that the
/// page containing it is actually mapped in the current page table.
/// This prevents kernel page faults when userspace unmaps pages between
/// validation and access (TOCTOU).
#[inline]
fn is_user_page_accessible(addr: u64) -> bool {
    if !is_valid_user_ptr(addr, 1) {
        return false;
    }
    for _ in 0..RETRIES {
        if readable_now(addr) {
            return true;
        }
        if !crate::memory::virtual_mem::handle_user_mmap_demand_page(addr) {
            return false;
        }
    }
    readable_now(addr)
}

/// Memory without access for the program is present as well: pages it has
/// locked with PROT_NONE, and pages of the kernel in the lowest 64 MiB.
#[inline]
fn readable_now(addr: u64) -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::memory::virtual_mem::user_page_present(addr, false);
    #[cfg(not(target_arch = "x86_64"))]
    crate::memory::virtual_mem::virt_to_phys(VirtAddr(addr)).is_some()
}

/// Check that a user-space range is valid and currently mapped in the active
/// address space. The first page and every crossed 4 KiB page boundary are
/// probed before callers dereference user memory.
pub(crate) fn is_user_range_accessible(ptr: u64, len: u64) -> bool {
    if len == 0 || !is_valid_user_ptr(ptr, len) || !is_user_page_accessible(ptr) {
        return false;
    }

    let last = ptr + len - 1;
    let mut page = (ptr & !0xFFF).saturating_add(0x1000);
    while page <= last {
        if !is_user_page_accessible(page) {
            return false;
        }
        page = page.saturating_add(0x1000);
        if page == 0 {
            return false;
        }
    }
    true
}

/// Bring the page of `addr` into the current address space, for a debugger.
#[cfg(target_arch = "x86_64")]
pub(crate) fn fault_in(addr: u64) {
    if !is_user_range_accessible(addr, 1)
        && crate::memory::user_vmap::fault_diag::DLL_RANGE.contains(&addr)
    {
        let saved = crate::arch::hal::save_and_disable_interrupts();
        crate::task::dll::handle_dll_demand_page(addr);
        crate::arch::hal::restore_interrupt_state(saved);
    }
}

/// Copy a bounded byte slice from user memory into kernel-owned storage.
///
/// Returns `None` if the pointer is invalid, unmapped, or the requested length
/// exceeds `max_len`. Every crossed page is validated before dereference.
pub(crate) fn copy_user_bytes(ptr: u64, len: usize, max_len: usize) -> Option<Vec<u8>> {
    if len == 0 || len > max_len {
        return None;
    }
    let mut out = Vec::new();
    append_user_bytes(&mut out, ptr, len).then_some(out)
}

/// Append `len` bytes of the program to `out`. False if they are not all
/// readable, `out` is as before then.
pub(crate) fn append_user_bytes(out: &mut Vec<u8>, ptr: u64, len: usize) -> bool {
    for _ in 0..RETRIES {
        // Validate the whole range (first page + every crossed page boundary)
        // once, then bulk-copy.
        if !is_user_range_accessible(ptr, len as u64) {
            return false;
        }
        if out.try_reserve(len).is_err() {
            return false;
        }
        // SAFETY: there is room for `len` bytes, all written before set_len.
        unsafe {
            if copy_checked(out.as_mut_ptr().add(out.len()), ptr as usize as *const u8, len) {
                out.set_len(out.len() + len);
                return true;
            }
        }
    }
    false
}

/// Fill `out` from the program without memory from the heap. False if not all
/// of it is readable.
#[inline]
pub(crate) fn read_user_into(out: &mut [u8], ptr: u64) -> bool {
    for _ in 0..RETRIES {
        if !is_user_range_accessible(ptr, out.len() as u64) {
            return false;
        }
        // SAFETY: the range of the program was checked, and `out` has the room.
        if unsafe { copy_checked(out.as_mut_ptr(), ptr as usize as *const u8, out.len()) } {
            return true;
        }
    }
    false
}

/// A value of `N` bytes of the program, such as a number or a small structure.
#[inline]
pub(crate) fn read_user_array<const N: usize>(ptr: u64) -> Option<[u8; N]> {
    let mut out = [0; N];
    read_user_into(&mut out, ptr).then_some(out)
}

/// How a terminated string of the program compares to `text`, byte by byte.
/// Nothing if it does not end within `most` bytes or cannot be read.
pub(crate) fn compare_user_cstr(ptr: u64, text: &[u8], most: usize) -> Option<core::cmp::Ordering> {
    let mut chunk = [0u8; 32];
    let mut done = 0;
    while done < most {
        let at = ptr.checked_add(done as u64)?;
        // The page after the end of the string may be missing.
        let n = (4096 - (at as usize & 4095)).min(chunk.len()).min(most - done);
        if !read_user_into(&mut chunk[..n], at) {
            return None;
        }
        for (i, &byte) in chunk[..n].iter().enumerate() {
            // The end sorts before every other byte.
            let wanted = text.get(done + i).copied().unwrap_or(0);
            if byte != wanted || byte == 0 {
                return Some(byte.cmp(&wanted));
            }
        }
        done += n;
    }
    None
}

/// Copy between the kernel and a range of the program that was just checked.
/// False if another thread has taken a page away since.
#[inline]
unsafe fn copy_checked(to: *mut u8, from: *const u8, len: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::memory::user_copy::copy(to, from, len);
    #[cfg(not(target_arch = "x86_64"))]
    {
        core::ptr::copy_nonoverlapping(from, to, len);
        true
    }
}

/// A user output buffer must allow stores, including after a potential
/// CoW fault. A mapped but read-only page is not an output buffer.
pub(crate) fn is_user_range_writable(ptr: u64, len: u64) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        if len == 0 || !is_valid_user_ptr(ptr, len) {
            return false;
        }
        // The permission check already walks the page tables and requires a
        // present user mapping. Only a miss needs the demand-paging path.
        for page in ((ptr & !4095)..(ptr + len)).step_by(4096) {
            let mut writable = false;
            for _ in 0..RETRIES {
                writable = crate::memory::virtual_mem::user_page_writable(page);
                if writable {
                    break;
                }
                if !is_user_page_accessible(page.max(ptr)) {
                    return false;
                }
            }
            if !writable {
                return false;
            }
        }
        true
    }
    #[cfg(not(target_arch = "x86_64"))]
    is_user_range_accessible(ptr, len)
}

/// Copy a bounded kernel byte slice into user memory.
///
/// Returns `false` if the destination is invalid, unmapped, or the requested
/// length exceeds `max_len`. Every crossed page is validated before write.
pub(crate) fn copy_to_user_bytes(ptr: u64, data: &[u8], max_len: usize) -> bool {
    let len = data.len();
    if len == 0 || len > max_len {
        return false;
    }
    // Validate the whole destination range once, then bulk-copy.
    for _ in 0..RETRIES {
        if !is_user_range_writable(ptr, len as u64) {
            return false;
        }
        // SAFETY: the range lies in the lower half, `data` in the kernel.
        if unsafe { copy_checked(ptr as usize as *mut u8, data.as_ptr(), len) } {
            return true;
        }
    }
    false
}

/// Read a null-terminated string from user memory (max 4096 bytes).
/// Returns None if the pointer is invalid or the page is not mapped.
///
/// Validates page mapping at the initial pointer and at every 4K page boundary
/// to prevent kernel page faults from unmapped user pages.
/// Uses safe UTF-8 validation on untrusted user data.
pub(crate) fn read_user_str_safe(ptr: u64) -> Option<&'static str> {
    if !is_user_page_accessible(ptr) {
        return None;
    }
    let p = ptr as usize as *const u8;
    let mut len = 0usize;
    unsafe {
        while len < 4096 {
            // Validate each page boundary we cross
            if len > 0 && ((ptr + len as u64) & 0xFFF) == 0 {
                if !is_user_page_accessible(ptr + len as u64) {
                    break;
                }
            }
            if *p.add(len) == 0 {
                break;
            }
            len += 1;
        }
        let slice = core::slice::from_raw_parts(p, len);
        match core::str::from_utf8(slice) {
            Ok(s) => Some(s),
            Err(_) => None,
        }
    }
}

/// Read a null-terminated string from user memory (max 4096 bytes).
/// Returns "" if the pointer is invalid (NULL, kernel space, or unmapped page).
///
/// Validates page mapping at the initial pointer and at every 4K page boundary
/// to prevent kernel page faults from unmapped user pages.
/// Uses safe UTF-8 validation on untrusted user data.
pub(crate) unsafe fn read_user_str(ptr: u64) -> &'static str {
    if !is_user_page_accessible(ptr) {
        return "";
    }
    let p = ptr as usize as *const u8;
    let mut len = 0usize;
    while len < 4096 {
        // Validate each page boundary we cross
        if len > 0 && ((ptr + len as u64) & 0xFFF) == 0 {
            if !is_user_page_accessible(ptr + len as u64) {
                break;
            }
        }
        if *p.add(len) == 0 {
            break;
        }
        len += 1;
    }
    let slice = core::slice::from_raw_parts(p, len);
    match core::str::from_utf8(slice) {
        Ok(s) => s,
        Err(_) => "",
    }
}
