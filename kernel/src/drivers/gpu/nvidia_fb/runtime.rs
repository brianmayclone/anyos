//! Native R570 cold boot and private graphics client. The ordinary boot
//! probe has no exclusive PCI lease and therefore cannot call this path.
use super::super::{channel, compute, native};
use super::{boot_device, files, fsp, gsp, map_port, stage, Pages, PciDevice, Port};
use crate::drivers::gpu::video::{
    gsp_queue::{Area, Device, Endpoint, Owner},
    nvenc::{
        rpc::{
            context::{Graphics, Handles},
            memory::Mappings,
            Transport,
        },
        Error,
    },
};
use crate::{arch::x86::pit, drivers::gpu::video::handoff::Lease};
use alloc::sync::Arc;
use core::ptr::NonNull;
use stage::{
    address::{Run, Span},
    boot::{Domain, Session},
    graphics, BootDevice,
};

/// # Safety
/// The owner has exclusive access to this PCI function, BAR mappings and
/// its DMA domain. It must uphold boot::Domain including partial rollback,
/// reserve this fresh hClient, track VRAM allocations and confirm shutdown
/// before releasing any pins. A fault latches until reset. Event handling
/// must not recursively use this device's RPC queue. The owner must
/// reject virtual functions, split BARs and guest register layouts. The
/// GPU must be a physical GB202 with the full host VF register aperture.
/// claim validates the display and VRAM reservations. stop drains GSP
/// and channel DMA, including failed boots. Hardware owns the DMA domain.
pub(crate) unsafe trait Resources: Send + Sync + 'static {
    fn owns(&self, pci: &PciDevice, client: u32) -> bool;
    fn claim(&mut self, device: &BootDevice, vram: Span, aperture: Span, graphics: Span) -> bool;
    fn stop(&mut self) -> bool;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
    fn event(&self, op: u32, bytes: &[u8]) -> Result<(), Error>;
}

struct Hardware<R> {
    port: Port,
    owner: R,
    dma: Lease,
    pins: graphics::Buffers<Pages>,
}

impl<R: Resources> Hardware<R> {
    fn faulted(&self) -> bool {
        self.dma.faulted() || self.owner.faulted()
    }
    fn quarantine(&self) {
        self.dma.quarantine();
        self.owner.quarantine();
    }
}

impl<R: Resources> fsp::Registers for Hardware<R> {
    fn read(&mut self, reg: usize) -> u32 {
        if self.faulted() {
            u32::MAX
        } else {
            self.port.read(reg)
        }
    }
    fn write(&mut self, reg: usize, value: u32) {
        if self.faulted() {
            return;
        }
        if reg == fsp::GSP_APP_VERSION {
            // The boot probe's port deliberately does not allow this write.
            unsafe { self.port.gsp.add((reg & 4095) / 4).write_volatile(value) }
        } else {
            self.port.write(reg, value);
        }
    }
    fn wait_ms(&mut self) {
        self.port.wait_ms();
    }
}

// SAFETY: this wrapper is created only after checking owner and chip.
unsafe impl<R: Resources> Domain for Hardware<R> {
    fn claim(&mut self, d: &BootDevice, v: Span, a: Span) -> bool {
        self.owner.claim(d, v, a, self.pins.extent)
    }
    fn map(&mut self, run: Run) -> bool {
        unsafe { self.dma.map(run.phys, run.io, run.bytes, run.writable) }
    }
    fn commit(&mut self) -> bool {
        for &run in &self.pins.runs {
            if !unsafe { self.dma.map(run.phys, run.io, run.bytes, run.writable) } {
                return false;
            }
        }
        !self.faulted() && unsafe { self.dma.commit() }
    }
    fn retire(&mut self) -> bool {
        self.owner.stop() && unsafe { self.dma.retire() }
    }
}

pub(crate) struct Active<R: Resources>(Session<Pages, Hardware<R>>);

