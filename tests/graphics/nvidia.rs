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
use compute::glass::{Glass, GLASS_WORKSPACE_SIZE};
use compute::{Binding, ChannelLease, LocalMemory, Mapping, WeightLease, WORKSPACE_SIZE};
use native::{Adapter, GlassEngine, Queue};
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
        Self::with_size(state, WORKSPACE_SIZE)
    }
    fn with_size(state: Arc<State>, bytes: usize) -> Box<Self> {
        let ctrl = Arena::new(0x3000);
        let work = Arena::new(bytes);
        let b = Binding {
            adapter: ADAPTER,
            sm_version: 0xa04,
            fifo_class: 0xc96f,
            compute_class: 0xcec0,
            work: Mapping {
                cpu: work.0,
                va: BASE,
                len: bytes,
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

        assert_eq!(bits(1344, 51) << 6, BASE + 1024);
        assert_eq!(bits(1395, 13) << 4, 1024);
        assert_eq!(bits(1856, 4), 9);
        assert_eq!(bits(1888, 49) << 8, BASE + 4096);
        if self.work.1.size() == GLASS_WORKSPACE_SIZE {
            assert_eq!(bits(1128, 9), 40);
            assert_eq!(bits(1077, 9), 14464 >> 8);
            assert_eq!(
                self.work.bytes(4096, 14464),
                include_bytes!("../../drivers/gpu/nvidia/glass.sm120")
            );
            let p = |n| self.work.word(1024 + 0x380 + 4usize * n);
            let scene = 24576;
            let frost = scene + 4_800_000;
            let target = frost + 4_800_000;
            for (j, addr) in [scene, frost, target].into_iter().enumerate() {
                assert_eq!(
                    p(j * 2) as u64 | (p(j * 2 + 1) as u64) << 32,
                    BASE + addr as u64
                );
            }
            let n = (p(6) * p(7)) as usize;
            assert_eq!(bits(1248, 32), n.div_ceil(128) as u64);
            assert_eq!(p(8), (p(6) as f32).to_bits());
            assert_eq!(p(9), (p(7) as f32).to_bits());
            assert_eq!(self.work.word(2048), !(i + 1));
            if i == 0 {
                assert_eq!(n, 1024);
                assert_eq!(p(16), 0.6f32.to_bits());
                assert_eq!(self.work.word(scene + 511 * 4), 0xff202020);
                assert_eq!(self.work.word(scene + 512 * 4), 0xffdddddd);
                assert_eq!(self.work.word(frost + 512 * 4), 0xff202020);
            }
            let mode = self.state.mode.load(SeqCst);
            if mode == 1 {
                return;
            }
            if mode == 2 {
                self.work.put(2048, i);
                return;
            }
            // Recorded probe samples only. This exercises the queue and
            // readback checks, not instruction execution.
            for j in 0..n {
                assert_eq!(self.work.word(target + j * 4), 0);
                if mode == 5 && j == n - 1 {
                    continue;
                }
                let sample = if mode == 3 {
                    0
                } else {
                    match j {
                        16 => 83,
                        528 => 132,
                        1008 => 203,
                        _ => 42,
                    }
                };
                self.work.put(target + j * 4, 0xff000000 | sample);
            }
            self.work.put(2048, i + 1);
            return;
        }
        assert_eq!(bits(1128, 9), 18);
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
        assert!(self.work.1.size() == GLASS_WORKSPACE_SIZE || self.state.pinned.load(SeqCst));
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

#[test]
fn glass_checks_lease_probe_and_context_loss() {
    let state = Arc::<State>::default();
    assert!(Glass::open(ADAPTER, Model::make(state.clone())).is_none());
    let mut model = Model::with_size(state.clone(), GLASS_WORKSPACE_SIZE);
    model.b.ring = model.work.0 + GLASS_WORKSPACE_SIZE - 256;
    assert!(Glass::open(ADAPTER, model).is_none());
    assert_eq!(state.posts.load(SeqCst), 0);
    state.mode.store(3, SeqCst);
    assert!(Glass::open(
        ADAPTER,
        Model::with_size(state.clone(), GLASS_WORKSPACE_SIZE)
    )
    .is_none());
    for mode in [1, 2, 4, 5] {
        let state = Arc::<State>::default();
        let mut glass = Glass::open(
            ADAPTER,
            Model::with_size(state.clone(), GLASS_WORKSPACE_SIZE),
        )
        .unwrap();
        assert!(glass.adapter() == ADAPTER);
        let params = [33f32, 17., 8., 1., 16., 16., 1., 0., 0.25, 0., 0., 0.].map(f32::to_bits);
        let scene = [0xff999999; 33 * 17];
        let mut frost = [0xff111111; 33 * 17];
        assert!(!glass.render(17, 33, &scene, &mut frost, &params));
        assert!(!glass.render(33, 17, &scene, &mut frost[1..], &params));
        assert_eq!(state.posts.load(SeqCst), 1);
        assert!(glass.render(33, 17, &scene, &mut frost, &params));
        assert_eq!(frost[560], 0xff00002a);
        state.mode.store(mode, SeqCst);
        frost.fill(0xff111111);
        assert!(!glass.render(33, 17, &scene, &mut frost, &params));
        assert!(state.failed.load(SeqCst));
        let posts = state.posts.load(SeqCst);
        state.mode.store(0, SeqCst);
        assert!(!glass.render(33, 17, &scene, &mut frost, &params));
        assert_eq!(state.posts.load(SeqCst), posts);
        assert_eq!(frost, [0xff111111; 33 * 17]);
    }
}

// Compile the production R570 RPC bridge too. Its transport framing has
// separate transcript coverage in nvidia_encode.rs.
#[allow(dead_code)]
#[path = "../../drivers/gpu/nvidia/encode.rs"]
mod nvenc;
use nvenc::rpc;
#[path = "../../drivers/gpu/nvidia/channel.rs"]
mod channel;

struct Client {
    log: Arc<std::sync::Mutex<Vec<u32>>>,
    fail: u32,
}
impl channel::Client for Client {
    fn control(&mut self, object: u32, op: u32, data: &mut [u8]) -> bool {
        self.log.lock().unwrap().push(op);
        match op {
            0x800292 => {
                assert_eq!((object, data.len()), (1, 404));
                for (i, c) in [3u32, 0xc661, 0xc96f, 0xcec0].into_iter().enumerate() {
                    data[4 * i..4 * i + 4].copy_from_slice(&c.to_le_bytes());
                }
                if self.fail == 1 {
                    data[0] = 101;
                }
            }
            0xc36f0108 => {
                assert_eq!(object, 7);
                data.copy_from_slice(&TOKEN.to_le_bytes());
            }
            0xa06c0101 => {
                assert_eq!(object, 2);
                assert!(data == [1, 0] || data == [0, 0]);
                if data == [0, 0] {
                    return true;
                }
            }
            _ => panic!("unexpected RM control"),
        }
        self.fail != op
    }
    fn alloc(&mut self, parent: u32, object: u32, class: u32, data: &mut [u8]) -> bool {
        self.log.lock().unwrap().push(class);
        if class == 0xc96f {
            assert_eq!((parent, object, data.len()), (2, 7, 368));
            let field = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
            assert_eq!(
                [
                    field(0),
                    field(8),
                    field(12),
                    field(16),
                    field(20),
                    field(24),
                    field(28),
                    field(32),
                    field(128),
                    field(136)
                ],
                [6, 0, 0xbe, 2, 0x4000c0, 3, 4, 5, 0, 1]
            );
        } else {
            assert_eq!((parent, object, class, data.len()), (7, 8, 0xcec0, 0));
        }
        self.fail != class
    }
    fn free(&mut self, object: u32) -> bool {
        self.log.lock().unwrap().push(object);
        self.fail != object
    }
}
struct Owner(Box<Model>, Client);
// SAFETY: Model pins its backing allocations and performs no real I/O.
unsafe impl channel::Owner for Owner {
    type Rm = Client;
    fn rm(&mut self) -> &mut Client {
        &mut self.1
    }
    fn mappings(&self) -> (Binding, channel::Objects) {
        let mut b = self.0.b;
        b.token = 0; // the token must come from the GSP-RM reply
        (
            b,
            channel::Objects {
                device: 1,
                group: 2,
                context: 3,
                vaspace: 4,
                userd: 5,
                notifier: 6,
                channel: 7,
                compute: 8,
                ring_va: 0xbe00000000,
                usermode_class: 0xc661,
            },
        )
    }
    fn micros(&self) -> u64 {
        self.0.micros()
    }
    fn faulted(&self) -> bool {
        self.0.faulted()
    }
    fn quarantine(&self) {
        self.0.quarantine()
    }
}

#[test]
fn rm_allocation_and_rollback() {
    for fail in [1, 0xc96f, 0xcec0, 0xc36f0108, 0xa06c0101, 8, 0] {
        let state = Arc::<State>::default();
        let log = Arc::<std::sync::Mutex<Vec<u32>>>::default();
        let owner = Owner(
            Model::with_size(state.clone(), GLASS_WORKSPACE_SIZE),
            Client {
                log: log.clone(),
                fail,
            },
        );
        let lease = channel::open_glass(ADAPTER, owner);
        if matches!(fail, 0 | 8) {
            let engine = Glass::open(ADAPTER, lease.unwrap()).unwrap();
            let mut queue = Queue::new(ADAPTER);
            assert!(queue.attach_glass(Box::new(engine)));
            assert_eq!(queue.caps(), GPU_COMPUTE_GLASS);
            let job = glass::Job {
                width: 33,
                height: 17,
                pci_id: ADAPTER.pci_id,
                location: ADAPTER.location,
                params: [33f32, 17., 8., 0., 16., 16., 1., 0., 0.2, 0., 0., 0.].map(f32::to_bits),
            };
            assert!(queue.render_glass(&job, &[0; 561], &mut [0; 561]));
            drop(queue);
        } else {
            assert!(lease.is_none());
            assert_eq!(state.posts.load(SeqCst), 0);
        }
        let expected: &[u32] = match fail {
            1 => &[0x800292],
            0xc96f => &[0x800292, 0xc96f],
            0xcec0 => &[0x800292, 0xc96f, 0xcec0, 7],
            0xc36f0108 => &[0x800292, 0xc96f, 0xcec0, 0xc36f0108, 8, 7],
            8 => &[
                0x800292, 0xc96f, 0xcec0, 0xc36f0108, 0xa06c0101, 0xa06c0101, 8,
            ],
            _ => &[
                0x800292, 0xc96f, 0xcec0, 0xc36f0108, 0xa06c0101, 0xa06c0101, 8, 7,
            ],
        };
        assert_eq!(*log.lock().unwrap(), expected);
        assert_eq!(state.failed.load(SeqCst), fail == 8);
    }
}

#[test]
fn glass_loss_revokes_only_the_lost_capability() {
    let gemv = Arc::<State>::default();
    let state = Arc::<State>::default();
    let mut queue = Queue::new(ADAPTER);
    let engine = Glass::open(
        ADAPTER,
        Model::with_size(state.clone(), GLASS_WORKSPACE_SIZE),
    )
    .unwrap();
    assert!(queue.attach_glass(Box::new(engine)));
    assert!(queue.attach(compute::verified(ADAPTER, Model::make(gemv.clone())).unwrap()));
    let ops = GPU_COMPUTE_GEMV_F32 | GPU_COMPUTE_GEMV_Q8_0;
    assert_eq!(queue.caps(), ops | GPU_COMPUTE_GLASS);
    let mut job = glass::Job {
        width: 33,
        height: 17,
        pci_id: ADAPTER.pci_id,
        location: ADAPTER.location ^ 1,
        params: [33f32, 17., 8., 0., 16., 16., 1., 0., 0.2, 0., 0., 0.].map(f32::to_bits),
    };
    let mut dst = [0xff112233; 561];
    assert!(!queue.render_glass(&job, &[0; 561], &mut dst));
    assert_eq!(queue.caps(), ops | GPU_COMPUTE_GLASS);
    job.location = ADAPTER.location;
    state.mode.store(5, SeqCst);
    assert!(!queue.render_glass(&job, &[0; 561], &mut dst));
    assert_eq!(dst, [0xff112233; 561]);
    assert_eq!(queue.caps(), ops);
    assert!(state.failed.load(SeqCst));
    assert!(!gemv.failed.load(SeqCst));
}
