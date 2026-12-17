//! CPU-only command capture. All MMIO and GPU addresses refer to private
//! test storage. The test notifier emulates completion, never a kernel path.
extern crate alloc;
extern crate self as libgpu_abi;
#[path = "../../libs/libgpu_abi/src/lib.rs"]
#[allow(unused_attributes)]
mod abi;
pub use abi::*;
#[path = "../../kernel/src/drivers/gpu/native.rs"]
mod native;

#[path = "../../drivers/gpu/nvidia/mod.rs"]
mod compute;
use compute::{Binding, ChannelLease, LocalMemory, Mapping, WeightLease, WORKSPACE_SIZE};
use native::{Adapter, Queue};
use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Arc;

const ADAPTER: Adapter = Adapter {
    pci_id: 0x2b8510de,
    location: 0xa1000001,
};
const BASE: u64 = 0xb100000000;
const WEIGHTS: u64 = 0x1_ffff_fffc; // exercise 64-bit carry in the address calculation
const TOKEN: u32 = 0x1e1aff00;

// Use raw allocations so the volatile stores target interior-mutable memory.
struct Arena(usize, Layout);
impl Arena {
    fn new(len: usize) -> Self {
        let layout = Layout::from_size_align(len, 4096).unwrap();
        let base = unsafe { alloc_zeroed(layout) } as usize;
        assert_ne!(base, 0);
        Self(base, layout)
    }
    fn word(&self, off: usize) -> u32 {
        assert!(off + 4 <= self.1.size() && off % 4 == 0);
        unsafe { ((self.0 + off) as *const u32).read_volatile() }
    }
    fn put(&self, off: usize, word: u32) {
        assert!(off + 4 <= self.1.size() && off % 4 == 0);
        unsafe { ((self.0 + off) as *mut u32).write_volatile(word) }
    }
    fn bytes(&self, off: usize, n: usize) -> &[u8] {
        assert!(off + n <= self.1.size());
        unsafe { std::slice::from_raw_parts((self.0 + off) as *const u8, n) }
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        unsafe { dealloc(self.0 as *mut u8, self.1) }
    }
}

#[derive(Default)]
struct State {
    posts: AtomicU32,
    mode: AtomicU32,
    failed: AtomicBool,
    pinned: AtomicBool,
    capture: bool,
}

struct Model {
    ctrl: Arena,
    work: Arena,
    memory: Arc<Arena>,
    state: Arc<State>,
    b: Binding,
    tick: AtomicU32,
}

impl Model {
    fn make(state: Arc<State>) -> Box<Self> {
        let ctrl = Arena::new(0x3000);
        let work = Arena::new(WORKSPACE_SIZE);
        let b = Binding {
            adapter: ADAPTER,
            sm_version: 0xa04,
            fifo_class: 0xc96f,
            compute_class: 0xcec0,
            work: Mapping {
                cpu: work.0,
                va: BASE,
                len: WORKSPACE_SIZE,
            },
            local: LocalMemory {
                base: 0xa00000000,
                per_tpc: 0x200000,
                tpcs: 96,
                local_window: 0x729300000000,
                shared_window: 0x729400000000,
            },
            ring: ctrl.0,
            entries: 2,
            userd: ctrl.0 + 0x1000,
            usermode: ctrl.0 + 0x2000,
            token: TOKEN,
        };
        Box::new(Self {
            ctrl,
            work,
            state,
            b,
            memory: Arc::new(Arena::new(64 << 10)),
            tick: AtomicU32::new(0),
        })
    }

