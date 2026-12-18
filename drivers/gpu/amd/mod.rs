//! Single-producer AMD AQL dispatch on a provisioned, isolated compute queue.
//! AQL is a hardware packet interface. Firmware scanout does not create queues.
//! See tests/graphics/amd.md for the queue contract and offline ISA tests.
pub mod gfx1036;
pub mod gfx11;
use super::native::{Adapter, Engine, Resident};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::{
    hint::spin_loop,
    ptr::{copy_nonoverlapping, write_bytes, write_volatile},
    sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering},
};
use libgpu_abi::{
    grid, Gemv, Grid, GPU_COMPUTE_GEMV_F32, GPU_COMPUTE_GEMV_Q8_0, GPU_COMPUTE_GRID,
    MAX_COMPUTE_UPLOAD,
};

const DESCRIPTOR_SIZE: u64 = 64;
const PACKET_INVALID: u32 = 1;
// Kernel dispatch, barrier, system acquire and release, one grid dimension.
const HEADER: u32 = 2 | (1 << 8) | (2 << 9) | (2 << 11) | (1 << 16);
// A single host-visible coherent allocation. The signal is a 64-byte
// amd_signal_t without an event mailbox. Kernargs and vectors are disjoint.
const ARGS: usize = 256;
const GRID_CODE: usize = 512;
const X: usize = 4096;
const Y: usize = X + 131072 * 4;
pub const WORKSPACE_SIZE: usize = Y + 262144 * 4;
const MAX_WAIT_US: u64 = 50_000;

#[derive(Clone, Copy)]
pub struct Binding {
    pub adapter: Adapter,
    /// Graphics IP version from device discovery. Never guess from a brand.
    pub gfx: (u8, u8, u8),
    /// CPU addresses of a kernel-owned AQL ring, 64-bit packet counters,
    /// and 64-bit hardware doorbell. The counters use packets, not bytes.
    pub ring: usize,
    pub slots: u32,
    pub producer: usize,
    pub consumer: usize,
    pub doorbell: usize,
    pub workspace: usize,
    pub workspace_va: u64,
    pub bytes: usize,
}

fn interval(va: u64, size: usize, align: u64) -> bool {
    va > 0
        && va % align == 0
        && va
            .checked_add(size as u64)
            .is_some_and(|end| end <= (1 << 47))
}

impl Binding {
    fn programs(self) -> Option<(&'static [u8], &'static [u8])> {
        match self.gfx {
            (10, 3, 6) => Some((
                include_bytes!("gemv.gfx1036"),
                include_bytes!("grid.gfx1036"),
            )),
            (11, 0, 0) => Some((
                include_bytes!("gemv.gfx1100"),
                include_bytes!("grid.gfx1100"),
            )),
            _ => None,
        }
    }

    fn valid(self) -> bool {
        if self.adapter.pci_id as u16 != 0x1002
            || self.bytes < WORKSPACE_SIZE
            || !interval(self.workspace_va, WORKSPACE_SIZE, 4096)
            || !(64..=65536).contains(&self.slots)
            || !self.slots.is_power_of_two()
        {
            return false;
        }
        let spans = [
            (self.ring, self.slots as usize * 64, 64),
            (self.producer, 8, 8),
            (self.consumer, 8, 8),
            (self.doorbell, 8, 8),
            (self.workspace, WORKSPACE_SIZE, 4096),
        ];
        spans.iter().enumerate().all(|(i, &(base, len, align))| {
            base != 0
                && base % align == 0
                && base.checked_add(len).is_some()
                && spans[..i]
                    .iter()
                    .all(|&(other, size, _)| other + size <= base || base + len <= other)
        })
    }

    fn distinct(self, va: u64, len: usize, align: u64) -> bool {
        interval(va, len, align)
            && (va + len as u64 <= self.workspace_va
                || self.workspace_va + WORKSPACE_SIZE as u64 <= va)
    }
}

