//! Memory of the process behind a handle: ReadProcessMemory,
//! WriteProcessMemory and the Ex functions of virtual memory. The handle
//! carries the rights. Who may get one is decided when a process is opened.

use super::{
    align_up, entry_protection, handles, image_region, last_error_address, page_protection, query_image_memory,
    read_user_u64, write_user_u32, write_user_u64, PAGE_SIZE, WXE_PROCESSES,
};
use crate::memory::{
    address::PhysAddr,
    virtual_mem::{self, debug_access::{access, Access}, foreign},
    vma::{self, reservation},
};
use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::task::scheduler;

pub(super) const MEMORY: u32 = 0x031c;

const VM_OPERATION: u32 = 0x08;
const VM_READ: u32 = 0x10;
const VM_WRITE: u32 = 0x20;
const LIMITED_QUERY: u32 = 0x1000;

const ACCESS_DENIED: u32 = 5;
const NO_MEMORY: u32 = 8;
const PARTIAL_COPY: u32 = 299;
const BAD_PARAMETER: u32 = 87;
const NO_ACCESS: u32 = 998;
const USER_END: u64 = 1 << 47;

/// `args` holds four numbers, see the operations. The result is the last
/// number of the operation or 1, and 0 after an error.
pub(super) fn memory(handle: u64, op: u32, args: u64) -> u64 {
    match run(handle, op, args) {
        Ok(value) => value,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            0
        }
    }
}

fn run(handle: u64, op: u32, args: u64) -> Result<u64, u32> {
    let mut a = [0u64; 4];
    for (i, value) in a.iter_mut().enumerate() {
        *value = args.checked_add(8 * i as u64).and_then(read_user_u64).ok_or(NO_ACCESS)?;
    }
    let [address, second, third, fourth] = a;
    let space = |right| handles::process_space(handle, right);
    match op {
        0 => copy(space(VM_READ)?, address, second, third, fourth, false),
        1 => copy(space(VM_WRITE | VM_OPERATION)?, address, second, third, fourth, true),
        2 => match query_image_memory(space(LIMITED_QUERY)?, address, second, third) {
            0 => Err(BAD_PARAMETER),
            bytes => Ok(bytes),
        },
        3 => protect(space(VM_OPERATION)?, address, second, page_protection(third as u32), fourth),
        4 => allocate(space(VM_OPERATION)?, address, second, third as u32, page_protection(fourth as u32)),
        5 => free(space(VM_OPERATION)?, address, second, third as u32),
        _ => Err(BAD_PARAMETER),
    }
}

/// Access within one page. Rights of the page itself stay in force, except
/// that program code can be written, as in Windows.
fn page_access(pd: PhysAddr, address: u64, data: &mut [u8], write: bool) -> Result<(), u32> {
    const COPIED: u64 = virtual_mem::PTE_COW;
    loop {
        let mut flush = false;
        let done = vma::with_space(pd, || {
            let page = address & !(PAGE_SIZE - 1);
            let entry = foreign::entry(pd, page);
            if write && entry & 5 == 5 {
                let writable = entry & 2 != 0 || foreign::copies_on_write(entry);
                if !writable && matches!(entry_protection(entry), 0x02) {
                    return Err(NO_ACCESS);
                }
                flush = entry & COPIED != 0;
            }
            Ok(access(pd.as_u64(), address, data, write))
        });
        match done.unwrap_or(Err(PARTIAL_COPY))? {
            Access::Done => {
                if flush {
                    virtual_mem::finish_cow_writes();
                    crate::arch::x86::smp::flush_every_address_space();
                }
                return Ok(());
            }
            Access::Busy => core::hint::spin_loop(),
            Access::Denied => return Err(ACCESS_DENIED),
            // Not loaded from its file so far.
            Access::Absent if !write && let Some(read) = vma::lazy_files::peek(pd, address, data) => {
                return read.then_some(()).ok_or(PARTIAL_COPY);
            }
            Access::Absent if write && let Some(there) = vma::lazy_files::bring(pd, address) => {
                if !there {
                    return Err(PARTIAL_COPY);
                }
            }
            Access::Absent => match virtual_mem::demand_foreign_page(pd, address) {
                Some(true) => scheduler::adjust_space_user_pages(pd, 1),
                Some(false) => {}
                None => return Err(PARTIAL_COPY),
            },
        }
    }
}

/// Read memory of another process into the kernel.
pub(super) fn fetch(pd: u64, address: u64, out: &mut [u8]) -> Result<(), u32> {
    let mut at = address;
    let mut rest = out;
    while !rest.is_empty() {
        let n = rest.len().min((PAGE_SIZE - at % PAGE_SIZE) as usize);
        let (part, after) = rest.split_at_mut(n);
        page_access(PhysAddr::new(pd), at, part, false)?;
        at += n as u64;
        rest = after;
    }
    Ok(())
}

/// Write to memory of another process.
pub(super) fn store(pd: u64, address: u64, data: &[u8]) -> Result<(), u32> {
    let mut at = address;
    let mut rest = data;
    while !rest.is_empty() {
        let n = rest.len().min((PAGE_SIZE - at % PAGE_SIZE) as usize);
        page_access(PhysAddr::new(pd), at, &mut rest[..n].to_vec(), true)?;
        at += n as u64;
        rest = &rest[n..];
    }
    Ok(())
}

