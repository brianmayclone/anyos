//! Screen memory that the desktop mapped into programs. When the desktop has
//! ended, none of them may see or draw on the login screen and the session
//! of the next user, even if the program itself goes on.

use alloc::vec::Vec;

use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem::{map_page_in_pd, unmap_page_in_pd, PTE_PRIVATE_DEVICE, PTE_VRAM};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::thread_page_directory;

struct Grant {
    space: PhysAddr,
    base: u64,
    pages: usize,
}

static GRANTS: Spinlock<Vec<Grant>> = Spinlock::new(Vec::new());

impl Grant {
    fn unmap(&self) {
        for i in 0..self.pages {
            unmap_page_in_pd(self.space, VirtAddr::new(self.base + (i * 4096) as u64));
        }
    }
}

/// Maps the frames at `base` in the process of the thread. The lock is held
/// from the lookup on: an address space that ends meanwhile waits in
/// `space_ended`, so no entry ever names a reused page directory.
pub(super) fn map(tid: u32, base: u64, frames: &[u64]) -> bool {
    let mut grants = GRANTS.lock();
    let Some(space) = thread_page_directory(tid) else { return false };
    match grants.iter_mut().find(|g| g.space == space && g.base == base) {
        Some(grant) => grant.pages = grant.pages.max(frames.len()),
        None => grants.push(Grant { space, base, pages: frames.len() }),
    }
    // PTE_VRAM keeps process cleanup from freeing frames of the device. A
    // copy of the process would have no entry here, so it gets no mapping.
    let flags = 0x0F | PTE_VRAM | PTE_PRIVATE_DEVICE;
    for (i, &frame) in frames.iter().enumerate() {
        let address = VirtAddr::new(base + (i * 4096) as u64);
        if !map_page_in_pd(space, address, PhysAddr::new(frame), flags) {
            return false;
        }
    }
    true
}

pub(super) fn revoke(tid: u32, base: u64) -> bool {
    let mut grants = GRANTS.lock();
    let Some(space) = thread_page_directory(tid) else { return false };
    let Some(i) = grants.iter().position(|g| g.space == space && g.base == base) else { return false };
    grants.swap_remove(i).unmap();
    drop(grants);
    crate::arch::x86::smp::flush_every_address_space();
    true
}

/// The tables of this address space are about to be released.
pub(super) fn space_ended(space: u64) {
    GRANTS.lock().retain(|g| g.space.as_u64() != space);
}

/// The desktop has ended. Returns once no processor can use the memory.
pub(super) fn revoke_all() {
    let mut grants = GRANTS.lock();
    if grants.is_empty() {
        return;
    }
    for grant in grants.drain(..) {
        grant.unmap();
    }
    drop(grants);
    crate::arch::x86::smp::flush_every_address_space();
}