// SAFETY: CPU mappings are stable across cores. Device serializes all
// queue accesses. Session retains exclusive backing until retire succeeds.
unsafe impl<R: Resources> Send for Active<R> {}
unsafe impl<R: Resources> Sync for Active<R> {}
unsafe impl<R: Resources> Owner for Arc<Active<R>> {
    fn buffers(&self) -> (Area, Area) {
        let area = |ptr| Area {
            base: NonNull::new(ptr).unwrap(),
            bytes: self.0.queue_bytes,
        };
        (area(self.0.command), area(self.0.status))
    }
    fn notify(&self) -> Result<(), Error> {
        let hw = self.0.domain();
        if hw.faulted() {
            return Err(Error::Device);
        }
        // Falcon SWGEN0 after Endpoint's store fence, BAR0 0x110c00.
        unsafe {
            hw.port.gsp.add(0xc00 / 4).write_volatile(0);
        }
        Ok(())
    }
    fn event(&self, op: u32, bytes: &[u8]) -> Result<(), Error> {
        self.0.domain().owner.event(op, bytes)
    }
    fn quarantine(&self) {
        self.0.domain().quarantine();
    }
}

pub(crate) type Client<R> = Graphics<Endpoint<Arc<Active<R>>>>;

/// Admission requires an already reserved hClient, an isolated device
/// domain, and the channel memory aperture. The hardware-reported TPC
/// count is checked independently before any shader work is enabled.
/// # Safety
/// Caller holds the stopped GPU and its isolation group exclusively.
pub(crate) unsafe fn start_glass<R: Resources>(
    dma: Lease,
    gpu: &mut dyn crate::drivers::gpu::GpuDriver,
    pci: &PciDevice,
    owner: R,
    scanout: Span,
    occupied: &[Span],
    client: u32,
    tpc_capacity: u32,
) -> Result<(), Error> {
    let adapter = native::Adapter {
        pci_id: 0x2b8510de,
        location: u32::from_le_bytes([pci.bus, pci.device, pci.function, pci.revision_id]),
    };
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "nvidia"
        || info.pci_id != adapter.pci_id
        || info.location != adapter.location
        || info.flags & (libgpu_abi::INFO_PCI | libgpu_abi::INFO_VIRTUAL) != libgpu_abi::INFO_PCI
        || info.caps & libgpu_abi::GPU_COMPUTE_GLASS != 0
    {
        return Err(Error::Unsupported);
    }
    let handles = Handles {
        device: 1,
        subdevice: 2,
        vaspace: 3,
        group: 4,
        share: 5,
    };
    if pci.vendor_id != 0x10de
        || pci.device_id != 0x2b85
        || pci.class_code != 3
        || !dma.matches(pci, 512 << 20)
        || !owner.owns(pci, client)
        || owner.faulted()
        || matches!(client, 0..=13 | u32::MAX)
    {
        return Err(Error::Unsupported);
    }
    let mut device = boot_device(pci, false).ok_or(Error::Device)?;
    let port = map_port(pci).ok_or(Error::Device)?;
    if unsafe { port.boot.read_volatile() } >> 20 & 0x1ff != 0x1b2 {
        return Err(Error::Unsupported);
    }
    // Physical function only. NV_VIRTUAL_FUNCTION_FULL_PHYS_OFFSET
    // plus the page containing GB202 NV_VIRTUAL_FUNCTION_DOORBELL.
    // The existing submission path writes the RM token at offset 0x90.
    let doorbell = super::page(pci, 0, 0xb80000 + 0x30000).ok_or(Error::Device)? as usize;

    let aperture = Span {
        start: dma.base(),
        bytes: 128 << 20,
    };
    let graphics_span = Span {
        start: dma.base() + aperture.bytes,
        bytes: 384 << 20,
    };
    let size = compute::glass::GLASS_WORKSPACE_SIZE;
    let pins = graphics::Buffers::<Pages>::new(graphics_span, size, tpc_capacity)
        .map_err(|_| Error::Invalid)?;
    let end = aperture
        .start
        .checked_add(aperture.bytes)
        .ok_or(Error::Invalid)?;
    if aperture.start < pins.extent.start + pins.extent.bytes && pins.extent.start < end {
        return Err(Error::Invalid);
    }
    let mut hw = Hardware {
        port,
        owner,
        pins,
        dma,
    };
    fsp::wait_secure_boot(&mut hw).map_err(|_| Error::Device)?;
    if !matches!(
        fsp::state(&mut hw),
        Ok(fsp::State::Reset | fsp::State::Inactive)
    ) {
        return Err(Error::Device);
    }
    let fb = fsp::fb_mib(&mut hw).map_err(|_| Error::Device)?;
    let (fmc, boot, rm) = files().ok_or(Error::Unsupported)?;
    let bundle = gsp::inspect(&fmc, &boot, &rm).map_err(|_| Error::Invalid)?;
    let stage = stage::Stage::<Pages>::prepare(&bundle, &fmc, &boot, &rm, fb)
        .map_err(|_| Error::Invalid)?;
    device.clock_boost = fsp::query_clock_capability(&mut hw).map_err(|_| Error::Device)?;
    let session = stage
        .start(hw, device, aperture, scanout, occupied)
        .map_err(|_| Error::Device)?;
    let next = session.counters;
    let active = Arc::new(Active(session));
    let queue = Device::attach(active.clone(), next)?;
    let mut transport = Transport::new(queue.endpoint(), client)?;
    transport.wait_for_init()?;
    let mut ctx = Graphics::open(transport, handles)?;
    let tpcs = ctx.blackwell_tpcs()?;
    if tpcs > tpc_capacity {
        return Err(Error::Unsupported);
    }
    let pins = &active.0.domain().pins;
    // SAFETY: committed in the boot domain and held through Session::drop.
    // This fresh client owns the range, no channel is allocated yet.
    let memory = match unsafe { Mappings::open(&mut ctx, graphics::DMA, pins.regions) } {
        Ok(m) => m,
        Err(e) => {
            if ctx.client().is_none() {
                active.0.domain().quarantine();
            }
            return Err(e);
        }
    };
    let binding = compute::Binding {
        adapter,
        sm_version: 0x0a04,
        fifo_class: 0xc96f,
        compute_class: 0xcec0,
        work: compute::Mapping {
            cpu: pins.cpu[3],
            va: graphics::WORK,
            len: size,
        },
        local: compute::LocalMemory {
            base: graphics::LOCAL,
            per_tpc: graphics::STRIDE as u32,
            tpcs,
            local_window: 4 << 32,
            shared_window: 5 << 32,
        },
        ring: pins.cpu[0],
        entries: graphics::ENTRIES,
        userd: pins.cpu[1],
        usermode: doorbell,
        token: 0,
    };
    let ids = channel::Objects {
        device: handles.device,
        group: handles.group,
        context: handles.share,
        vaspace: handles.vaspace,
        userd: pins.regions[1].handle,
        notifier: pins.regions[2].handle,
        channel: graphics::CHANNEL,
        compute: graphics::COMPUTE,
        ring_va: graphics::RING,
        usermode_class: 0xc761,
    };
    let owner = GraphicsOwner {
        ctx,
        memory,
        active,
        binding,
        ids,
    };
    if !super::super::attach_glass_rm(gpu, owner) {
        return Err(Error::Device);
    }
    Ok(())
}

