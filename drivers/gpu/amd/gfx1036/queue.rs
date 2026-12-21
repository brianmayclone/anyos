//! Dedicated Granite Ridge Glassy queue. The privileged MQD and GCVM page
//! tables never appear in the shader address space. All addresses below
//! are offsets in an adapter-private coherent DMA allocation, except VA,
//! the base of its isolated GCVM mapping.
use super::super::{Access, Adapter, Allocation, AqlLease, Binding};
use alloc::{boxed::Box, sync::Arc};
use core::{
    ptr::copy_nonoverlapping,
    sync::atomic::{fence, AtomicBool, Ordering},
};

pub use super::super::glass_queue::{runs, Error, Resources, BYTES, MQD_OFFSET};
use super::super::glass_queue::{
    stage_program, COUNTERS, EOP, INPUT, MQD, PROGRAM, ROOT, SCENE, SLOTS, VA,
};
const CODE: &[u8] = include_bytes!("../glass.gfx1036");
const VMID: u32 = 8;
const SELECT: u32 = (1 << 2) | 1; // MEC1, pipe 1, queue 0.

impl Resources {
    pub(crate) fn binding(self) -> Result<Binding, Error> {
        if self.adapter.pci_id != 0x13c0_1002 {
            return Err(Error::Device);
        }
        self.layout((10, 3, 6))
    }

    /// v10_compute_mqd, non-preemptive. The preloaded 0x53 words and SE
    /// masks differ from GFX11. Doorbell, fetcher and ACTIVE start clear.
    fn descriptor(self) -> [u32; 512] {
        let mut m = [0; 512];
        m[0] = 0xc0310800;
        m[11] = 1;
        for i in [23, 24, 26, 27] {
            m[i] = u32::MAX;
        }
        for (i, addr) in [
            (128, self.mqd_vm0),
            (136, VA >> 8),
            (139, VA + COUNTERS as u64 + 64),
            (141, VA + COUNTERS as u64),
            (165, (VA + EOP as u64) >> 8),
        ] {
            m[i] = addr as u32;
            m[i + 1] = (addr >> 32) as u32;
        }
        m[131] = VMID;
        m[132] = 1 | (0x53 << 8);
        m[135] = 0x111;
        m[143] = (self.bell_dword << 2) | 2;
        m[145] =
            ((SLOTS * 16).ilog2() - 1) | (5 << 8) | (1 << 14) | (2 << 18) | (1 << 27) | (1 << 28);
        m[149] = 3 << 20;
        m[160] = 1 << 14;
        m[162] = 1 << 8;
        m[167] = 9;
        m[181] = 1;
        m
    }
}

/// CPU-only v10 MQD assembly for GC 10.3. Never use Granite Ridge's
/// register programming on another device. The owner must acquire VMID 8
/// before publishing this image.
pub(crate) fn prepare_glass(
    arena: &mut [u8],
    device: super::super::radeon::Inventory,
    resources: Resources,
) -> Result<(Binding, u64), Error> {
    if device.adapter() != resources.adapter || super::release(device).is_none() {
        return Err(Error::Device);
    }
    if arena.as_mut_ptr() as usize != resources.cpu || arena.len() != BYTES {
        return Err(Error::Mapping);
    }
    let binding = resources.layout(device.graphics().gc)?;
    let tables = resources.tables()?;
    let code = super::super::radeon::programs(binding)
        .ok_or(Error::Device)?
        .glass;
    super::super::glass_queue::populate(arena, code, &resources.descriptor(), &tables)?;
    Ok((binding, tables.root()))
}

/// # Safety
/// The owner has checked GC 10.3.6 via discovery and started authenticated
/// MEC firmware, SH memory and VM0. It holds a stable power reference and
/// exclusive use of GRBM_GFX_CNTL, MEC1/pipe1/queue0, GCVM8, invalidate
/// engine 16 and the selected 64-bit PCI doorbell. The fault interrupt is
/// routed and latched. This is the pre-KIQ path with GFXOFF disabled.
/// Resources describes a fresh zero-owner coherent IOVA run with system
/// atomics and stable, private CPU mappings. Only its MQD page is mapped
/// in privileged VM0. Nothing aliases the BARs or an existing VM. DMA
/// mappings and device ownership must remain pinned after quarantine.
/// Safe release requires all DMA to have stopped and the VM to be retired.
pub unsafe trait Owner: Send + Sync + 'static {
    fn resources(&self) -> Resources;
    fn read(&self, gc_dw: usize) -> u32;
    fn write(&self, gc_dw: usize, value: u32);
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
}

