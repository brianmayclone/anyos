//! Guest RAM slots backed by pinned userspace mappings. The VM owns
//! the pins, even if the submitting process unmaps the original address or
//! leaves an inherited descriptor behind. Destroy nested tables before pins.
use super::{svm, virt_type, vmx, VirtType};
use crate::memory::{address::PhysAddr, virtual_mem};
use alloc::vec::Vec;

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
pub(super) struct Slots(Vec<Region>);

impl Slots {
    pub(super) fn remove(&mut self, root: u64, slot: u32) -> Option<Region> {
        let i = self.0.iter().position(|r| r.slot == slot)?;
        let region = &self.0[i];
        if !super::ept::remove_guest_pages(root, region.start, &region.frames) {
            return None;
        }
        Some(self.0.swap_remove(i))
    }

    /// Caller holds the backend VM lock and has checked that no vCPU runs.
    pub(super) fn map(&mut self, root: u64, region: Region) -> bool {
        if self
            .0
            .iter()
            .any(|r| r.slot == region.slot || r.start < region.end && region.start < r.end)
            || self.0.try_reserve(1).is_err()
        {
            return false;
        }
        if !super::ept::map_shared_pages(root, region.start, &region.frames, virt_type()) {
            return false;
        }
        self.0.push(region);
        true
    }
}

pub(crate) fn register_guest_memory(vm: u32, slot: u32, gpa: u64, size: u64, user: u64) -> bool {
    if slot >= 32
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