/// A GPU allocation remains mapped and pinned until its owner is dropped.
pub trait Allocation: Send + Sync {
    fn va(&self) -> u64;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Program,
    ReadOnly,
}

/// An exclusive, idle AMD queue supplied by the device manager.
///
/// # Safety
/// The provider has booted the required firmware, checked the GFX IP and
/// provisioned an isolated GPU VM, MQD, coherent AQL ring with INVALID slots,
/// indices and native 64-bit AQL doorbell. All CPU mappings in Binding are
/// kernel-only, stable and correctly sized. The ring, counters and workspace
/// must be CPU/GPU coherent. Only this queue may access the workspace.
/// upload() copies every byte before returning, sets final page permissions
/// (RX for the trusted program, read-only NX for user data) and invalidates
/// stale instruction/data caches. Live allocations cannot alias. All device
/// writes must have ceased before mappings can be released. quarantine()
/// must stop DMA or retain the pins through device teardown even when an
/// allocation is subsequently dropped. Methods run under the GPU lock.
pub unsafe trait AqlLease: Send + Sync {
    fn binding(&self) -> Binding;
    fn upload(&self, bytes: &[u8], access: Access) -> Option<Box<dyn Allocation>>;
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
}

struct Queue {
    b: Binding,
    program: Box<dyn Allocation>,
    program_size: usize,
    grid_offset: u64,
    busy: AtomicBool,
    lost: AtomicBool,
    // Keep the queue alive until all allocations have been released.
    lease: Box<dyn AqlLease>,
}

struct Device(Arc<Queue>);
struct Matrix {
    pin: Box<dyn Allocation>,
    bytes: usize,
    queue: Arc<Queue>,
}

impl Engine for Device {
    fn adapter(&self) -> Adapter {
        self.0.b.adapter
    }
    fn caps(&self) -> u32 {
        if self.0.lost.load(Ordering::Acquire) {
            0
        } else {
            GPU_COMPUTE_GEMV_F32 | GPU_COMPUTE_GEMV_Q8_0 | GPU_COMPUTE_GRID
        }
    }

    fn grid(&mut self, job: Grid<'_>, data: &mut [u8]) -> bool {
        let queue = &self.0;
        if data.len() != job.bytes() || queue.busy.swap(true, Ordering::Acquire) {
            return false;
        }
        let ok = !queue.lost.load(Ordering::Acquire) && queue.run_grid(job, data);
        queue.busy.store(false, Ordering::Release);
        ok
    }

    fn upload(&mut self, data: &[u8]) -> Option<Box<dyn Resident>> {
        if data.is_empty() || data.len() > MAX_COMPUTE_UPLOAD as usize || self.caps() == 0 {
            return None;
        }
        let pin = self.0.lease.upload(data, Access::ReadOnly)?;
        let base = pin.va();
        let code = self.0.program.va();
        if !self.0.b.distinct(base, data.len(), 4)
            || (base < code + self.0.program_size as u64 && code < base + data.len() as u64)
        {
            return None;
        }
        Some(Box::new(Matrix {
            pin,
            bytes: data.len(),
            queue: self.0.clone(),
        }))
    }
}

impl Resident for Matrix {
    fn gemv(&mut self, job: Gemv, input: &[u8], output: &mut [u8]) -> bool {
        if Gemv::new(job.op, job.weights, job.cols, job.rows) != Some(job)
            || self.bytes != job.weight_bytes
            || input.len() != job.cols * 4
            || output.len() != job.rows * 4
            || self.queue.busy.swap(true, Ordering::Acquire)
        {
            return false;
        }
        let ok = !self.queue.lost.load(Ordering::Acquire)
            && self.queue.run(job, self.pin.va(), input, output);
        self.queue.busy.store(false, Ordering::Release);
        ok
    }
}

impl Queue {
    fn fail(&self) -> bool {
        if !self.lost.swap(true, Ordering::AcqRel) {
            self.lease.quarantine();
        }
        false
    }

