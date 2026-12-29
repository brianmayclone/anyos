// Built into the x86-64 kernel as nvidia_fb::compute.
//! NV C96F / CEC0 submission for an exclusively leased Blackwell SM 12.0
//! compute channel. Provisioning (GSP, VM, TSG, context, notifier) belongs
//! to the device manager, not to the display probe or the calling process.
pub(crate) mod glass;
mod launch;

use super::native::{Adapter, Engine, Resident};
use alloc::{boxed::Box, sync::Arc};
use core::{
    hint::spin_loop,
    ptr::{copy_nonoverlapping, read_volatile, write_bytes, write_volatile},
    sync::atomic::{fence, AtomicBool, AtomicU32, Ordering},
};
pub(super) use launch::valid_range;
use launch::{Launch, CB0, CODE, PROGRAM, PUSH, QMD, RELEASE, X, Y};
pub use launch::{LocalMemory, WORKSPACE_SIZE};
use libgpu_abi::{Gemv, GPU_COMPUTE_GEMV_F32, GPU_COMPUTE_GEMV_Q8_0, MAX_COMPUTE_UPLOAD};

const TIMEOUT_US: u64 = 50_000;
pub(super) const GP_PUT: usize = 0x8c;
const BELL: usize = 0x90;

/// Kernel virtual address and corresponding GPU virtual address. Never a
/// user pointer, host physical address or offset in the scanout framebuffer.
#[derive(Clone, Copy)]
pub struct Mapping {
    pub cpu: usize,
    pub va: u64,
    pub len: usize,
}

#[derive(Clone, Copy)]
pub struct Binding {
    pub adapter: Adapter,
    /// NV2080 GR_INFO SM_VERSION (hardware revision, not CUDA compute capability).
    pub sm_version: u16,
    pub fifo_class: u16,
    pub compute_class: u16,
    pub work: Mapping,
    pub local: LocalMemory,
    /// Kernel mappings of the ring, channel USERD and usermode registers.
    pub ring: usize,
    pub entries: u32,
    pub userd: usize,
    pub usermode: usize,
    /// Work submit token returned for this channel by RM.
    pub token: u32,
}

fn cpu_range(base: usize, len: usize, align: usize) -> bool {
    base != 0 && base % align == 0 && base.checked_add(len).is_some()
}

impl Binding {
    fn valid(&self) -> bool {
        self.valid_size(WORKSPACE_SIZE)
    }

    pub(super) fn valid_size(&self, size: usize) -> bool {
        let w = self.work;
        if self.adapter.pci_id as u16 != 0x10de
            || self.sm_version != 0x0a04
            || self.fifo_class != 0xc96f
            || self.compute_class != 0xcec0
            || w.len < size
            || !cpu_range(w.cpu, size, 4096)
            || w.va & 4095 != 0
            || !valid_range(w.va, size, 40)
            || !self.local.valid()
            || !self.local.disjoint(w.va, size)
            || !self.entries.is_power_of_two()
            || !(2..=65536).contains(&self.entries)
        {
            return false;
        }
        let spans = self.cpu_spans(size);
        spans.iter().enumerate().all(|(i, &(base, len))| {
            cpu_range(base, len, 8)
                && spans[..i]
                    .iter()
                    .all(|&(other, bytes)| other + bytes <= base || base + len <= other)
        })
    }

    fn cpu_spans(&self, size: usize) -> [(usize, usize); 4] {
        [
            (self.work.cpu, size),
            (self.ring, self.entries as usize * 8),
            (self.userd, GP_PUT + 4),
            (self.usermode, BELL + 4),
        ]
    }

    fn accepts(&self, m: Mapping, len: usize) -> bool {
        m.len >= len
            && cpu_range(m.cpu, len, 4)
            && m.va & 3 == 0
            && valid_range(m.va, len, 49)
            && self.local.disjoint(m.va, len)
            && (m.va + len as u64 <= self.work.va || self.work.va + WORKSPACE_SIZE as u64 <= m.va)
            && self
                .cpu_spans(WORKSPACE_SIZE)
                .into_iter()
                .all(|(base, n)| m.cpu + len <= base || base + n <= m.cpu)
    }
}

