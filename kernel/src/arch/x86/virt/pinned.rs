//! Guest RAM slots backed by pinned userspace mappings. The VM owns
//! the pins, even if the submitting process unmaps the original address or
//! leaves an inherited descriptor behind. Destroy nested tables before pins.
use super::{svm, virt_type, vmx, VirtType};
use crate::memory::{address::PhysAddr, virtual_mem};
use alloc::vec::Vec;

/// Emulators map many small buffers of the graphics card one by one.
pub(crate) const MAX_SLOTS: u32 = 512;

pub(super) struct Region {
    slot: u32,
    start: u64,
    end: u64,
    frames: Vec<u64>,
}

impl Drop for Region {
    fn drop(&mut self) {
        for &frame in &self.frames {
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
        if !super::ept::map_shared_pages(root, region.start, &region.frames, virt_type()) {
            return false;
        }
        self.ram.push(region);
        true
    }
}

pub(crate) fn register_guest_memory(vm: u32, slot: u32, gpa: u64, size: u64, user: u64) -> bool {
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
        frames: Vec::new(),
    };
    if region.frames.try_reserve_exact(count).is_err() {
        return false;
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
