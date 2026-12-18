//! GC 10.3.6 hardware bridge for the early, pre-KIQ adapter owner.
//! Neither firmware scanout nor a parsed MEC file grants device ownership.
use super::{attach_glass, compute::gfx1036::queue, native::Adapter};
use crate::{
    arch::x86::pit,
    drivers::{
        gpu::{
            video::{
                dma::Pages,
                handoff::Lease,
                probe,
                vcn::{bootstrap::gc::Ticket, discovery},
            },
            GpuDriver,
        },
        pci::{self, PciDevice},
    },
};
use alloc::boxed::Box;
use core::{
    mem::ManuallyDrop,
    sync::atomic::{fence, AtomicBool, Ordering},
};
use queue::{Error, Resources};

const GC_BASE_DW: usize = 0x1260;
// Release only after the domain owner has confirmed retirement.
static RESERVED: AtomicBool = AtomicBool::new(false);

/// Addresses returned by the adapter's IOMMU and privileged VM0 owner.
pub(crate) struct Mapping {
    pub iova: u64,
    pub mqd_vm0: u64,
    pub doorbell_cpu: usize,
    pub doorbell_dword: u32,
}

/// # Safety
/// This authority is issued only after PSP authentication, CP startup,
/// SH memory setup, interrupt routing and power acquisition. It owns this
/// exact function, the VMID, invalidation engine and CP resources described
/// in queue::Owner. It synchronizes with all other GRBM users. claim
/// reserves VM0 space and the doorbell for the given physical DMA aperture.
/// activate installs the MQD in VM0 after IOTLB invalidation and keeps the
/// queue quiescent until HQD activation. stop handles partial acquisition,
/// stops and drains DMA and retires the VMID. The fault latch, quarantine
/// and stop must never reenter the GPU mutex.
pub(crate) unsafe trait QueueOwner: Send + Sync + 'static {
    fn adapter(&self) -> Adapter;
    fn reset_generation(&self) -> u64;
    fn claim(&mut self, iova: u64, bytes: usize) -> Option<Mapping>;
    fn activate(&mut self, mqd_iova: u64) -> bool;
    fn stop(&mut self) -> bool;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
}

struct Device {
    domain: Lease,
    owner: ManuallyDrop<Box<dyn QueueOwner>>,
    resources: Resources,
    regs: [usize; 3],
    ticks_per_us: u64,
    ram: Pages,
}
impl Drop for Device {
    fn drop(&mut self) {
        if self.owner.stop() && unsafe { self.domain.retire() } {
            // SAFETY: exactly one drop after the last DMA is retired.
            unsafe { ManuallyDrop::drop(&mut self.owner) };
            RESERVED.store(false, Ordering::Release);
        } else {
            // Keep the domain and the pages alive together through reset.
            self.ram.pin();
        }
    }
}

impl Device {
    fn register(&self, reg: usize) -> *mut u32 {
        let dw = GC_BASE_DW + reg;
        let page = match dw >> 10 {
            8 => 0,  // GRBM_GFX_CNTL
            10 => 1, // GCVM
            12 => 2, // HQD
            _ => unreachable!(),
        };
        (self.regs[page] + 4 * (dw & 1023)) as *mut u32
    }
}

// SAFETY: the owner provides the DMA authority. The adapter and BAR are
// checked before mapping, and the same three UC pages remain mapped.
unsafe impl queue::Owner for Device {
    fn resources(&self) -> Resources {
        self.resources
    }
    fn read(&self, dw: usize) -> u32 {
        unsafe { self.register(dw).read_volatile() }
    }
    fn write(&self, dw: usize, value: u32) {
        unsafe { self.register(dw).write_volatile(value) }
    }
    fn micros(&self) -> u64 {
        pit::rdtsc() / self.ticks_per_us
    }
    fn faulted(&self) -> bool {
        self.domain.faulted() || self.owner.faulted()
    }
    fn quarantine(&self) {
        self.domain.quarantine();
        self.owner.quarantine()
    }
}

