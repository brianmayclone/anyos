//! CPU side of a dedicated VCN encode ring. Physical mappings come only
//! from the PCI owner, never from a syscall or an address in the firmware.
use super::vcn::{
    ring::{Binding, Lease, Native},
    Device, Error,
};
use core::{ptr::NonNull, slice};

/// One pinned VMID and one of the ASIC's encode rings. The owner maps the
/// read pointer and completion word as coherent DMA memory or MMIO, and
/// supplies the specific 32-bit write doorbell for this ring.
pub struct Mapping {
    pub binding: Binding,
    pub workspace: NonNull<u8>,
    pub workspace_size: usize,
    pub ring: NonNull<u32>,
    pub read: NonNull<u32>,
    pub write_shadow: NonNull<u32>,
    pub doorbell: NonNull<u32>,
    pub fence: NonNull<u32>,
}

/// # Safety
/// The PCI owner supplies non-overlapping kernel mappings as described by
/// Mapping. They must be exclusive, pinned and accessible until Drop, the
/// ring empty at handoff, the doorbell in dword units and the VM flushed.
/// Quarantine must stop DMA or keep the pages and VM pinned for reset.
pub unsafe trait Owner: Send {
    fn device(&self) -> Device;
    fn pin(&mut self, bytes: usize) -> Result<Mapping, Error>;
    fn quarantine(&mut self);
}

pub struct Mapped<O: Owner> {
    owner: O,
    memory: Option<Mapping>,
    lost: bool,
}

// The address space is the shared kernel map. All host access is serialized
// by the owning Native queue, no references persist across device work.
unsafe impl<O: Owner> Send for Mapped<O> {}

impl<O: Owner> Mapped<O> {
    pub fn queue(owner: O) -> Native<Self> {
        Native::new(Self {
            owner,
            memory: None,
            lost: false,
        })
    }

    fn map(&self) -> &Mapping {
        self.memory.as_ref().expect("unbound VCN queue")
    }
}

unsafe impl<O: Owner> Lease for Mapped<O> {
    fn device(&self) -> Device {
        self.owner.device()
    }

    fn reserve(&mut self, bytes: usize) -> Result<Binding, Error> {
        if self.lost || self.memory.is_some() {
            return Err(Error::Queue);
        }
        let mapping = self.owner.pin(bytes)?;
        if mapping.workspace_size < bytes
            || mapping.workspace_size > isize::MAX as usize
            || [
                mapping.read,
                mapping.ring,
                mapping.write_shadow,
                mapping.doorbell,
                mapping.fence,
            ]
            .iter()
            .any(|p| !p.as_ptr().is_aligned())
        {
            self.quarantine();
            return Err(Error::Buffer);
        }
        let info = mapping.binding;
        self.memory = Some(mapping);
        Ok(info)
    }

    fn client(&mut self) -> &mut [u8] {
        let map = self.map();
        unsafe { slice::from_raw_parts_mut(map.workspace.as_ptr(), map.workspace_size) }
    }

    fn slot(&mut self, offset_dw: usize) -> &mut [u32; 64] {
        let map = self.map();
        assert!(offset_dw
            .checked_add(64)
            .is_some_and(|end| end <= map.binding.ring_dwords));
        unsafe { &mut *map.ring.as_ptr().add(offset_dw).cast::<[u32; 64]>() }
    }

    fn read_pointer(&self) -> usize {
        unsafe { self.map().read.as_ptr().read_volatile() as usize }
    }
    fn write_pointer(&self) -> usize {
        unsafe { self.map().write_shadow.as_ptr().read_volatile() as usize }
    }
    fn completion(&self) -> u32 {
        unsafe { self.map().fence.as_ptr().read_volatile() }
    }

    fn publish(&mut self, write_dw: usize) -> Result<(), Error> {
        let map = self.map();
        if self.lost || write_dw >= map.binding.ring_dwords || write_dw % 64 != 0 {
            return Err(Error::Queue);
        }
        unsafe {
            map.write_shadow.as_ptr().write_volatile(write_dw as u32);
            // Drain write-combined ring and IB stores before the MMIO bell.
            core::arch::asm!("sfence", options(nostack, preserves_flags));
            map.doorbell.as_ptr().write_volatile(write_dw as u32);
        }
        Ok(())
    }

    fn now_us(&self) -> u64 {
        crate::arch::x86::pit::real_ms_since_boot().wrapping_mul(1000)
    }

    fn wait_event(&mut self, timeout_us: u32) -> Result<(), Error> {
        if timeout_us == 0 {
            return Err(Error::Timeout);
        }
        // Voluntarily yield on longer waits, never mask interrupts here.
        if timeout_us > 1000 {
            crate::task::scheduler::schedule();
        } else {
            core::hint::spin_loop();
        }
        Ok(())
    }

    fn quarantine(&mut self) {
        if !self.lost {
            self.lost = true;
            self.owner.quarantine();
        }
    }
}