    fn complete(&self) {
        if self.ctrl.word(0x2090) != TOKEN {
            return;
        }
        self.ctrl.put(0x2090, 0);
        let i = self.state.posts.fetch_add(1, SeqCst);
        let slot = (i as usize & 1) * 8;
        let entry = self.ctrl.word(slot) as u64 | (self.ctrl.word(slot + 4) as u64) << 32;
        assert_eq!(entry & ((1 << 40) - 1), BASE);
        assert_eq!(entry >> 41, 1 | (19 << 1));
        assert_eq!(self.ctrl.word(0x108c), (i + 1) & 1);

        // Independently decode the incrementing method packets and QMD fields.
        let mut words = 0;
        for (off, count) in [
            (0, 1),
            (0x7b0, 2),
            (0x2a0, 2),
            (0x790, 2),
            (0x2e4, 3),
            (0x2b4, 1),
            (0x2c0, 1),
        ] {
            let header = self.work.word(words * 4);
            assert_eq!(header, 0x20002000 | (count << 16) | off / 4);
            words += 1 + count as usize;
        }
        assert_eq!(self.work.word(4), 0xcec0);
        assert_eq!(self.work.word(18 * 4), 9);
        let q = self.work.word(16 * 4) as u64 * 256;
        assert_eq!(q, BASE + 256);
        let bits = |lo: usize, n: usize| {
            let mut field = 0u64;
            for k in 0..n {
                let b = lo + k;
                field |= ((self.work.word(256 + (b / 32) * 4) >> (b % 32)) as u64 & 1) << k;
            }
            field
        };
        assert_eq!(bits(151, 3), 2);
        assert_eq!(bits(288, 4), 11);
        assert_eq!(bits(448, 8), 0xa4);
        assert_eq!(bits(468, 4), 5);
        assert_eq!(bits(480, 57), BASE + 2048);
        assert_eq!(bits(544, 32), i as u64 + 1);
        assert_eq!(bits(1024, 53) << 4, BASE + 4096);
        assert_eq!(bits(1088, 16), 128);
        assert_eq!(bits(1128, 9), 18);
        assert_eq!(bits(1344, 51) << 6, BASE + 1024);
        assert_eq!(bits(1395, 13) << 4, 1024);
        assert_eq!(bits(1856, 4), 9);
        assert_eq!(bits(1888, 49) << 8, BASE + 4096);
        assert_eq!(
            self.work.bytes(4096, 1408),
            include_bytes!("../../drivers/gpu/nvidia/gemv.sm120")
        );
        let p = |n| self.work.word(1024 + 0x380 + 4usize * n);
        assert_eq!(p(0) as u64 | (p(1) as u64) << 32, WEIGHTS);
        assert_eq!(p(2) as u64 | (p(3) as u64) << 32, BASE + 0x3000);
        assert_eq!(p(4) as u64 | (p(5) as u64) << 32, BASE + 0x83000);
        let job = Gemv::new(p(8), 1, p(6) as usize, p(7) as usize).unwrap();
        assert_eq!(bits(1248, 32), job.rows.div_ceil(4) as u64);
        assert_eq!(self.work.word(2048), !(i + 1));
        let weights = self.memory.bytes(0, job.weight_bytes);
        let x = self.work.bytes(0x3000, job.cols * 4);
        if self.state.capture {
            if let Some(dir) = std::env::var_os("NV_CAPTURE") {
                let path = std::path::PathBuf::from(dir).join(format!("{i}.bin"));
                std::fs::write(path, [self.work.bytes(0, 0x3000), x, weights].concat()).unwrap();
            }
        }
        // Model the output and signal. nvidia_shader.py separately runs
        // nvdisasm's instruction stream against the captured CB0 and inputs.
        let mode = self.state.mode.load(SeqCst);
        if mode == 1 {
            return;
        } // device timeout
        if mode == 2 {
            self.work.put(2048, i);
            return;
        } // stale release
        for row in 0..job.rows {
            let mut sum = 0f32;
            for c in 0..job.cols {
                let index = row * job.cols + c;
                let w = match job.op {
                    GPU_COMPUTE_GEMV_F32 => f32_at(weights, index),
                    GPU_COMPUTE_GEMV_Q8_0 => {
                        let block = &weights[index / 32 * 34..];
                        let scale = match u16::from_le_bytes([block[0], block[1]]) {
                            0x3800 => 0.5,
                            0x3c00 => 1.0,
                            _ => unreachable!(),
                        };
                        scale * (block[2 + index % 32] as i8 as f32)
                    }
                    _ => unreachable!(),
                };
                sum += f32_at(x, c) * w;
            }
            self.work
                .put(0x83000 + row * 4, if mode == 3 { 0 } else { sum.to_bits() });
        }
        self.work.put(2048, i + 1);
    }
}

fn f32_at(bytes: &[u8], n: usize) -> f32 {
    f32::from_le_bytes(bytes[n * 4..n * 4 + 4].try_into().unwrap())
}

struct Allocation(Arc<Arena>, Arc<State>);
impl WeightLease for Allocation {
    fn mapping(&self) -> Mapping {
        Mapping {
            cpu: self.0 .0,
            va: WEIGHTS,
            len: self.0 .1.size(),
        }
    }
}
impl Drop for Allocation {
    fn drop(&mut self) {
        assert!(self.1.pinned.swap(false, SeqCst));
    }
}

// SAFETY: single-threaded per instance, no external device, real private
// allocations, and synchronous completion or quarantine in the calling thread.
unsafe impl ChannelLease for Model {
    fn binding(&self) -> Binding {
        self.b
    }
    fn allocate_weights(&self, _: usize) -> Option<Box<dyn WeightLease>> {
        assert!(!self.state.pinned.swap(true, SeqCst));
        Some(Box::new(Allocation(
            self.memory.clone(),
            self.state.clone(),
        )))
    }
    fn micros(&self) -> u64 {
        self.complete();
        self.tick.fetch_add(10_000, SeqCst) as u64
    }
    fn faulted(&self) -> bool {
        self.state.mode.load(SeqCst) == 4
    }
    fn quarantine(&self) {
        assert!(self.state.pinned.load(SeqCst));
        assert!(!self.state.failed.swap(true, SeqCst));
    }
}