// Register offsets in DWORDs relative to GC segment 0.
const GRBM: usize = 0xdc2;
const CTX: usize = 0x1604;
const REQ: usize = 0x162f;
const ACK: usize = 0x1641;
const BASE: usize = 0x1677;
const START: usize = 0x1697;
const END: usize = 0x16b7;
const HQD: usize = 0x1fa9;
const ACTIVE: usize = HQD + 2;
const DOORBELL: usize = HQD + 15;
const DEQUEUE: usize = HQD + 24;
const FETCH: usize = HQD + 40;
const ENABLE: u32 = 1 << 30;
const ACK_BIT: u32 = 1 << VMID;

fn checked(o: &impl Owner, r: usize) -> Result<u32, Error> {
    let v = o.read(r);
    if v == u32::MAX || o.faulted() {
        Err(Error::Fault)
    } else {
        Ok(v)
    }
}
fn set(o: &impl Owner, r: usize, value: u32) -> Result<(), Error> {
    o.write(r, value);
    if checked(o, r)? != value {
        return Err(Error::Readback);
    }
    Ok(())
}
fn poll(o: &impl Owner, reg: usize, mask: u32, expected: u32) -> Result<(), Error> {
    let start = o.micros();
    for _ in 0..100_000 {
        if checked(o, reg)? & mask == expected {
            return Ok(());
        }
        if o.micros().wrapping_sub(start) >= 5000 {
            break;
        }
        core::hint::spin_loop();
    }
    Err(Error::Timeout)
}
fn selected(o: &impl Owner, run: impl FnOnce() -> Result<(), Error>) -> Result<(), Error> {
    if checked(o, GRBM)? != 0 {
        return Err(Error::Busy);
    }
    let result = set(o, GRBM, SELECT).and_then(|_| run());
    set(o, GRBM, 0)?;
    result
}

fn start(o: &impl Owner, root: u64, m: &[u32; 512]) -> Result<(), Error> {
    selected(o, || {
        if checked(o, ACTIVE)? != 0
            || checked(o, DOORBELL)? & ENABLE != 0
            || checked(o, CTX)? & 1 != 0
            || checked(o, BASE)? != 0
            || checked(o, BASE + 1)? != 0
            || checked(o, ACK)? & ACK_BIT != 0
        {
            return Err(Error::Busy);
        }
        // Depth 3, 512 entries per table. Enable protection fault interrupts,
        // never redirect invalid accesses to a default physical page.
        for (reg, value) in [
            (START, VA >> 12),
            (END, (VA + MQD as u64 - 1) >> 12),
            (BASE, root),
        ] {
            set(o, reg, value as u32)?;
            set(o, reg + 1, (value >> 32) as u32)?;
        }
        set(o, CTX, 0x2a_aa00 | 7)?;
        o.write(REQ, (31 << 19) | ACK_BIT);
        poll(o, ACK, ACK_BIT, ACK_BIT)?;
        // 56 contiguous HQD registers from CP_MQD_BASE_ADDR through
        // CP_HQD_PQ_WPTR_HI. No WPTR poll on a new, empty queue.
        for (i, &word) in m[128..184].iter().enumerate() {
            o.write(HQD + i, word)
        }
        for i in [128, 129, 131, 136, 137, 139, 140, 141, 142, 165, 166, 181] {
            if checked(o, HQD + i - 128)? != m[i] {
                return Err(Error::Readback);
            }
        }
        set(o, DOORBELL, m[143] | ENABLE)?;
        o.write(FETCH, 1 << 31);
        o.write(ACTIVE, 1);
        poll(o, ACTIVE, 1, 1)
    })
}

struct Active<O: Owner> {
    owner: O,
    binding: Binding,
    lost: AtomicBool,
    scene_busy: AtomicBool,
}

impl<O: Owner> Active<O> {
    fn quarantine(&self) {
        if !self.lost.swap(true, Ordering::AcqRel) {
            self.owner.quarantine()
        }
    }
}

