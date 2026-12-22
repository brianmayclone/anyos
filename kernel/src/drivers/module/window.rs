//! Kernel address range for device memory and page lists of modules.
use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, virtual_mem, FRAME_SIZE,
};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

/// Own top level entry, between the physical map and the Windows drivers.
const BASE: u64 = 0xffff_e800_0000_0000;
const END: u64 = BASE + (1 << 39);
const PAGE: u64 = FRAME_SIZE as u64;

struct Space {
    next: u64,
    /// Sorted, never adjacent: address and bytes.
    free: Vec<(u64, u64)>,
}
static SPACE: Spinlock<Space> = Spinlock::new(Space { next: BASE + PAGE, free: Vec::new() });

/// Address spaces copy the top level of the kernel half once. Its entry for
/// this window therefore has to exist before the first process.
pub fn prepare() -> bool {
    let Some(frame) = physical::alloc_frame() else { return false };
    virtual_mem::map_page(VirtAddr::new(BASE), frame, virtual_mem::page_nx_flag())
}

/// One unmapped page follows every mapping.
fn take(bytes: u64) -> Option<u64> {
    let bytes = bytes.checked_add(PAGE)?;
    let mut space = SPACE.lock();
    if let Some(i) = space.free.iter().position(|f| f.1 >= bytes) {
        let (at, size) = space.free[i];
        if size == bytes {
            space.free.remove(i);
        } else {
            space.free[i] = (at + bytes, size - bytes);
        }
        return Some(at);
    }
    let at = space.next;
    space.next = at.checked_add(bytes).filter(|&end| end <= END)?;
    Some(at)
}

fn give(at: u64, bytes: u64) {
    let bytes = bytes + PAGE;
    let mut space = SPACE.lock();
    let i = space.free.partition_point(|f| f.0 < at);
    let joins_next = space.free.get(i).is_some_and(|f| at + bytes == f.0);
    if i > 0 && space.free[i - 1].0 + space.free[i - 1].1 == at {
        space.free[i - 1].1 += bytes;
        if joins_next {
            let next = space.free.remove(i);
            space.free[i - 1].1 += next.1;
        }
    } else if joins_next {
        space.free[i] = (at, bytes + space.free[i].1);
    } else if space.free.try_reserve(1).is_ok() {
        // Without memory for the entry the range is only lost.
        space.free.insert(i, (at, bytes));
    }
}

fn unmap_pages(at: u64, pages: u64) {
    for i in 0..pages {
        virtual_mem::unmap_page(VirtAddr::new(at + i * PAGE));
    }
    crate::arch::x86::smp::flush_shared_kernel_mappings();
}

pub fn map(pages: usize, caching: i32, address: impl Fn(usize) -> u64) -> Option<u64> {
    let kind = match caching {
        0 => 0,
        1 => 1 << 3,          // PAT entry 1, write combining
        2 => 1 << 3 | 1 << 4, // PAT entry 3, uncached
        _ => return None,
    };
    let bytes = (pages as u64).checked_mul(PAGE).filter(|&b| b != 0)?;
    let at = take(bytes)?;
    let flags = 1 << 1 | kind | virtual_mem::page_nx_flag();
    for i in 0..pages {
        let physical = address(i);
        let target = VirtAddr::new(at + i as u64 * PAGE);
        if physical % PAGE != 0 || !virtual_mem::map_page(target, PhysAddr::new(physical), flags) {
            unmap_pages(at, i as u64);
            give(at, bytes);
            return None;
        }
    }
    Some(at)
}

pub fn unmap(address: u64, bytes: u64) {
    let at = address & !(PAGE - 1);
    let end = address.saturating_add(bytes).min(END).next_multiple_of(PAGE);
    if bytes == 0 || at <= BASE || end >= END {
        crate::serial_println!("Module: invalid unmap of {:#x}", address);
        return;
    }
    unmap_pages(at, (end - at) / PAGE);
    give(at, end - at);
}