/// The allocation's destructor releases the pin and backing memory.
pub trait WeightLease: Send {
    fn mapping(&self) -> Mapping;
}

/// An already provisioned, idle and isolated channel, with a zero initial
/// GP_PUT and a CEC0 compute object allocated in this channel.
///
/// # Safety
/// All returned mappings must be exclusive, stable, pinned and CPU/GPU
/// coherent through the corresponding lease's Drop. The workspace must
/// permit instruction fetch at CODE, and all memory including per-TPC
/// backing must be mapped in the same private GPU VM. No CPU or other
/// channel may write a mapping concurrently. BAR registers and USERD must
/// match THIS channel. The provider must check topology, GSP status, DMA
/// isolation and notifier state before leasing. Failure recovery must run
/// without acquiring the global GPU mutex. On timeout, quarantine must
/// block further DMA before any lease can be recycled, even if this means
/// retaining the underlying pinned memory until device teardown.
pub unsafe trait ChannelLease: Send + Sync {
    fn binding(&self) -> Binding;
    fn allocate_weights(&self, bytes: usize) -> Option<Box<dyn WeightLease>>;
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
}

struct Queue {
    b: Binding,
    lease: Box<dyn ChannelLease>,
    busy: AtomicBool,
    lost: AtomicBool,
    seq: AtomicU32,
}
struct Device(Arc<Queue>);
struct Matrix {
    // Drop the buffer before releasing the last reference to the channel.
    _pin: Box<dyn WeightLease>,
    va: u64,
    len: usize,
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
            GPU_COMPUTE_GEMV_F32 | GPU_COMPUTE_GEMV_Q8_0
        }
    }

    fn upload(&mut self, data: &[u8]) -> Option<Box<dyn Resident>> {
        if data.is_empty() || data.len() > MAX_COMPUTE_UPLOAD as usize || self.caps() == 0 {
            return None;
        }
        let pin = self.0.lease.allocate_weights(data.len())?;
        let mapping = pin.mapping();
        if !self.0.b.accepts(mapping, data.len()) {
            return None;
        }
        // SAFETY: fresh private upload mapping, owned and pinned by Matrix.
        unsafe { copy_nonoverlapping(data.as_ptr(), mapping.cpu as *mut u8, data.len()) };
        fence(Ordering::SeqCst);
        Some(Box::new(Matrix {
            _pin: pin,
            va: mapping.va,
            len: data.len(),
            queue: self.0.clone(),
        }))
    }
}

impl Resident for Matrix {
    fn gemv(&mut self, job: Gemv, input: &[u8], output: &mut [u8]) -> bool {
        if Gemv::new(job.op, job.weights, job.cols, job.rows) != Some(job)
            || job.weight_bytes != self.len
            || input.len() != job.cols * 4
            || output.len() != job.rows * 4
            || self.queue.busy.swap(true, Ordering::Acquire)
        {
            return false;
        }
        let ok =
            !self.queue.lost.load(Ordering::Acquire) && self.queue.run(job, self.va, input, output);
        self.queue.busy.store(false, Ordering::Release);
        ok
    }
}

impl Queue {
    // Exactly one outstanding descriptor. GP_GET is not exposed by C96F.
    // The semaphore, never the updated GP_PUT, grants workspace reuse.
    fn run(&self, job: Gemv, weights: u64, x: &[u8], y: &mut [u8]) -> bool {
        if self.lease.faulted() {
            return self.fail();
        }
        let base = self.b.work.cpu;
        // SAFETY: the checked GEMV dimensions fit the dedicated workspace.
        unsafe {
            copy_nonoverlapping(x.as_ptr(), (base + X) as *mut u8, x.len());
            write_bytes((base + Y) as *mut u8, 0, y.len());
        }
        if !self.submit(|seq| Launch::new(self.b.work.va, self.b.local, weights, job, seq)) {
            return false;
        }
        // SAFETY: ordered completion grants exclusive CPU access to Y.
        unsafe { copy_nonoverlapping((base + Y) as *const u8, y.as_mut_ptr(), y.len()) };
        true
    }