impl<O: Owner> Drop for Active<O> {
    fn drop(&mut self) {
        // The owner must still retire all mappings and invalidate cached
        // page walks after the HQD becomes inactive. Drain only queues
        // that are still demonstrably ours and have no outstanding fault.
        if !self.lost.load(Ordering::Acquire) && !self.owner.faulted() {
            let o = &self.owner;
            let drained = selected(o, || {
                let r = o.resources();
                if checked(o, HQD)? != r.mqd_vm0 as u32
                    || checked(o, HQD + 1)? != (r.mqd_vm0 >> 32) as u32
                    || checked(o, HQD + 3)? != VMID
                    || checked(o, DOORBELL)? & 0x0ffffffc != r.bell_dword << 2
                {
                    return Err(Error::Busy);
                }
                o.write(DEQUEUE, 1); // DRAIN_PIPE
                poll(o, ACTIVE, 1, 0)?;
                set(o, DOORBELL, 0)?;
                set(o, CTX, 0)
            });
            if drained.is_ok() {
                return;
            }
        }
        self.quarantine();
    }
}

struct Lease<O: Owner>(Arc<Active<O>>);
struct Pin<O: Owner> {
    active: Arc<Active<O>>,
    offset: usize,
}
impl<O: Owner> Allocation for Pin<O> {
    fn va(&self) -> u64 {
        VA + self.offset as u64
    }
}
impl<O: Owner> Drop for Pin<O> {
    fn drop(&mut self) {
        if self.offset == SCENE {
            self.active.scene_busy.store(false, Ordering::Release)
        }
    }
}

// SAFETY: the isolated arena has no executable/writable alias. Program
// bytes are immutable from before queue start until teardown. Only the
// scene pin holder can refresh the single UC input, never during a draw.
unsafe impl<O: Owner> AqlLease for Lease<O> {
    fn binding(&self) -> Binding {
        self.0.binding
    }
    fn upload(&self, bytes: &[u8], access: Access) -> Option<Box<dyn Allocation>> {
        if self.faulted() {
            return None;
        }
        let offset = match access {
            Access::Program if bytes == CODE => PROGRAM,
            Access::ReadOnly
                if !bytes.is_empty()
                    && bytes.len() <= INPUT
                    && !self.0.scene_busy.swap(true, Ordering::AcqRel) =>
            {
                // SAFETY: extent and ownership checked above. AQL dispatch
                // waits on the completion signal before dropping this pin.
                unsafe {
                    copy_nonoverlapping(
                        bytes.as_ptr(),
                        (self.0.binding.ring + SCENE) as *mut u8,
                        bytes.len(),
                    )
                };
                fence(Ordering::SeqCst);
                SCENE
            }
            _ => return None,
        };
        Some(Box::new(Pin {
            active: self.0.clone(),
            offset,
        }))
    }
    fn micros(&self) -> u64 {
        self.0.owner.micros()
    }
    fn faulted(&self) -> bool {
        self.0.lost.load(Ordering::Acquire) || self.0.owner.faulted()
    }
    fn quarantine(&self) {
        self.0.quarantine()
    }
}

/// CPU-only staging for Granite Ridge.
pub fn stage(arena: &mut [u8]) -> Result<(), Error> {
    stage_program(arena, CODE)
}

/// Publish one newly installed queue. The caller must pass the returned
/// lease to attach_glass, which performs the mandatory shader readback.
pub fn acquire<O: Owner>(adapter: Adapter, owner: O) -> Result<Box<dyn AqlLease>, Error> {
    let r = owner.resources();
    if adapter != r.adapter {
        return Err(Error::Device);
    }
    let binding = r.binding()?;
    if owner.faulted() {
        return Err(Error::Fault);
    }
    let tables = r.tables()?;
    let m = r.descriptor();
    // SAFETY: a fresh CPU-exclusive arena is part of the Owner contract.
    // All lengths are fixed, and all offsets are naturally aligned.
    unsafe {
        stage(core::slice::from_raw_parts_mut(r.cpu as *mut u8, BYTES))?;
        copy_nonoverlapping(m.as_ptr(), (r.cpu + MQD) as *mut u32, m.len());
        copy_nonoverlapping(
            tables.image().as_ptr(),
            (r.cpu + ROOT) as *mut u64,
            tables.image().len(),
        );
    }
    fence(Ordering::SeqCst);
    if let Err(e) = start(&owner, tables.root(), &m) {
        owner.quarantine();
        return Err(e);
    }
    Ok(Box::new(Lease(Arc::new(Active {
        owner,
        binding,
        lost: AtomicBool::new(false),
        scene_busy: AtomicBool::new(false),
    }))))
}