    fn run(&self, job: Gemv, weights: u64, x: &[u8], y: &mut [u8]) -> bool {
        if self.lease.faulted() {
            return self.fail();
        }
        let kernel = self.program.va()
            + if job.op == GPU_COMPUTE_GEMV_Q8_0 {
                DESCRIPTOR_SIZE
            } else {
                0
            };
        // SAFETY: Matrix::gemv checked the length and acquired the queue.
        unsafe {
            copy_nonoverlapping(x.as_ptr(), (self.b.workspace + X) as *mut u8, x.len());
        }
        self.dispatch(kernel, weights, job.shape(), y)
    }

    fn run_grid(&self, job: Grid<'_>, data: &mut [u8]) -> bool {
        if self.lease.faulted() {
            return self.fail();
        }
        let mut code = [0u32; grid::MAX_WORDS];
        let instructions = &job.words()[3..];
        code[0] = job.output();
        code[1] = (instructions.len() / 2) as u32;
        code[2..2 + instructions.len()].copy_from_slice(instructions);
        const {
            assert!(GRID_CODE + grid::MAX_WORDS * 4 <= X);
        }
        // SAFETY: the exclusively held workspace is coherent and the code
        // is data for the driver-owned evaluator, never executable memory.
        unsafe {
            copy_nonoverlapping(
                code.as_ptr(),
                (self.b.workspace + GRID_CODE) as *mut u32,
                code.len(),
            );
        }
        let kernel = self.program.va() + self.grid_offset;
        data.chunks_mut(Y - X).enumerate().all(|(index, chunk)| {
            let first = index * ((Y - X) / 4);
            let shape = (((chunk.len() / 4) as u64) << 32) | first as u64;
            // SAFETY: the previous packet completed before workspace reuse.
            unsafe {
                copy_nonoverlapping(
                    chunk.as_ptr(),
                    (self.b.workspace + X) as *mut u8,
                    chunk.len(),
                );
            }
            self.dispatch(kernel, self.b.workspace_va + GRID_CODE as u64, shape, chunk)
        })
    }

    fn dispatch(&self, kernel: u64, source: u64, shape: u64, y: &mut [u8]) -> bool {
        let b = self.b;
        let args = [
            source,
            b.workspace_va + X as u64,
            b.workspace_va + Y as u64,
            shape,
        ];
        // First word (header and setup) is published last. The remaining
        // fields follow hsa_kernel_dispatch_packet_t, little endian.
        let payload = [
            32 | (1u32 << 16),
            1,
            ((shape >> 32) as u32).next_multiple_of(32),
            1,
            1,
            0,
            0,
            kernel as u32,
            (kernel >> 32) as u32,
            (b.workspace_va + ARGS as u64) as u32,
            (b.workspace_va >> 32) as u32,
            0,
            0,
            b.workspace_va as u32,
            (b.workspace_va >> 32) as u32,
        ];
        // SAFETY: the provider guarantees pinned coherent storage. Binding
        // verified sizes, alignments and disjointness. Exactly one producer.
        let producer = unsafe { &*(b.producer as *const AtomicU64) };
        let consumer = unsafe { &*(b.consumer as *const AtomicU64) };
        let done = unsafe { &*((b.workspace + 8) as *const AtomicU64) };
        let ticket = producer.load(Ordering::Acquire);
        if ticket.wrapping_sub(consumer.load(Ordering::Acquire)) >= b.slots as u64 {
            return self.fail();
        }
        let slot = b.ring + ((ticket as usize) & (b.slots as usize - 1)) * 64;
        let header = unsafe { &*(slot as *const AtomicU32) };
        if header.load(Ordering::Acquire) & 0xff != PACKET_INVALID {
            return self.fail();
        }
        // SAFETY: shape checks bound the vectors. A completed dispatch is
        // required before this workspace or completion signal can be reused.
        unsafe {
            copy_nonoverlapping(args.as_ptr(), (b.workspace + ARGS) as *mut u64, 4);
            write_bytes((b.workspace + Y) as *mut u8, 0, y.len());
            done.store(1, Ordering::Release);
            producer.store(ticket.wrapping_add(1), Ordering::Release);
            copy_nonoverlapping(payload.as_ptr(), (slot + 4) as *mut u32, payload.len());
            header.store(HEADER, Ordering::Release);
            fence(Ordering::SeqCst);
            write_volatile(b.doorbell as *mut u64, ticket);
        }
        let start = self.lease.micros();
        for poll in 0..4_000_000 {
            let value = done.load(Ordering::Acquire);
            if value == 0 {
                if self.lease.faulted() {
                    return self.fail();
                }
                // SAFETY: the system-scope signal release completed all stores.
                unsafe {
                    copy_nonoverlapping((b.workspace + Y) as *const u8, y.as_mut_ptr(), y.len())
                };
                return true;
            }
            if value != 1
                || (poll % 64 == 0
                    && (self.lease.faulted()
                        || self.lease.micros().wrapping_sub(start) >= MAX_WAIT_US))
            {
                return self.fail();
            }
            spin_loop();
        }
        self.fail()
    }
}