struct GraphicsOwner<R: Resources> {
    ctx: Client<R>,
    memory: Mappings,
    active: Arc<Active<R>>,
    binding: compute::Binding,
    ids: channel::Objects,
}

// SAFETY: Session retains dedicated, coherent pages through channel teardown
// and keeps the owner and all pins if DMA shutdown cannot be confirmed.
unsafe impl<R: Resources> channel::Owner for GraphicsOwner<R> {
    type Rm = Client<R>;
    fn rm(&mut self) -> &mut Self::Rm {
        &mut self.ctx
    }
    fn mappings(&self) -> (compute::Binding, channel::Objects) {
        (self.binding, self.ids)
    }
    fn micros(&self) -> u64 {
        pit::real_ms_since_boot().saturating_mul(1000)
    }
    fn faulted(&self) -> bool {
        let hw = self.active.0.domain();
        // NvNotification.status is written last. This dedicated error
        // notifier must remain empty for the full lifetime of the channel.
        let ptr = hw.pins.cpu[2] as *const u32;
        hw.faulted() || (0..4).any(|i| unsafe { ptr.add(i).read_volatile() != 0 })
    }
    fn quarantine(&self) {
        self.ctx.quarantine();
        self.active.0.domain().quarantine();
    }
}
impl<R: Resources> Drop for GraphicsOwner<R> {
    fn drop(&mut self) {
        use channel::Owner as _;
        if self.faulted() || self.memory.close(&mut self.ctx).is_err() || self.ctx.close().is_err()
        {
            self.quarantine();
        }
    }
}