/// Only the adapter owner may call this while the boot MMIO window is
/// assigned to this function. Do not invoke from generic PCI enumeration.
/// # Safety
/// The queue owner holds the stopped GPU and its isolation group exclusively.
pub(crate) unsafe fn attach(
    domain: Lease,
    gpu: &mut dyn GpuDriver,
    p: &PciDevice,
    ip_table: &[u8],
    ticket: Ticket,
    mut queue_owner: Box<dyn QueueOwner>,
) -> Result<(), Error> {
    let id = Adapter {
        pci_id: (p.vendor_id as u32) | ((p.device_id as u32) << 16),
        location: u32::from_le_bytes([p.bus, p.device, p.function, p.revision_id]),
    };
    let info = gpu.compute_info();
    let owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
    let ticks_per_us = pit::tsc_hz() / 1_000_000;
    if id.pci_id != 0x13c0_1002
        || !domain.matches(p, queue::BYTES as u64)
        || id != queue_owner.adapter()
        || info.pci_id != id.pci_id
        || info.location != id.location
        || gpu.driver_type_name() != "amd"
        || info.caps & libgpu_abi::GPU_COMPUTE_GLASS != 0
        || info.flags & (libgpu_abi::INFO_PCI | libgpu_abi::INFO_VIRTUAL) != libgpu_abi::INFO_PCI
        || owner != Some((p.bus, p.device, p.function))
        || p.class_code != 3
        || ticks_per_us == 0
        || discovery::granite_compute(ip_table).is_err()
        || !ticket.current(id.location, queue_owner.reset_generation())
        || queue_owner.faulted()
    {
        return Err(Error::Device);
    }
    let read = |offset| pci::pci_config_read32(p.bus, p.device, p.function, offset);
    let cmd = read(4);
    if read(0) != id.pci_id || cmd == u32::MAX || cmd & 6 != 6 || read(0x24) != p.bars[5] {
        return Err(Error::Device);
    }
    let page = |n| {
        probe::page(p, 5, n)
            .map(|p| p as usize)
            .ok_or(Error::Mapping)
    };
    let regs = [page(0x8000)?, page(0xa000)?, page(0xc000)?];
    let mut ram = Pages::new(queue::BYTES / 4096, 47).ok_or(Error::Mapping)?;
    let cpu = ram.bytes_mut().as_mut_ptr() as usize;

    RESERVED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| Error::Busy)?;
    let Some(map) = queue_owner
        .claim(domain.base(), queue::BYTES)
        .filter(|m| m.iova == domain.base())
    else {
        if queue_owner.stop() {
            RESERVED.store(false, Ordering::Release);
        } else {
            core::mem::forget(queue_owner);
        }
        return Err(Error::Mapping);
    };
    let resources = Resources {
        adapter: id,
        cpu,
        bytes: queue::BYTES,
        dma: map.iova,
        mqd_vm0: map.mqd_vm0,
        bell_cpu: map.doorbell_cpu,
        bell_dword: map.doorbell_dword,
    };
    let mut device = Device {
        domain,
        owner: ManuallyDrop::new(queue_owner),
        resources,
        regs,
        ticks_per_us,
        ram,
    };
    device.resources.binding()?;
    for run in queue::runs(device.ram.addr(), map.iova)? {
        if !device.domain.map(run.phys, run.io, run.bytes, run.writable) {
            return Err(Error::Mapping);
        }
    }
    fence(Ordering::SeqCst);
    if !device.domain.commit() || !device.owner.activate(map.iova + queue::MQD_OFFSET as u64) {
        return Err(Error::Mapping);
    }
    let lease = queue::acquire(id, device)?;
    if attach_glass(gpu, lease) {
        Ok(())
    } else {
        Err(Error::Readback)
    }
}