#[test]
fn rejects_unrelated_or_incomplete_channel_before_posting() {
    let state = Arc::<State>::default();
    let changes: &[fn(&mut Binding)] = &[
        |b| b.adapter.location += 1,
        |b| b.compute_class = 0xc7c0,
        |b| b.sm_version = 0xa00,
        |b| b.fifo_class = 0xc86f,
        |b| b.entries = 3,
        |b| b.work.va = 1 << 40,
        |b| b.work.va += 4,
        |b| b.work.len -= 1,
        |b| b.local.per_tpc = 0,
        |b| b.local.base = BASE,
        |b| b.userd = b.ring,
        |b| b.ring = usize::MAX - 7,
    ];
    for change in changes {
        let mut model = Model::make(state.clone());
        change(&mut model.b);
        assert!(compute::verified(ADAPTER, model).is_none());
    }
    assert_eq!(state.posts.load(SeqCst), 0);
}

#[test]
fn wrong_readback_rejects_attachment() {
    let state = Arc::<State>::default();
    state.mode.store(3, SeqCst);
    assert!(compute::verified(ADAPTER, Model::make(state.clone())).is_none());
    assert_eq!(state.posts.load(SeqCst), 1);
    assert!(!state.pinned.load(SeqCst));
}

#[test]
fn timeout_stale_release_and_fault_quarantine_before_retirement() {
    for mode in [1, 2, 4] {
        let state = Arc::<State>::default();
        let mut engine = compute::verified(ADAPTER, Model::make(state.clone())).unwrap();
        let mut weights = engine.upload(&[0; 4]).unwrap();
        state.mode.store(mode, SeqCst);
        let mut out = [0xaa; 4];
        let job = Gemv::new(1, 1, 1, 1).unwrap();
        assert!(!weights.gemv(job, &[0; 4], &mut out));
        assert_eq!(out, [0xaa; 4]);
        assert_eq!(engine.caps(), 0);
        assert!(engine.upload(&[0; 4]).is_none());
        assert!(!weights.gemv(job, &[0; 4], &mut out));
        assert!(state.failed.load(SeqCst));
        drop(weights);
        assert!(!state.pinned.load(SeqCst));
    }
}

#[test]
fn resident_matrices_ring_wrap_and_ownership() {
    let state = Arc::new(State {
        capture: true,
        ..Default::default()
    });
    let mut queue = Queue::new(ADAPTER);
    assert_eq!(queue.caps(), 0);
    assert!(queue.attach(compute::verified(ADAPTER, Model::make(state.clone())).unwrap()));
    assert_eq!(queue.info().caps, 3);
    // Verified GEMV support alone cannot opt a queue into integer dispatch.
    let mut data = [0x5a; 256];
    let job = Grid::parse(&grid::PROBE, 2, data.len()).unwrap();
    assert!(!queue.grid(job, &mut data));
    assert_eq!(data, [0x5a; 256]);
    for (op, cols, rows) in [
        (1, 1, 1),
        (1, 31, 5),
        (1, 32, 8),
        (1, 33, 7),
        (1, 257, 17),
        (2, 32, 3),
        (2, 96, 9),
        (2, 288, 19),
    ] {
        let size = Gemv::new(op, 1, cols, rows).unwrap().weight_bytes;
        let id = queue.create(0x1000, size as u32).unwrap();
        let job = Gemv::new(op, id, cols, rows).unwrap();
        let mut weights = Vec::new();
        if op == 1 {
            for j in 0..cols * rows {
                weights.extend_from_slice(&((j % 13) as f32 - 6.0).to_le_bytes());
            }
        } else {
            for block in 0..cols * rows / 32 {
                weights.extend_from_slice(
                    &(if block % 2 == 0 { 0x3800u16 } else { 0x3c00u16 }).to_le_bytes(),
                );
                weights.extend((0..32).map(|k| (block * 3 + k * 71) as u8));
            }
        }
        assert!(queue.upload(0x1000, id, &weights));
        assert!(!queue.upload(0x1000, id, &weights));
        let x: Vec<_> = (0..cols)
            .flat_map(|j| ((j % 7) as f32 - 3.0).to_le_bytes())
            .collect();
        let mut out = vec![0xbb; rows * 4];
        assert!(!queue.dispatch(0x2000, job, &x, &mut out));
        assert!(!queue.dispatch(0x1000, job, &x[4..], &mut out));
        assert!(queue.dispatch(0x1000, job, &x, &mut out));
        let mut again = vec![0; rows * 4];
        assert!(queue.dispatch(0x1000, job, &x, &mut again));
        assert_eq!(out, again);
        assert!(queue.destroy(0x1000, id));
        assert!(!state.pinned.load(SeqCst));
    }
    queue.release(0x1000);
    assert_eq!(state.posts.load(SeqCst), 18);
}
