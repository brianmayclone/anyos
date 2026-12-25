//! Guest RAM slots backed by pinned userspace mappings. With SVM a page of a
//! machine of /dev/kvm gets pinned when the guest first uses it, so that it
//! only takes the memory it needs, as on Linux. Others pin whole slots. The VM owns
//! the pins, even if the submitting process unmaps the original address or
//! leaves an inherited descriptor behind. Destroy nested tables before pins.
use super::{svm, virt_type, vmx, VirtType};
use crate::memory::{address::PhysAddr, physical, virtual_mem};
use alloc::vec::Vec;

/// Emulators map many small buffers of the graphics card one by one.
pub(crate) const MAX_SLOTS: u32 = 512;

pub(super) struct Region {
    slot: u32,
    start: u64,
    end: u64,
    /// Address of the memory in the program that runs the machine
    user: u64,
    /// Writes of the guest end at the program otherwise
    writable: bool,
    /// Zero for a page that the guest has not used yet
    frames: Vec<u64>,
}

/// How many pages a machine gets at once
const AROUND: usize = 16;

pub(super) enum Page {
    /// Not in a slot, the address belongs to a device
    Outside,
    Mapped,
    /// First page of the guest and of the program around the wanted one, a bit
    /// for each page from there that the guest does not have yet, and the
    /// index of the wanted one
    Missing(u64, u64, u32, usize),
}

impl Drop for Region {
    fn drop(&mut self) {
        for &frame in self.frames.iter().filter(|&&frame| frame != 0) {
            virtual_mem::release_shared_frame(PhysAddr::new(frame));
        }
    }
}

#[derive(Default)]
pub(super) struct Slots {
    ram: Vec<Region>,
    tss: Option<core::ops::Range<u64>>,
}

impl Slots {
    // Publish a pvclock record from under the VM lock. The 32-bit version
    // must change atomically even if a reader runs on another CPU.
    pub(super) fn publish(&self, gpa: u64, bytes: &mut [u8]) -> bool {
        if gpa & 3 != 0 || bytes.len() < 4 || bytes.len() > 32 {
            return false;
        }
        let Some(end) = gpa.checked_add(bytes.len() as u64) else {
            return false;
        };
        let Some(region) = self.ram.iter().find(|r| r.start <= gpa && end <= r.end) else {
            return false;
        };
        let start = (gpa - region.start) as usize;
        if !region.writable || region.frames[start >> 12] == 0 || region.frames[(end - 1 - region.start) as usize >> 12] == 0 {
            return false;
        }
        let addr = super::phys_to_virt(region.frames[start >> 12] + (start & 4095) as u64);
        let seq = unsafe { &*(addr as *const core::sync::atomic::AtomicU32) };
        use core::sync::atomic::Ordering;
        let odd = seq.load(Ordering::Relaxed).wrapping_add(1) | 1;
        seq.store(odd, Ordering::SeqCst);
        let ok = self.port_bytes(gpa + 4, &mut bytes[4..], true);
        seq.store(odd.wrapping_add(1), Ordering::Release);
        ok
    }

    // Limit a firmware port transaction to a small, single-slot range.
    // The backend holds its lock, so the frames cannot be unmapped here.
    pub(super) fn port_bytes(&self, gpa: u64, bytes: &mut [u8], write: bool) -> bool {
        let Some(end) = gpa.checked_add(bytes.len() as u64) else {
            return false;
        };
        let Some(region) = self.ram.iter().find(|r| r.start <= gpa && end <= r.end) else {
            return false;
        };
        let start = (gpa - region.start) as usize;
        if bytes.is_empty() || write && !region.writable || region.frames[start >> 12..=(start + bytes.len() - 1) >> 12].contains(&0) {
            return false;
        }
        for (i, b) in bytes.iter_mut().enumerate() {
            let at = start + i;
            let ptr = super::phys_to_virt(region.frames[at >> 12] + (at & 4095) as u64) as *mut u8;
            unsafe {
                if write {
                    ptr.write_volatile(*b)
                } else {
                    *b = ptr.read_volatile()
                }
            }
        }
        true
    }

    /// Linux KVM API 4.36 reserves three guest pages below 4 GiB.
    /// SVM supports real mode directly and does not populate a fake TSS.
    pub(super) fn reserve_tss(&mut self, start: u64) -> bool {
        let end = start.saturating_add(3 * 4096);
        if start & 4095 != 0
            || end > 1 << 32
            || self.ram.iter().any(|r| r.start < end && start < r.end)
        {
            return false;
        }
        self.tss = Some(start..end);
        true
    }

    pub(super) fn remove(&mut self, root: u64, slot: u32) -> Option<Region> {
        let i = self.ram.iter().position(|r| r.slot == slot)?;
        let region = &self.ram[i];
        if !super::ept::remove_guest_pages(root, region.start, &region.frames) {
            return None;
        }
        super::ept::forget_translations();
        Some(self.ram.swap_remove(i))
    }

    /// Caller holds the backend VM lock and has checked that no vCPU runs.
    pub(super) fn map(&mut self, root: u64, region: Region) -> bool {
        if self
            .ram
            .iter()
            .any(|r| r.slot == region.slot || r.start < region.end && region.start < r.end)
            || self
                .tss
                .as_ref()
                .is_some_and(|r| r.start < region.end && region.start < r.end)
            || self.ram.try_reserve(1).is_err()
        {
            return false;
        }
        let whole = region.frames.first().is_some_and(|&frame| frame != 0);
        if whole && !super::ept::map_shared_pages(root, region.start, &region.frames, region.writable, virt_type()) {
            return false;
        }
        self.ram.push(region);
        true
    }