    fn submit(&self, build: impl FnOnce(u32) -> Launch) -> bool {
        let b = &self.b;
        if self.lease.faulted() {
            return self.fail();
        }
        let slot = self.seq.load(Ordering::Relaxed) & (b.entries - 1);
        let seq = self.seq.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let launch = build(seq);
        let base = b.work.cpu;
        let done = (base + RELEASE) as *mut u32;
        // SAFETY: Binding::valid verifies sizes and alignment. The queue
        // lock or unique ownership and lease exclude a second writer.
        unsafe {
            copy_nonoverlapping(
                launch.push.as_ptr(),
                (base + PUSH) as *mut u32,
                launch.push.len(),
            );
            copy_nonoverlapping(
                launch.qmd.as_ptr(),
                (base + QMD) as *mut u32,
                launch.qmd.len(),
            );
            copy_nonoverlapping(
                launch.cb.as_ptr(),
                (base + CB0) as *mut u32,
                launch.cb.len(),
            );
            write_volatile(done, !seq);
            write_volatile((b.ring as *mut u64).add(slot as usize), launch.entry);
            fence(Ordering::SeqCst);
            write_volatile((b.userd + GP_PUT) as *mut u32, seq & (b.entries - 1));
            fence(Ordering::SeqCst);
            write_volatile((b.usermode + BELL) as *mut u32, b.token);
        }

        let start = self.lease.micros();
        // Keep a second bound for a stopped clock. No sleeps, no IRQ
        // dependency, and never retry a potentially outstanding DMA.
        for poll in 0..4_000_000 {
            // SAFETY: volatile reads of the pinned, aligned completion word.
            if unsafe { read_volatile(done) } == seq {
                fence(Ordering::SeqCst);
                if self.lease.faulted() {
                    return self.fail();
                }
                return true;
            }
            if poll % 64 == 0
                && (self.lease.faulted() || self.lease.micros().wrapping_sub(start) >= TIMEOUT_US)
            {
                return self.fail();
            }
            spin_loop();
        }
        self.fail()
    }

    fn fail(&self) -> bool {
        self.lost.store(true, Ordering::Release);
        self.lease.quarantine();
        false
    }
}

/// Validate both paths with small, exactly representable projections before
/// the firmware driver is allowed to expose any capability through syscall 520.
pub(super) fn verified(adapter: Adapter, lease: Box<dyn ChannelLease>) -> Option<Box<dyn Engine>> {
    let binding = lease.binding();
    if binding.adapter != adapter || !binding.valid() || lease.faulted() {
        return None;
    }
    // SAFETY: no work pending, and the whole mapped workspace belongs to us.
    unsafe {
        write_bytes(binding.work.cpu as *mut u8, 0, WORKSPACE_SIZE);
        copy_nonoverlapping(
            PROGRAM.as_ptr(),
            (binding.work.cpu + CODE) as *mut u8,
            PROGRAM.len(),
        );
    }
    let mut device = Device(Arc::new(Queue {
        b: binding,
        lease,
        busy: AtomicBool::new(false),
        lost: AtomicBool::new(false),
        seq: AtomicU32::new(0),
    }));
    // Encode FP32 directly to avoid changing the kernel's FPU state.
    let one = 0x3f800000u32.to_le_bytes();
    let two = 0x40000000u32.to_le_bytes();
    let mut x = [0u8; 256];
    x[..4].copy_from_slice(&one);
    x[4..8].copy_from_slice(&two);
    x[252..].copy_from_slice(&one);
    let mut fp = [0u8; 24];
    fp[..4].copy_from_slice(&one);
    fp[16..20].copy_from_slice(&one);
    let mut q = [0u8; 68];
    q[..2].copy_from_slice(&0x3800u16.to_le_bytes()); // scale 0.5
    q[2] = 4;
    q[34..36].copy_from_slice(&0x3c00u16.to_le_bytes()); // scale 1
    q[67] = 0xff; // -1
    let mut y = [0u8; 8];
    if !device
        .upload(&fp)?
        .gemv(Gemv::new(GPU_COMPUTE_GEMV_F32, 1, 3, 2)?, &x[..12], &mut y)
        || y[..4] != one
        || y[4..] != two
        || !device
            .upload(&q)?
            .gemv(Gemv::new(GPU_COMPUTE_GEMV_Q8_0, 1, 64, 1)?, &x, &mut y[..4])
        || y[..4] != one
    {
        return None;
    }
    Some(Box::new(device))
}