/// The number of bytes goes to `count`, also if only a part was there.
fn copy(pd: u64, address: u64, buffer: u64, bytes: u64, count: u64, write: bool) -> Result<u64, u32> {
    if address.checked_add(bytes).is_none_or(|end| end > USER_END) {
        return Err(if write { NO_ACCESS } else { PARTIAL_COPY });
    }
    let pd = PhysAddr::new(pd);
    let mut done = 0;
    let mut result = Ok(1);
    while done < bytes {
        let at = address + done;
        let n = (bytes - done).min(PAGE_SIZE - at % PAGE_SIZE) as usize;
        let step = if write {
            copy_user_bytes(buffer + done, n, n).ok_or(NO_ACCESS)
                .and_then(|mut data| page_access(pd, at, &mut data, true))
        } else {
            let mut data = alloc::vec![0u8; n];
            page_access(pd, at, &mut data, false)
                .and_then(|()| copy_to_user_bytes(buffer + done, &data, n).then_some(()).ok_or(NO_ACCESS))
        };
        if let Err(error) = step {
            result = Err(error);
            break;
        }
        done += n as u64;
    }
    if count != 0 && !write_user_u64(count, done) {
        return Err(NO_ACCESS);
    }
    result
}

fn protect(pd: u64, address: u64, size: u64, protection: u32, old: u64) -> Result<u64, u32> {
    let start = address & !(PAGE_SIZE - 1);
    let end = address.checked_add(size).filter(|&end| size != 0 && end <= USER_END).ok_or(BAD_PARAMETER)?;
    let end = align_up(end, PAGE_SIZE);
    let space = PhysAddr::new(pd);
    let before = if let Some((_, limit)) = image_region(pd, address) {
        let prot = super::image_access(protection).ok_or(BAD_PARAMETER)?;
        if end > limit {
            return Err(BAD_PARAMETER);
        }
        if !vma::lazy_files::settle_other(space, start, end) {
            return Err(PARTIAL_COPY);
        }
        vma::with_space(space, || {
            let of = |page| entry_protection(foreign::entry(space, page));
            let present = (start..end).step_by(PAGE_SIZE as usize).all(|page| of(page) != 0);
            let before = of(start);
            (present && foreign::protect(space, start, end, prot)).then_some(before)
        })
        .flatten()
        .ok_or(ACCESS_DENIED)?
    } else {
        reservation::protect(space, start, end, protection).ok_or(BAD_PARAMETER)?
    };
    if write_user_u32(old, before) { Ok(1) } else { Err(NO_ACCESS) }
}

fn allocate(pd: u64, address: u64, size: u64, kind: u32, protection: u32) -> Result<u64, u32> {
    const COMMIT: u32 = 0x1000;
    const RESERVE: u32 = 0x2000;
    const TOP_DOWN: u32 = 0x10_0000;
    let top_down = kind & TOP_DOWN != 0;
    let kind = kind & !TOP_DOWN;
    let kind = if address == 0 && kind == COMMIT { COMMIT | RESERVE } else { kind };
    let reserve = kind & RESERVE != 0;
    let start = if reserve { address & !0xffff } else { address & !(PAGE_SIZE - 1) };
    let end = address.checked_add(size).filter(|&end| size != 0 && end <= USER_END).ok_or(BAD_PARAMETER)?;
    let end = align_up(end, PAGE_SIZE);
    if kind & !(COMMIT | RESERVE) != 0 || kind == 0 || !matches!(protection, 1 | 2 | 4 | 0x10 | 0x20 | 0x40) {
        return Err(BAD_PARAMETER);
    }
    let narrow = {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd).ok_or(ACCESS_DENIED)?;
        if reserve && address != 0
            && process.modules.iter().any(|m| m.base < end && start < m.base + u64::from(m.size))
        {
            return Err(487); // ERROR_INVALID_ADDRESS
        }
        process.pe32_imports.is_some()
    };
    // The allocator of PE32 processes only knows data pages.
    if narrow && !matches!(protection, 1 | 2 | 4) {
        return Err(50);
    }
    let space = PhysAddr::new(pd);
    if reserve {
        let wanted = (address != 0).then_some(start);
        reservation::reserve(space, wanted, end - start, protection, kind & COMMIT != 0, narrow, top_down)
            .ok_or(if wanted.is_some() { 487 } else { NO_MEMORY })
    } else if reservation::commit(space, start, end, protection) {
        Ok(start)
    } else if reservation::over_limit(space, start, end) {
        Err(NO_MEMORY)
    } else {
        Err(487)
    }
}

fn free(pd: u64, address: u64, size: u64, kind: u32) -> Result<u64, u32> {
    let space = PhysAddr::new(pd);
    let done = match kind {
        0x8000 => size == 0 && reservation::release(space, address), // MEM_RELEASE
        0x4000 => reservation::decommit(space, address, size).is_some(), // MEM_DECOMMIT
        _ => false,
    };
    if done { Ok(1) } else { Err(BAD_PARAMETER) }
}