    /// What is known about the page at `gpa`. Neighbours are named up to the
    /// size of a large page of the program, which often exists as a whole.
    pub(super) fn page(&self, gpa: u64) -> Page {
        let Some(region) = self.ram.iter().find(|r| r.start <= gpa && gpa < r.end) else {
            return Page::Outside;
        };
        let index = ((gpa - region.start) >> 12) as usize;
        if region.frames[index] != 0 {
            return Page::Mapped;
        }
        // Every exit is expensive, so take a few pages together. Do not look at
        // more: a machine runs through here once for each part of its memory.
        let first = index & !(AROUND - 1);
        let missing = region.frames[first..].iter().take(AROUND).enumerate()
            .filter(|&(_, &frame)| frame == 0)
            .fold(0, |bits, (i, _)| bits | 1 << i);
        let offset = first as u64 * 4096;
        Page::Missing(region.start + offset, region.user + offset, missing, index - first)
    }

    /// Give the guest pinned pages. Processors may run meanwhile: an absent
    /// translation is never cached. Frames that are not needed stay in the list.
    pub(super) fn fill(&mut self, root: u64, gpa: u64, user: u64, frames: &mut [u64]) -> bool {
        let size = frames.len() as u64 * 4096;
        // Another thread can have exchanged the slot.
        let Some(region) = self.ram.iter_mut().find(|r| {
            r.start <= gpa && gpa + size <= r.end && r.user + (gpa - r.start) == user
        }) else {
            return false;
        };
        let first = ((gpa - region.start) >> 12) as usize;
        let own = &mut region.frames[first..first + frames.len()];
        for (i, (own, frame)) in own.iter_mut().zip(frames).enumerate() {
            if *own != 0 || *frame == 0 {
                continue;
            }
            if !super::ept::map_shared_pages(root, gpa + i as u64 * 4096, &[*frame], region.writable, VirtType::Svm) {
                return false;
            }
            *own = core::mem::take(frame);
        }
        true
    }
}

/// Provide the page of a guest address before the guest or the kernel uses it.
/// None if it is no memory, false if the program has none there. Runs in the
/// address space of the program that owns the machine.
pub(crate) fn populate(vm: u32, gpa: u64) -> Option<bool> {
    if virt_type() != VirtType::Svm {
        return None;
    }
    let (start, user, missing, wanted) = match svm::guest_page(vm, gpa) {
        Page::Outside => return None,
        Page::Mapped => return Some(true),
        Page::Missing(start, user, missing, wanted) => (start, user, missing, wanted),
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return Some(false);
    };
    let at = |i: usize| user + i as u64 * 4096;
    crate::memory::pager::reclaim_if_low(at(wanted));
    let Some(frame) = virtual_mem::pin_guest_page(pd, at(wanted)) else {
        return Some(false);
    };
    let mut frames = [0; AROUND];
    frames[wanted] = frame.as_u64();
    // The guest may never use the others. Take new ones only if there are plenty.
    let plenty = physical::free_frame_count() > physical::total_frames() / 8;
    for i in (0..AROUND).filter(|&i| i != wanted && missing & 1 << i != 0) {
        if plenty || virtual_mem::is_user_page_present(at(i)) {
            frames[i] = virtual_mem::pin_guest_page(pd, at(i)).map_or(0, |frame| frame.as_u64());
        }
    }
    // The memory of the machine can end before the last page.
    let count = (32 - missing.leading_zeros()) as usize;
    let filled = svm::fill_guest_pages(vm, start, user, &mut frames[..count]);
    for &frame in frames.iter().filter(|&&frame| frame != 0) {
        virtual_mem::release_shared_frame(PhysAddr::new(frame));
    }
    // After an exchange of the slot the guest runs into the new one.
    Some(filled || !matches!(svm::guest_page(vm, gpa), Page::Missing(_, now, _, _) if now == user))
}

/// With `late` the pages follow when the guest uses them, where that is
/// supported. The program then has to keep its mapping.
pub(crate) fn register_guest_memory(
    vm: u32,
    slot: u32,
    gpa: u64,
    size: u64,
    user: u64,
    writable: bool,
    late: bool,
) -> bool {
    if slot >= MAX_SLOTS
        || size == 0
        || size > 4 << 30
        || (user | gpa | size) & 4095 != 0
        || user.saturating_add(size) > 1 << 47
        || gpa.saturating_add(size) > 1 << 48
    {
        return false;
    }
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return false;
    };
    let count = (size / 4096) as usize;
    let mut region = Region {
        slot,
        start: gpa,
        end: gpa + size,
        user,
        writable,
        frames: Vec::new(),
    };
    if region.frames.try_reserve_exact(count).is_err() {
        return false;
    }
    if late && virt_type() == VirtType::Svm {
        if !crate::memory::vma::is_guest_memory(pd, user, size) {
            return false;
        }
        region.frames.resize(count, 0);
        return svm::map_shared_region(vm, region);
    }
    for page in 0..count {
        // Avoid exhausting RAM while materializing a lazy anonymous arena.
        if page % 256 == 0 && crate::memory::physical::free_frame_count() < 16384 {
            return false;
        }
        let Some(frame) = virtual_mem::pin_guest_page(pd, user + 4096 * page as u64) else {
            return false;
        };
        region.frames.push(frame.as_u64());
    }
    match virt_type() {
        VirtType::Svm => svm::map_shared_region(vm, region),
        VirtType::Vmx => vmx::map_shared_region(vm, region),
        VirtType::None => false,
    }
}