/// Validate grid dispatch and both projections before publishing
/// compute capabilities. The kernel does no floating-point work.
pub(super) fn verified(adapter: Adapter, lease: Box<dyn AqlLease>) -> Option<Box<dyn Engine>> {
    let b = lease.binding();
    if adapter != b.adapter || !b.valid() || lease.faulted() {
        return None;
    }
    let (gemv, grid) = b.programs()?;
    let offset = gemv.len().next_multiple_of(256);
    let mut code = Vec::new();
    code.try_reserve_exact(offset + grid.len()).ok()?;
    code.extend_from_slice(gemv);
    code.resize(offset, 0);
    code.extend_from_slice(grid);
    let mut device = Device(Arc::new(upload_program(lease, &code, offset)?));
    let one = 0x3f800000u32.to_le_bytes();
    let two = 0x40000000u32.to_le_bytes();
    let minus_one = 0xbf800000u32.to_le_bytes();
    let mut x = [0; 128];
    x[0..4].copy_from_slice(&one);
    x[4..8].copy_from_slice(&two);
    x[124..].copy_from_slice(&one);
    let mut f32 = [0; 16];
    f32[4..8].copy_from_slice(&one);
    f32[8..12].copy_from_slice(&minus_one);
    let mut q8 = [0; 68];
    q8[..2].copy_from_slice(&0x3800u16.to_le_bytes());
    q8[3] = 2;
    q8[34..36].copy_from_slice(&0x3c00u16.to_le_bytes());
    q8[67] = 255;
    for (op, cols, data) in [
        (GPU_COMPUTE_GEMV_F32, 2, f32.as_slice()),
        (GPU_COMPUTE_GEMV_Q8_0, 32, q8.as_slice()),
    ] {
        let mut matrix = device.upload(data)?;
        let job = Gemv::new(op, 1, cols, 2)?;
        let mut y = [0; 8];
        if !matrix.gemv(job, &x[..cols * 4], &mut y) || y[..4] != two || y[4..] != minus_one {
            return None;
        }
    }
    if !grid::probe(|job, data| device.grid(job, data)) {
        return None;
    }
    Some(Box::new(device))
}

fn upload_program(lease: Box<dyn AqlLease>, code: &[u8], offset: usize) -> Option<Queue> {
    let b = lease.binding();
    let program = lease.upload(code, Access::Program)?;
    if !b.distinct(program.va(), code.len(), 256) {
        return None;
    }
    // SAFETY: idle, private, validated lease. Initialize a user signal
    // (kind = 1) with zero mailbox, timestamps and reserved fields.
    unsafe {
        write_bytes(b.workspace as *mut u8, 0, 64);
        write_volatile(b.workspace as *mut u64, 1);
    }
    Some(Queue {
        b,
        program,
        program_size: code.len(),
        grid_offset: offset as u64,
        lease,
        busy: AtomicBool::new(false),
        lost: AtomicBool::new(false),
    })
}

pub(crate) mod glass;
