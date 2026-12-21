//! Exercise the real GPU queue against isolated host memory. The optional
//! remu build executes the exact AMD machine code referenced by the packet.
use super::{amd, native, GpuDriver, PciDevice, ACTIVE, BOOT_FB, CARD, SCREEN};
#[cfg(remu)]
use super::{buffer, Gemv};
use amd::compute::gfx11::{Placement, Region, Rs64, Tables, Usage};
use amd::compute::radeon::Inventory;
use amd::compute::{Access, Allocation, AqlLease, Binding, WORKSPACE_SIZE};
use std::alloc::{alloc_zeroed, dealloc, Layout};
#[cfg(remu)]
use std::ptr::read_volatile;
use std::ptr::{copy_nonoverlapping, write_volatile};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    Arc,
};

const NAVI31: PciDevice = PciDevice {
    device_id: 0x744c,
    ..CARD
};

struct Pages(usize, Layout);
impl Pages {
    fn new(n: usize) -> Self {
        let layout = Layout::from_size_align(n, 4096).unwrap();
        let base = unsafe { alloc_zeroed(layout) } as usize;
        assert_ne!(base, 0);
        Self(base, layout)
    }
}
impl Drop for Pages {
    fn drop(&mut self) {
        unsafe { dealloc(self.0 as *mut u8, self.1) }
    }
}
impl Allocation for Pages {
    fn va(&self) -> u64 {
        self.0 as u64
    }
}

#[derive(Default)]
struct State {
    time: AtomicU64,
    lost: AtomicBool,
    stall: AtomicBool,
    #[cfg(remu)]
    submitted: AtomicUsize,
    program: AtomicUsize,
    size: AtomicUsize,
    weights: AtomicUsize,
}
struct EmulatedQueue {
    _pages: Pages,
    b: Binding,
    state: Arc<State>,
}
impl EmulatedQueue {
    fn new(state: &Arc<State>) -> Box<Self> {
        let pages = Pages::new(WORKSPACE_SIZE + 8192);
        let b = Binding {
            adapter: native::Adapter {
                pci_id: 0x744c1002,
                location: 0x06010307,
            },
            gfx: (11, 0, 0),
            ring: pages.0,
            slots: 64,
            producer: pages.0 + 4096,
            consumer: pages.0 + 4104,
            doorbell: pages.0 + 4112,
            workspace: pages.0 + 8192,
            workspace_va: (pages.0 + 8192) as u64,
            bytes: WORKSPACE_SIZE,
        };
        unsafe {
            for i in 0..64 {
                write_volatile((b.ring + i * 64) as *mut u32, 1);
            }
            write_volatile(b.doorbell as *mut u64, u64::MAX);
        }
        Box::new(Self {
            _pages: pages,
            b,
            state: state.clone(),
        })
    }

    #[cfg(remu)]
    fn consume(&self) {
        let b = self.b;
        // No GPU thread. Service the doorbell synchronously when the
        // submitter polls queue state, using the published fields only.
        unsafe {
            let ticket = read_volatile(b.consumer as *const u64);
            let next = read_volatile(b.producer as *const u64);
            if ticket == next {
                return;
            }
            assert_eq!(next, ticket + 1);
            assert_eq!(read_volatile(b.doorbell as *const u64), ticket);
            let slot = (b.ring + (ticket % 64) as usize * 64) as *mut u32;
            let fields = std::slice::from_raw_parts(slot, 16);
            assert_eq!(&fields[0..3], &[0x11502, 0x10020, 1]);
            assert_eq!(&fields[4..8], &[1, 1, 0, 0]);
            let word = |i: usize| fields[i] as usize | ((fields[i + 1] as usize) << 32);
            assert_eq!(word(12), 0);
            let done = word(14);
            assert_eq!(done, b.workspace);
            assert_eq!(read_volatile(done as *const u64), 1);
            assert_eq!(read_volatile((done + 8) as *const u64), 1);
            let params = word(10);
            assert_eq!(params, done + 256);
            let args = std::slice::from_raw_parts(params as *const u64, 4);
            let width = args[3] as u32 as usize;
            let rows = (args[3] >> 32) as usize;
            assert_eq!(fields[3] as usize, rows.next_multiple_of(32));
            assert_eq!(args[1], (done + 4096) as u64);
            assert_eq!(args[2], args[1] + 524288);
            let kd = word(8);
            let base = self.state.program.load(Ordering::Relaxed);
            let end = base + self.state.size.load(Ordering::Relaxed);
            let grid_offset = include_bytes!("../../drivers/gpu/amd/gemv.gfx1100")
                .len()
                .next_multiple_of(256);
            if end - base == include_bytes!("../../drivers/gpu/amd/glass.gfx1100").len() {
                assert_eq!(kd, base);
                let header = std::slice::from_raw_parts(args[1] as *const u32, 16);
                let pixels = (header[12] * header[13]) as usize;
                assert_eq!(self.state.weights.load(Ordering::Relaxed), pixels * 4);
                assert!(width + rows <= pixels && rows <= 131072 - 16);
            } else if kd == base + grid_offset {
                assert_eq!(args[0], (done + 512) as u64);
                assert!(rows <= 131072);
            } else {
                assert!(kd == base || kd == base + 64);
                let stride = if kd == base {
                    width * 4
                } else {
                    width / 32 * 34
                };
                assert_eq!(stride * rows, self.state.weights.load(Ordering::Relaxed));
            }
            let addr = kd + read_volatile((kd + 16) as *const u64) as usize;
            assert!(addr >= base + 128 && addr < end && addr % 256 == 0);
            let rc = run_asm(
                addr as *const u8,
                (end - addr) as u32,
                fields[3] / 32,
                1,
                1,
                fields[1] & 65535,
                1,
                1,
                params as *const u64,
            );
            assert_eq!(rc, 0, "Remu rejected an instruction");
            self.state.submitted.fetch_add(1, Ordering::Relaxed);
            write_volatile(slot, 1);
            write_volatile(b.consumer as *mut u64, next);
            write_volatile((done + 8) as *mut u64, 0);
        }
    }
}

#[cfg(remu)]
#[link(name = "remu")]
extern "C" {
    fn run_asm(
        code: *const u8,
        size: u32,
        gx: u32,
        gy: u32,
        gz: u32,
        lx: u32,
        ly: u32,
        lz: u32,
        args: *const u64,
    ) -> i32;
}

// All pointers are test-owned allocations. There is no physical device,
// external writer, background worker, MMIO or asynchronous DMA here.
unsafe impl AqlLease for EmulatedQueue {
    fn binding(&self) -> Binding {
        self.b
    }
    fn upload(&self, bytes: &[u8], access: Access) -> Option<Box<dyn Allocation>> {
        let p = Pages::new(bytes.len());
        unsafe { copy_nonoverlapping(bytes.as_ptr(), p.0 as *mut u8, bytes.len()) };
        if access == Access::Program {
            self.state.program.store(p.0, Ordering::Relaxed);
            self.state.size.store(bytes.len(), Ordering::Relaxed);
        } else {
            self.state.weights.store(bytes.len(), Ordering::Relaxed);
        }
        Some(Box::new(p))
    }
    fn micros(&self) -> u64 {
        let inc = if self.state.stall.load(Ordering::Relaxed) {
            60000
        } else {
            1
        };
        self.state.time.fetch_add(inc, Ordering::Relaxed)
    }
    fn faulted(&self) -> bool {
        #[cfg(remu)]
        if !self.state.stall.load(Ordering::Relaxed) {
            self.consume();
        }
        self.state.lost.load(Ordering::Relaxed)
    }
    fn quarantine(&self) {
        self.state.lost.store(true, Ordering::Release);
    }
}

fn display(run: impl FnOnce(&mut dyn GpuDriver)) {
    BOOT_FB.set(Some(&SCREEN));
    assert!(amd::init_and_register(&NAVI31));
    ACTIVE.with_borrow_mut(|g| run(g.as_mut().unwrap().as_mut()));
}

#[test]
fn rejects_alias_wrong_adapter_and_unknown_ip() {
    display(|gpu| {
        let state = Arc::new(State::default());
        let mut bad = EmulatedQueue::new(&state);
        bad.b.doorbell = bad.b.producer;
        assert!(!amd::attach_compute(gpu, bad));
        let mut bad = EmulatedQueue::new(&state);
        bad.b.adapter.location += 1;
        assert!(!amd::attach_compute(gpu, bad));
        let mut bad = EmulatedQueue::new(&state);
        bad.b.gfx = (12, 0, 0);
        assert!(!amd::attach_compute(gpu, bad));
        assert_eq!(state.program.load(Ordering::Relaxed), 0);
        assert_eq!(gpu.compute_caps(), 0);
    });
}

#[test]
fn timeout_never_advertises_compute() {
    display(|gpu| {
        let state = Arc::new(State::default());
        state.stall.store(true, Ordering::Release);
        assert!(!amd::attach_compute(gpu, EmulatedQueue::new(&state)));
        assert!(state.lost.load(Ordering::Acquire));
        assert_eq!(gpu.compute_caps(), 0);
    });
}

#[cfg(remu)]
#[test]
fn gfx1100_driver_runs_compute_kernels_and_retires_stalled_queue() {
    display(|gpu| {
        let state = Arc::new(State::default());
        assert!(amd::attach_compute(gpu, EmulatedQueue::new(&state)));
        assert_eq!(gpu.compute_caps(), 3 | libgpu_abi::GPU_COMPUTE_GRID);
        assert_eq!(state.submitted.load(Ordering::Relaxed), 3);
        use libgpu_abi::grid::*;
        let code = [
            MAGIC,
            37,
            4,
            LITERAL,
            33,
            MUL | (1 << 8) | (2 << 16),
            0,
            XOR | (3 << 8),
            0,
        ];
        let job = libgpu_abi::Grid::parse(&code, 3, 444).unwrap();
        let mut data = [0u8; 444];
        for (i, dst) in data.chunks_exact_mut(4).enumerate() {
            dst.copy_from_slice(&(i as u32 + 17).to_le_bytes());
        }
        assert!(!gpu.compute_grid(job, &mut data[..440]));
        assert!(gpu.compute_grid(job, &mut data));
        for (i, v) in data.chunks_exact(4).enumerate() {
            assert_eq!(v, (((i as u32 + 17) * 33) ^ i as u32).to_le_bytes());
        }
        // Match linux_grid.comp and cross the staging boundary. The last
        // partial wave must keep its global ID after workspace reuse.
        let code = [
            MAGIC,
            17,
            13,
            LITERAL,
            123,
            ADD | (1 << 8) | (2 << 16),
            0,
            LITERAL,
            2,
            SHL | (4 << 16),
            0,
            XOR | (3 << 8) | (5 << 16),
            0,
            LITERAL,
            1,
            SHR | (6 << 8) | (7 << 16),
            0,
            LITERAL,
            0x80000000,
            OR | (8 << 8) | (9 << 16),
            0,
            LITERAL,
            15,
            AND | (11 << 16),
            0,
            SUB | (10 << 8) | (12 << 16),
            0,
        ];
        let count = 17 * 7711;
        let mut data = vec![0u8; count * 4];
        let job = Grid::parse(&code, 7711, data.len()).unwrap();
        for (i, dst) in data.chunks_exact_mut(4).enumerate() {
            dst.copy_from_slice(&(i as u32 + 17).to_le_bytes());
        }
        assert!(gpu.compute_grid(job, &mut data));
        for (i, v) in data.chunks_exact(4).enumerate() {
            let i = i as u32;
            let t = (i + 17 + 123) ^ (i << 2);
            assert_eq!(v, (((t >> 1) | 0x80000000) - (i & 15)).to_le_bytes());
        }
        let mut checked = 0;
        for (op, rows, cols, repeat) in [
            (1, 35, 67, 2),
            (2, 37, 96, 2),
            // Same projection shapes as the VirGL probe. Reuse resident
            // weights with different vectors, including a partial wave.
            (1, 37, 384, 2),
            (2, 37, 384, 2),
            (2, 4104, 288, 2),
            (2, 7, 32, 64),
        ] {
            let mut weights = Vec::new();
            let mut floats = Vec::new();
            for r in 0..rows {
                for col in 0..cols {
                    let v = ((r * 17 + col * 13) % 256) as u8 as i8;
                    if op == 1 {
                        let f = v as f32 / 64.;
                        weights.extend(f.to_le_bytes());
                        floats.push(f);
                    } else {
                        let half = if (r + col / 32) % 2 == 0 {
                            0x2800u16
                        } else {
                            0xb800u16
                        };
                        if col % 32 == 0 {
                            weights.extend(half.to_le_bytes());
                        }
                        weights.push(v as u8);
                        floats.push(v as f32 * if half == 0x2800 { 1. / 32. } else { -0.5 });
                    }
                }
            }
            let handle = buffer(gpu, weights.len() as u32).unwrap();
            assert!(gpu.dma_surface_upload(handle, &weights, weights.len() as u32, 1));
            let job = Gemv::new(op, handle, cols, rows).unwrap();
            for n in 0..repeat {
                let x: Vec<_> = (0..cols)
                    .map(|c| ((c * 7 + n) % 19) as f32 / 16. - 0.5)
                    .collect();
                let input: Vec<_> = x.iter().flat_map(|x| x.to_le_bytes()).collect();
                let mut out = vec![0; 4 * rows];
                assert!(gpu.compute_gemv(job, &input, &mut out));
                for (bytes, row) in out.chunks_exact(4).zip(floats.chunks_exact(cols)) {
                    let expected: f32 = x.iter().zip(row).map(|(x, w)| x * w).sum();
                    assert_eq!(f32::from_le_bytes(bytes.try_into().unwrap()), expected);
                    checked += 1;
                }
            }
            if op == 2 && repeat == 64 {
                state.stall.store(true, Ordering::Release);
                let mut out = vec![91u8; 4 * rows];
                assert!(!gpu.compute_gemv(job, &vec![0; 4 * cols], &mut out));
                assert_eq!(out, vec![91u8; 4 * rows]);
                assert_eq!(gpu.compute_caps(), 0);
                assert!(state.lost.load(Ordering::Acquire));
            }
            assert!(gpu.destroy_3d_resource(handle));
        }
        assert_eq!(state.submitted.load(Ordering::Relaxed), 80);
        assert_eq!(checked, 8948);
        println!("gfx1100 Remu executed 80 AQL dispatches, checked {} grid and {checked} projection values", count + 111);
    });
}

#[test]
fn gfx11_page_walk_boundaries_permissions_and_isolation() {
    let code = Region {
        va: 0x7f_ffff_f000,
        dma: 0x11_1234_5000,
        len: 8192,
        usage: Usage::Program,
    };
    let data = Region {
        va: 0x4000,
        dma: 0x9000,
        len: 8192,
        usage: Usage::Weights,
    };
    let t = Tables::build(0x20_0000, 0x20_000, &[code, data]).unwrap();
    // Cross a 512 GiB boundary and verify each level independently.
    assert_eq!(t.root(), 0x20_0007);
    for offset in [0, 4096] {
        let va = code.va + offset;
        let mut table = 0;
        for shift in [39, 30, 21] {
            let item = t.image()[table + ((va >> shift) & 511) as usize];
            assert_eq!(item & 4095, 7);
            table = ((item - 7 - 0x20_0000) / 8) as usize;
        }
        let pte = t.image()[table + ((va >> 12) & 511) as usize];
        assert_eq!(pte, (code.dma + offset) | 0x37); // RX, never writable
        assert_eq!(t.pte(va), Some(pte));
    }
    assert_eq!(t.pte(data.va), Some(data.dma | 0x27)); // read-only NX
    assert_eq!(t.pte(0), None);
    assert_eq!(t.pte(data.va + data.len as u64), None);
    assert_eq!(t.pte(code.va + (1 << 48)), None);
    for bad in [
        Region {
            dma: code.dma + 4096,
            ..data
        },
        Region {
            va: code.va + 4096,
            ..data
        },
        Region {
            dma: 0x20_4000,
            ..data
        },
        Region { dma: 0, ..data },
        Region { len: 2048, ..data },
        Region {
            va: u64::MAX - 4095,
            ..data
        },
    ] {
        assert!(Tables::build(0x20_0000, 0x20_000, &[code, bad]).is_none());
    }
    assert!(Tables::build(0x20_0000, 16384, &[code]).is_none());
}

// A single die, three graphics-related blocks, no VCN. The hardware
// loader must validate directory, per-table and whole-binary checksums.
fn ip_table(versions: [(u8, u8, u8); 3], wide: bool, change: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut blob = vec![0u8; 400];
    let put = |d: &mut [u8], i: usize, n: u16| d[i..i + 2].copy_from_slice(&n.to_le_bytes());
    blob[..4].copy_from_slice(&0x28211407u32.to_le_bytes());
    put(&mut blob, 4, 1);
    put(&mut blob, 10, 400);
    blob[64..68].copy_from_slice(&0x53445049u32.to_le_bytes());
    put(&mut blob, 68, if wide { 4 } else { 2 });
    put(&mut blob, 70, 192);
    put(&mut blob, 76, 1);
    put(&mut blob, 80, 144);
    blob[142] = wide as u8;
    put(&mut blob, 146, 3);
    let mut offset = 148;
    for ((id, bases), ip) in [
        (11, [0x1260u32, 0xa000]),
        (255, [0x16000, 0xdc0000]),
        (34, [0x13200, 0x1a000]),
    ]
    .into_iter()
    .zip(versions)
    {
        blob[offset..offset + 8].copy_from_slice(&[id, 0, 0, 2, ip.0, ip.1, ip.2, 0]);
        offset += 8;
        for base in bases {
            blob[offset..offset + 4]
                .copy_from_slice(&(base | if wide { 0xc0000000 } else { 0 }).to_le_bytes());
            offset += if wide { 8 } else { 4 };
        }
    }
    blob[264..268].copy_from_slice(&0x56524148u32.to_le_bytes());
    put(&mut blob, 268, 1);
    change(&mut blob);
    let sum = |data: &[u8]| data.iter().fold(0u16, |a, &v| a.wrapping_add(v as u16));
    for (pos, offset, len) in [(12, 64, 192), (28, 264, 136)] {
        let crc = sum(&blob[offset..offset + len]);
        put(&mut blob, pos, offset as u16);
        put(&mut blob, pos + 2, crc);
        put(&mut blob, pos + 4, len as u16);
    }
    let crc = sum(&blob[10..]);
    put(&mut blob, 8, crc);
    blob
}

#[test]
fn gc_discovery_independent_of_video_checks_versions_bounds_and_harvest() {
    let adapter = EmulatedQueue::new(&Arc::new(State::default())).b.adapter;
    let ip = [(11, 0, 0), (13, 0, 0), (3, 0, 0)];
    for wide in [true, false] {
        let mut table = ip_table(ip, wide, |_| {});
        let chip = Inventory::parse(adapter, &table).unwrap();
        assert_eq!(chip.graphics().gc_base_dw, [0x1260, 0xa000]);
        for n in 0..table.len() {
            assert!(Inventory::parse(adapter, &table[..n]).is_none());
        }
        table[180] ^= 1;
        assert!(Inventory::parse(adapter, &table).is_none());
        for (off, value) in [
            (76, 2),
            (80, 250),
            (146, 4),
            (150, 1),
            (151, 255),
            (152, 12),
            (396, 11),
            (396, 255),
            (396, 34),
        ] {
            let bad = ip_table(ip, wide, |d| d[off] = value);
            assert!(Inventory::parse(adapter, &bad).is_none(), "{off}");
        }
        let no_encoder = ip_table(ip, wide, |d| d[396] = 12);
        assert!(Inventory::parse(adapter, &no_encoder).is_some());
        let subrevision = ip_table(ip, wide, |d| d[155] = 1);
        assert_eq!(Inventory::parse(adapter, &subrevision).is_some(), wide);
    }
}

#[test]
fn gfx11_inactive_mqd_uses_the_checked_vm_and_packet_count() {
    let mut b = EmulatedQueue::new(&Arc::new(State::default())).b;
    b.workspace_va = 0x5_0000_0000;
    let work = Region {
        va: b.workspace_va,
        dma: 0x1_0000_0000,
        len: WORKSPACE_SIZE,
        usage: Usage::Coherent,
    };
    let queue = Region {
        va: 0x7_0000_0000,
        dma: 0x2_0000_0000,
        len: 3 * 4096,
        usage: Usage::Coherent,
    };
    let t = Tables::build(0x4000_0000, 0x2_0000, &[work, queue]).unwrap();
    assert_eq!(t.pte(work.va), Some(work.dma | 0x0003_0000_0000_0067));
    let p = Placement {
        mqd_vm0: 0x3_0000_8000,
        ring: queue.va,
        read_index: queue.va + 4096,
        write_index: queue.va + 4104,
        eop: queue.va + 8192,
        doorbell_dword: 0x440,
        vmid: 9,
        atomics_ack: true,
    };
    for (id, gc) in [
        (0x744c, (11, 0, 0)),
        (0x747e, (11, 0, 3)),
        (0x150e, (11, 5, 0)),
        (0x1586, (11, 5, 1)),
        (0x15bf, (11, 0, 1)),
        (0x73bf, (10, 3, 0)),
        (0x7550, (12, 0, 1)),
    ] {
        let mut model = b;
        model.adapter.pci_id = id << 16 | 0x1002;
        model.gfx = gc;
        let table = ip_table([gc, (13, 0, 0), (3, 0, 0)], true, |_| {});
        let dev = Inventory::parse(model.adapter, &table).unwrap();
        assert!(dev.adapter() == model.adapter);
        assert!(dev.dedicated_bytes(0).is_none());
        assert!(dev.dedicated_bytes(u32::MAX).is_none());
        assert_eq!(
            dev.dedicated_bytes(16384),
            if matches!(id, 0x150e | 0x1586 | 0x15bf) {
                None
            } else {
                Some(16 << 30)
            }
        );
        assert_eq!(p.descriptor(model, &t, &dev).is_some(), gc.0 == 11);
        model.gfx.2 ^= 1;
        assert!(p.descriptor(model, &t, &dev).is_none());
        model.gfx = gc;
        model.adapter.location += 1;
        assert!(p.descriptor(model, &t, &dev).is_none());
    }
    let table = ip_table([b.gfx, (13, 0, 0), (3, 0, 0)], true, |_| {});
    let dev = Inventory::parse(b.adapter, &table).unwrap();
    let m = p.descriptor(b, &t, &dev).unwrap();
    let pair = |i: usize| m[i] as u64 | ((m[i + 1] as u64) << 32);
    assert_eq!(m[130], 0);
    assert_eq!(m[131], 9);
    assert_eq!(pair(128), p.mqd_vm0);
    assert_eq!(pair(136) << 8, p.ring);
    assert_eq!(pair(139), p.read_index);
    assert_eq!(pair(141), p.write_index);
    assert_eq!(m[143], 0x1102);
    assert_eq!(m[145], 0x1808_4509);
    assert_eq!(pair(165) << 8, p.eop);
    assert_eq!(m[167], 9);
    assert_eq!(m[181], 1);
    for bad in [
        Placement { vmid: 0, ..p },
        Placement {
            read_index: p.write_index,
            ..p
        },
        Placement { ring: p.eop, ..p },
        Placement {
            eop: p.eop + 4096,
            ..p
        },
        Placement {
            doorbell_dword: 1 << 26,
            ..p
        },
    ] {
        assert!(bad.descriptor(b, &t, &dev).is_none());
    }
    let readonly = Tables::build(
        0x4000_0000,
        0x2_0000,
        &[
            work,
            Region {
                usage: Usage::Weights,
                ..queue
            },
        ],
    )
    .unwrap();
    assert!(p.descriptor(b, &readonly, &dev).is_none());
    b.gfx = (10, 3, 6);
    assert!(p.descriptor(b, &t, &dev).is_none());
}

#[test]
#[ignore = "reads user-provided decompressed GFX11 CP firmware files offline"]
fn gfx11_firmware_file_integrity() {
    let base = std::env::var_os("ANYOS_AMD_FIRMWARE").expect("path to the firmware directory");
    for name in ["mec", "me", "pfp"] {
        let path = std::path::Path::new(&base).join(format!("gc_11_0_0_{name}.bin"));
        let mut blob = std::fs::read(path).unwrap();
        let image = Rs64::parse(&blob).unwrap();
        assert_eq!(
            image.instructions.len() + image.data.len() + 256,
            blob.len()
        );
        println!(
            "{name} v{} feature={} entry={:#x} code={} data={}",
            image.version,
            image.feature,
            image.entry,
            image.instructions.len(),
            image.data.len()
        );
        assert!(Rs64::parse(&blob[..blob.len() - 1]).is_none());
        for pos in [8, 12, 32, 48, 256, blob.len() - 1] {
            blob[pos] ^= 1;
            assert!(Rs64::parse(&blob).is_none());
            blob[pos] ^= 1;
        }
    }
}

#[test]
fn offscreen_fill_checks_bounds_and_requires_readback() {
    use super::fill::Fill;
    for (pitch, height, rect) in [
        (15, 2, [0, 0, 1, 1]),
        (16, 2, [0, 0, 5, 1]),
        (16, 2, [0, 0, 1, 3]),
        (16, 2, [u32::MAX, 0, 2, 1]),
        (16, 2, [2, 0, 2, 1]),
        (16, 2, [0, 1, 1, 0]),
        (16, u32::MAX, [0, 0, 1, 1]),
        (16384, 1025, [0, 0, 1, 1]),
    ] {
        assert!(Fill::new(pitch, height, rect).is_none());
    }
    let full = Fill::new(12, 3, [0, 0, 3, 3]).unwrap();
    assert!(!full.render(1, |_, _| false, |_, _| panic!("no readback")));
    assert!(full.render(
        0xff00ff00,
        |job, data| {
            assert_eq!(
                job.words(),
                &[libgpu_abi::grid::MAGIC, 256, 2, 0, 0xff00ff00]
            );
            assert_eq!(job.groups(), 1);
            assert_eq!(data.len(), 1024);
            data.fill(42);
            true
        },
        |offset, data| offset == 0 && data == [42; 36]
    ));
}

#[cfg(remu)]
#[test]
fn gfx1100_fill_preserves_padding_and_neighbor_pixels() {
    display(|gpu| {
        let state = Arc::new(State::default());
        assert!(amd::attach_compute(gpu, EmulatedQueue::new(&state)));
        let fill = super::fill::Fill::new(80, 23, [1, 2, 18, 19]).unwrap();
        let mut pixels = [0xaa; 80 * 23];
        for color in [0x80010203, 0xffbb33ee] {
            assert!(fill.render(
                color,
                |job, data| gpu.compute_grid(job, data),
                |start, row| {
                    pixels[start..start + row.len()].copy_from_slice(row);
                    true
                }
            ));
            for (i, pixel) in pixels.chunks_exact(4).enumerate() {
                let inside = (1..18).contains(&(i % 20)) && (2..19).contains(&(i / 20));
                assert_eq!(
                    pixel,
                    if inside {
                        color.to_le_bytes()
                    } else {
                        [0xaa; 4]
                    }
                );
            }
        }
    });
}

#[test]
fn glass_rejects_bad_extents_and_quarantines_stalled_queue() {
    let state = Arc::new(State::default());
    let mut bad = EmulatedQueue::new(&state);
    bad.b.gfx = (11, 0, 1);
    assert!(amd::compute::glass::engine(bad.b.adapter, bad).is_none());
    assert_eq!(state.program.load(Ordering::Relaxed), 0);
    for (id, gfx) in [
        (0x73bf, (10, 3, 0)),
        (0x13c0, (10, 3, 6)),
        (0x744c, (11, 0, 0)),
        (0x747e, (11, 0, 3)),
        (0x15bf, (11, 0, 1)),
        (0x150e, (11, 5, 0)),
        (0x1586, (11, 5, 1)),
    ] {
        let state = Arc::new(State::default());
        let mut lease = EmulatedQueue::new(&state);
        lease.b.adapter.pci_id = id << 16 | 0x1002;
        lease.b.gfx = gfx;
        let mut glass = amd::compute::glass::engine(lease.b.adapter, lease).unwrap();
        state.stall.store(true, Ordering::Release);
        let mut dst = [3; 16];
        assert!(!glass.render(4, 4, &[1; 15], &mut dst, &[0; 12]));
        assert!(!glass.render(u32::MAX, 4, &[1; 16], &mut dst, &[0; 12]));
        assert!(!state.lost.load(Ordering::Acquire));
        assert!(!glass.render(4, 4, &[1; 16], &mut dst, &[0; 12]));
        assert!(state.lost.load(Ordering::Acquire));
        assert_eq!(dst, [3; 16]);
    }
}

#[test]
#[cfg(remu)]
fn gfx1100_glass_renders_the_compositor_probe() {
    let state = Arc::new(State::default());
    let lease = EmulatedQueue::new(&state);
    let mut glass = amd::compute::glass::engine(lease.b.adapter, lease).unwrap();
    let mut source = [0xff202020; 1024];
    source[512..].fill(0xffdddddd);
    let mut dst = [0xff202020; 1024];
    let params = [32., 32., 12., 0., 16., 16., 1., 0., 0.6, 0., 0., 0.].map(f32::to_bits);
    assert!(glass.render(32, 32, &source, &mut dst, &params));
    let center = dst[16 * 32 + 16] & 255;
    let upper = dst[16] & 255;
    let lower = dst[31 * 32 + 16] & 255;
    println!("Glassy probe {center} {upper} {lower}");
    for (sample, reference) in [(center, 132), (upper, 83), (lower, 203)] {
        assert!(sample.abs_diff(reference) <= 1);
    }
    assert_eq!(state.submitted.load(Ordering::Acquire), 1);
}

#[test]
#[cfg(remu)]
fn glass_and_compute_queues_can_coexist() {
    display(|gpu| {
        let state = Arc::new(State::default());
        assert!(amd::attach_glass(gpu, EmulatedQueue::new(&state)));
        assert_eq!(gpu.compute_caps(), libgpu_abi::GPU_COMPUTE_GLASS);
        let duplicate = Arc::new(State::default());
        assert!(!amd::attach_glass(gpu, EmulatedQueue::new(&duplicate)));
        assert_eq!(duplicate.submitted.load(Ordering::Acquire), 0);
        assert!(amd::attach_compute(
            gpu,
            EmulatedQueue::new(&Arc::new(State::default()))
        ));
        assert_eq!(
            gpu.compute_caps(),
            libgpu_abi::GPU_COMPUTE_GLASS | 3 | libgpu_abi::GPU_COMPUTE_GRID
        );
        let info = gpu.compute_info();
        // Non-multiple of a wave and one partial tile. The flat centre
        // straddles a packet boundary and must retain the scene color.
        let mut words = [
            1,
            info.pci_id,
            info.location,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        let params = [513., 370., 12., 0., 16., 16., 1., 0., 0.6, 0., 0., 0.].map(f32::to_bits);
        words[4..].copy_from_slice(&params);
        let job = libgpu_abi::glass::Job::parse(&words, 513 * 370).unwrap();
        let mut scene = vec![0xff699ca0; 513 * 370];
        scene[131056..].fill(0xff597773);
        let mut frost = scene.clone();
        assert!(gpu.render_glass(&job, &scene, &mut frost));
        assert_eq!(state.submitted.load(Ordering::Acquire), 3);
        assert!(frost.iter().all(|v| v >> 24 == 255));
        assert_eq!(&frost[131054..131058], &scene[131054..131058]);
        assert_ne!(frost[0], scene[0]);
        assert_eq!(frost[128 * 513 + 256], scene[128 * 513 + 256]);
    });
}

#[path = "../../kernel/src/crypto/sha256.rs"]
#[allow(dead_code)]
mod digest;

#[test]
fn gfx1036_mec_rejects_bad_layout_and_unrecognized_payload() {
    use amd::compute::gfx1036::{mec, Error, MEC_BYTES};
    let mut image = vec![0u8; MEC_BYTES];
    let reject = |bytes: &[u8]| mec(bytes, digest::sha256_hex).err().unwrap();
    assert_eq!(reject(&[]), Error::Header);
    for (i, n) in [
        MEC_BYTES,
        44,
        1,
        0x3000a,
        26,
        MEC_BYTES - 256,
        256,
        0,
        38,
        0x1052c,
        224,
    ]
    .into_iter()
    .enumerate()
    {
        image[4 * i..4 * i + 4].copy_from_slice(&(n as u32).to_le_bytes());
    }
    assert_eq!(reject(&image), Error::Version);
    image[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(reject(&image), Error::JumpTable);
    image[36..40].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(reject(&image), Error::JumpTable);
}

#[test]
#[ignore = "reads a local uncompressed AMD GFX1036 MEC file"]
fn gfx1036_mec_file_integrity() {
    let path = std::env::var_os("ANYOS_AMD_MEC").expect("path to the firmware file");
    let bytes = std::fs::read(path).unwrap();
    let m = amd::compute::gfx1036::mec(&bytes, digest::sha256_hex).unwrap();
    assert_eq!((m.version, m.feature), (26, 38));
    assert_eq!(m.instructions.len(), 0x1052c * 4);
    assert_eq!(m.jump_table.len(), 224 * 4);
    let mut staged = vec![0xff; m.staging_bytes()];
    assert!(m.stage(&mut staged[1..]).is_err());
    m.stage(&mut staged).unwrap();
    assert_eq!(&staged[..m.instructions.len()], m.instructions);
    assert!(staged[m.instructions.len()..].iter().all(|&b| b == 0));
    assert_eq!(m.instructions.len() + m.jump_table.len(), bytes.len() - 256);
}

#[path = "amd_gfx1036.rs"]
mod granite;

#[test]
fn radeon_families_require_matching_discovery_and_completed_probe() {
    for (id, name, gc, expected) in [
        (
            0x731f,
            "Navi 10",
            (10, 1, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1010").as_slice(),
        ),
        (
            0x7360,
            "Navi 12",
            (10, 1, 2),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1010").as_slice(),
        ),
        (
            0x7340,
            "Navi 14",
            (10, 1, 1),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1010").as_slice(),
        ),
        (
            0x1114,
            "Krackan",
            (11, 5, 2),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1150").as_slice(),
        ),
        (
            0x7590,
            "Navi 44",
            (12, 0, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1200").as_slice(),
        ),
        (
            0x7550,
            "Navi 48",
            (12, 0, 1),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1200").as_slice(),
        ),
        (
            0x73af,
            "Navi 21",
            (10, 3, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1036").as_slice(),
        ),
        (
            0x744c,
            "Navi 31",
            (11, 0, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1100").as_slice(),
        ),
        (
            0x747e,
            "Navi 32",
            (11, 0, 3),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1101").as_slice(),
        ),
        (
            0x7480,
            "Navi 33",
            (11, 0, 2),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1100").as_slice(),
        ),
        (
            0x150e,
            "Strix Point",
            (11, 5, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1150").as_slice(),
        ),
        (
            0x1586,
            "Strix Halo",
            (11, 5, 1),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1150").as_slice(),
        ),
    ] {
        BOOT_FB.set(Some(&SCREEN));
        ACTIVE.with_borrow_mut(|g| *g = None);
        assert!(amd::init_and_register(&PciDevice {
            device_id: id,
            ..CARD
        }));
        ACTIVE.with_borrow_mut(|g| {
            let gpu = g.as_mut().unwrap().as_mut();
            assert!(gpu.name().contains(name));
            let state = Arc::new(State::default());
            state.stall.store(true, Ordering::Release);
            let make = || {
                let mut lease = EmulatedQueue::new(&state);
                lease.b.adapter.pci_id = (id as u32) << 16 | 0x1002;
                lease.b.gfx = gc;
                lease
            };
            let mut bad = make();
            bad.b.gfx.2 ^= 1;
            assert!(!amd::attach_compute(gpu, bad));
            assert_eq!(state.program.load(Ordering::Acquire), 0);
            let good = make();
            let shader = amd::compute::glass::engine(good.b.adapter, good).unwrap();
            assert_eq!(state.size.load(Ordering::Acquire), expected.len());
            // The live engine retains our fixture's uploaded allocation.
            let ptr = state.program.load(Ordering::Acquire) as *const u8;
            assert_eq!(
                unsafe { std::slice::from_raw_parts(ptr, expected.len()) },
                expected
            );
            drop(shader);
            assert!(!amd::attach_compute(gpu, make()));
            assert!(state.lost.load(Ordering::Acquire));
            assert_eq!(gpu.compute_caps(), 0);
            assert!(!gpu.has_accel());
        });
    }
}

#[test]
fn gfx11_builds_private_inactive_queue_with_device_shader() {
    use amd::compute::{
        gfx11::prepare_glass,
        glass_queue::{Resources, BYTES, MQD_OFFSET},
    };
    let page = 4096;
    let pages = Pages::new(BYTES);
    let arena = unsafe { std::slice::from_raw_parts_mut(pages.0 as *mut u8, BYTES) };
    for (id, gc, program) in [
        (
            0x744c,
            (11, 0, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1100").as_slice(),
        ),
        (
            0x747e,
            (11, 0, 3),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1101").as_slice(),
        ),
        (
            0x150e,
            (11, 5, 0),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1150").as_slice(),
        ),
        (
            0x1586,
            (11, 5, 1),
            include_bytes!("../../drivers/gpu/amd/glass.gfx1150").as_slice(),
        ),
    ] {
        let adapter = native::Adapter {
            pci_id: id << 16 | 0x1002,
            location: 0x20,
        };
        let table = ip_table([gc, (13, 0, 0), (3, 0, 0)], true, |_| {});
        let chip = Inventory::parse(adapter, &table).unwrap();
        let r = Resources {
            adapter,
            cpu: pages.0,
            dma: 0x6000_0000,
            bytes: BYTES,
            mqd_vm0: 0x8000_0000,
            bell_cpu: 0x7000,
            bell_dword: 128,
        };
        arena.fill(0xcc);
        let mut wrong = r;
        wrong.adapter.location ^= 1;
        assert!(prepare_glass(arena, chip, wrong, 8).is_err());
        assert!(prepare_glass(arena, chip, r, 7).is_err());
        assert!(prepare_glass(
            arena,
            chip,
            Resources {
                bell_cpu: pages.0 + page,
                ..r
            },
            8
        )
        .is_err());
        assert!(prepare_glass(
            arena,
            chip,
            Resources {
                cpu: pages.0 + page,
                ..r
            },
            8
        )
        .is_err());
        assert!(arena.iter().all(|&b| b == 0xcc));
        let (b, root) = prepare_glass(arena, chip, r, 9).unwrap();
        assert_eq!(b.gfx, gc);
        assert_eq!(root, (r.dma + (MQD_OFFSET + page) as u64) | 7);
        assert!(arena[..page]
            .chunks_exact(64)
            .all(|s| s[0] == 1 && s[1..].iter().all(|&v| v == 0)));
        let start = 4 * page + WORKSPACE_SIZE;
        assert!(arena[page..start].iter().all(|&v| v == 0));
        assert_eq!(&arena[start..start + program.len()], program);
        assert!(arena[start + program.len()..MQD_OFFSET]
            .iter()
            .all(|&v| v == 0));
        let word = |n: usize| {
            u32::from_le_bytes(
                arena[MQD_OFFSET + n * 4..MQD_OFFSET + n * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        };
        assert_eq!(word(0), 0xc0310800);
        assert_eq!(word(128), r.mqd_vm0 as u32);
        assert_eq!(word(130), 0);
        assert_eq!(word(131), 9);
        assert_eq!(word(139), 4160);
        assert_eq!(word(141), 4096);
        assert_eq!(word(143) >> 30, 0);
        assert!(arena[MQD_OFFSET + page..].iter().any(|&v| v != 0));
    }
}

#[test]
fn gfx11_mes_matches_scheduler_abi_and_versioned_counter_address() {
    use amd::compute::{
        gfx11::mes::{Context, Queue},
        glass_queue::{Resources, BYTES, MQD_OFFSET},
    };
    let adapter = native::Adapter {
        pci_id: 0x15861002,
        location: 0x80,
    };
    let ip = ip_table([(11, 5, 1), (14, 0, 0), (3, 3, 0)], true, |_| {});
    let device = Inventory::parse(adapter, &ip).unwrap();
    let pages = Pages::new(BYTES);
    let arena = unsafe { std::slice::from_raw_parts_mut(pages.0 as *mut u8, BYTES) };
    let r = Resources {
        adapter,
        cpu: pages.0,
        dma: 0x2_6000_0000,
        bytes: BYTES,
        mqd_vm0: 0x3_8000_0000,
        bell_cpu: 0x7000,
        bell_dword: 128,
    };
    let context = Context {
        adapter,
        scheduler_version: 0x21002048,
        pasid: 23,
        process_vm0: 0x4_0000_0000,
        gang_vm0: 0x4_0000_1000,
        counters_vm0: Some(0x4_0000_2000),
        status_vm0: 0x4_0000_3000,
        vm_control: 0x5b,
    };
    arena.fill(0xcc);
    for bad in [
        Context {
            scheduler_version: 0,
            ..context
        },
        Context {
            scheduler_version: 0x1000,
            ..context
        },
        Context {
            scheduler_version: 0x3000,
            ..context
        },
        Context {
            pasid: 0,
            ..context
        },
        Context {
            process_vm0: r.mqd_vm0,
            ..context
        },
        Context {
            status_vm0: context.gang_vm0,
            ..context
        },
        Context {
            counters_vm0: None,
            ..context
        },
        Context {
            counters_vm0: Some(0),
            ..context
        },
        Context {
            gang_vm0: context.gang_vm0 + 4,
            ..context
        },
        Context {
            adapter: native::Adapter {
                location: 0x81,
                ..adapter
            },
            ..context
        },
    ] {
        assert!(Queue::prepare(arena, device, r, 8, bad).is_err());
    }
    assert!(arena.iter().all(|&b| b == 0xcc));
    for ctx in [
        context,
        Context {
            scheduler_version: 0x1000,
            counters_vm0: None,
            ..context
        },
    ] {
        let queue = Queue::prepare(arena, device, r, 8, ctx).unwrap();
        assert!(queue.add(0).is_none());
        let add = queue.add(127).unwrap();
        let remove = queue.remove(128).unwrap();
        for (frame, seq, offset) in [(&add, 127, 37), (&remove, 128, 5)] {
            assert!(frame.complete(1, seq));
            assert!(!frame.complete(0, seq));
            assert!(!frame.complete(1, seq - 1));
            assert_eq!(&frame.words[offset..offset + 4], &[0x3000, 4, 1, 0]);
            assert_eq!(
                &frame.words[64..70],
                &[0x400b1, 0, 0x3040, 4, seq as u32, 0]
            );
            assert!(frame.words[70..].iter().all(|&v| v == 0));
        }
        let w = &add.words;
        assert_eq!(&w[..2], &[0x40021, 23]);
        assert_eq!(
            u64::from(w[2]) | (u64::from(w[3]) << 32),
            (r.dma + MQD_OFFSET as u64 + 4096) | 7
        );
        assert_eq!(&w[8..19], &[100000, 0, 0, 4, 10000, 0, 4096, 4, 1, 1, 128]);
        assert_eq!(&w[19..21], &[0x80000000, 3]);
        assert_eq!(
            &w[21..23],
            if ctx.counters_vm0.is_some() {
                &[8192, 4]
            } else {
                &[4096, 1]
            }
        );
        assert_eq!(w[27], 1);
        assert_eq!(w[29], 1024);
        assert_eq!(&w[35..37], &[0x5b, 0xa00]);
        assert!(w[41..64].iter().all(|&x| x == 0));
        assert_eq!(&remove.words[..5], &[0x40031, 128, 4096, 4, 0]);
    }
}

#[test]
#[ignore = "reads local uncompressed GC11 scheduler and compute firmware"]
fn gfx11_queue_firmware_matches_each_gc_and_pipe() {
    use amd::compute::gfx11::firmware::select;
    let base = std::env::var_os("ANYOS_AMD_FIRMWARE").unwrap();
    let mut verified = 0;
    for (pci, version) in [
        (0x744c, (11, 0, 0)),
        (0x15bf, (11, 0, 1)),
        (0x7480, (11, 0, 2)),
        (0x747e, (11, 0, 3)),
        (0x15c8, (11, 0, 4)),
        (0x150e, (11, 5, 0)),
        (0x1586, (11, 5, 1)),
        (0x1114, (11, 5, 2)),
    ] {
        let adapter = native::Adapter {
            pci_id: pci << 16 | 0x1002,
            location: 0x80,
        };
        let chip = Inventory::parse(
            adapter,
            &ip_table([version, (13, 0, 0), (3, 0, 0)], true, |_| {}),
        )
        .unwrap();
        let set = select(chip).unwrap();
        for (index, file) in set.files.iter().enumerate() {
            let name = format!(
                "gc_11_{}_{}_{}.bin",
                version.1,
                version.2,
                ["mec", "mes_2", "mes1"][index]
            );
            assert!(file.path.ends_with(&name));
            let mut blob = std::fs::read(std::path::Path::new(&base).join(name)).unwrap();
            let parts = set
                .parse(index, &blob, digest::sha256_hex)
                .expect(file.path);
            assert_eq!(
                parts.instructions.len() + parts.extra.len() + 256,
                blob.len()
            );
            if index > 0 {
                assert_eq!(parts.extra.len(), 0x20000);
            }
            if index == 0 && (version.1 == 5 || matches!(version.2, 1 | 4)) {
                assert_eq!(parts.extra.len(), 224 * 4);
            }
            assert!(set
                .parse((index + 1) % 3, &blob, digest::sha256_hex)
                .is_none());
            assert!(set.parse(index, &blob[1..], digest::sha256_hex).is_none());
            blob[256] ^= 1;
            assert!(set.parse(index, &blob, digest::sha256_hex).is_none());
            verified += 1;
        }
    }
    assert_eq!(verified, 24);
}

#[test]
#[ignore = "reads local uncompressed GC10.3 MEC files"]
fn gfx103_queue_uses_pinned_mec_and_v10_mqd() {
    use amd::compute::{
        gfx1036::{queue::prepare_glass, release},
        glass_queue::{Resources, BYTES, MQD_OFFSET},
    };
    let base = std::env::var_os("ANYOS_AMD_FIRMWARE").unwrap();
    let pages = Pages::new(BYTES);
    let arena = unsafe { std::slice::from_raw_parts_mut(pages.0 as *mut u8, BYTES) };
    let mut previous = Vec::new();
    for (pci, rev, name) in [
        (0x73bf, 0, "sienna_cichlid"),
        (0x73df, 2, "navy_flounder"),
        (0x73ff, 4, "dimgrey_cavefish"),
        (0x743f, 5, "beige_goby"),
        (0x1681, 3, "yellow_carp"),
        (0x164e, 6, "gc_10_3_6"),
    ] {
        let adapter = native::Adapter {
            pci_id: pci << 16 | 0x1002,
            location: 0x80,
        };
        let version = (10, 3, rev);
        let chip = Inventory::parse(
            adapter,
            &ip_table([version, (11, 0, 7), (2, 1, 0)], false, |_| {}),
        )
        .unwrap();
        let file = release(chip).unwrap();
        let stem = format!("{name}_mec.bin");
        assert!(file.path.ends_with(&stem));
        let blob = std::fs::read(std::path::Path::new(&base).join(stem)).unwrap();
        let firmware = file.parse(&blob, digest::sha256_hex).unwrap();
        assert_eq!(firmware.jump_table.len(), 224 * 4);
        assert!(file.parse(&previous, digest::sha256_hex).is_err());
        previous = blob;
        let r = Resources {
            adapter,
            cpu: pages.0,
            dma: 0x2_6000_0000,
            bytes: BYTES,
            mqd_vm0: 0x3_8000_0000,
            bell_cpu: 0x7000,
            bell_dword: 128,
        };
        let (binding, root) = prepare_glass(arena, chip, r).unwrap();
        assert_eq!(binding.gfx, version);
        assert_eq!(root, (r.dma + MQD_OFFSET as u64 + 4096) | 7);
        let word = |n: usize| {
            u32::from_le_bytes(
                arena[MQD_OFFSET + n * 4..MQD_OFFSET + n * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        };
        assert_eq!(word(44), 0);
        assert_eq!(word(130), 0);
        assert_eq!(word(131), 8);
        assert_eq!(word(132), 0x5301);
        assert_eq!(word(143) >> 30, 0);
        let start = 4 * 4096 + WORKSPACE_SIZE;
        let code = include_bytes!("../../drivers/gpu/amd/glass.gfx1036");
        assert_eq!(&arena[start..start + code.len()], code);
        assert!(r.binding().is_err()); // never admitted to Granite Ridge MMIO
    }
}

#[test]
fn gfx11_mes_publish_wrap_retire_and_quarantine() {
    use amd::compute::{
        gfx11::mes::{
            scheduler::{Mapping, Owner},
            Context, Queue,
        },
        glass_queue::{Error, Resources, BYTES},
    };
    use std::ptr::read_volatile;
    #[derive(Copy, Clone, PartialEq, Debug)]
    enum Case {
        Ok,
        Lease,
        QuarantinedLease,
        HungLease,
        NoAck,
        NoFence,
        Stale,
        Fault,
        HungRemove,
        Busy,
        Drop,
        Alias,
        WrongDevice,
        DirtyRing,
        Overflow,
    }
    struct Model {
        map: Mapping,
        case: Case,
        last: AtomicU64,
        now: AtomicU64,
        submits: Arc<AtomicU64>,
        quarantine: Arc<AtomicBool>,
    }
    // SAFETY: all addresses below point inside local Pages retained by this
    // test, simulated synchronously with no physical MMIO or asynchronous DMA.
    unsafe impl Owner for Model {
        fn mapping(&self) -> Mapping {
            self.map
        }
        fn micros(&self) -> u64 {
            self.now.fetch_add(100000, Ordering::SeqCst)
        }
        fn dispatch_idle(&self) -> bool {
            self.case != Case::Busy
        }
        fn quarantine(&self) {
            assert!(!self.quarantine.swap(true, Ordering::SeqCst))
        }
        fn faulted(&self) -> bool {
            let m = self.map;
            unsafe {
                let bell = read_volatile(m.doorbell as *const u64);
                if bell == self.last.load(Ordering::SeqCst) {
                    return false;
                }
                assert_eq!(bell, self.last.load(Ordering::SeqCst) + 128);
                assert_eq!(bell, read_volatile(m.write as *const u64));
                let at = |i: usize| {
                    read_volatile(
                        (m.ring as *const u32)
                            .add((self.last.load(Ordering::SeqCst) as usize + i) & 1023),
                    )
                };
                let adding = self.submits.load(Ordering::SeqCst) == 0;
                let seq = if adding { 1001 } else { 1002 };
                assert_eq!(at(0), if adding { 0x40021 } else { 0x40031 });
                assert_eq!(at(64), 0x400b1);
                assert_eq!(at(68), seq);
                assert_eq!(at(66), m.status_vm0 as u32 + 64);
                let ack = m.status as *mut u64;
                let completed = (m.status + 64) as *mut u64;
                assert_eq!(read_volatile(ack), 0);
                assert_eq!(read_volatile(completed), 0);
                self.submits.fetch_add(1, Ordering::SeqCst);
                self.last.store(bell, Ordering::SeqCst);
                if self.case == Case::Fault {
                    return true;
                }
                if matches!(self.case, Case::HungRemove | Case::HungLease) && !adding {
                    return false;
                }
                write_volatile(m.read as *mut u32, bell as u32);
                if self.case != Case::NoAck {
                    write_volatile(ack, 1)
                }
                if self.case != Case::NoFence {
                    write_volatile(
                        completed,
                        u64::from(seq) - u64::from(self.case == Case::Stale),
                    )
                }
            }
            false
        }
    }

    for (pci, gc) in [
        (0x744c, (11, 0, 0)),
        (0x150e, (11, 5, 0)),
        (0x1586, (11, 5, 1)),
    ] {
        let adapter = native::Adapter {
            pci_id: pci << 16 | 0x1002,
            location: 0x80,
        };
        let ip = ip_table([gc, (14, 0, 0), (3, 3, 0)], true, |_| {});
        let device = Inventory::parse(adapter, &ip).unwrap();
        let pages = Pages::new(BYTES);
        let ctrl = Pages::new(4 * 4096);
        for case in [
            Case::Ok,
            Case::Lease,
            Case::QuarantinedLease,
            Case::HungLease,
            Case::NoAck,
            Case::NoFence,
            Case::Stale,
            Case::Fault,
            Case::HungRemove,
            Case::Busy,
            Case::Drop,
            Case::Alias,
            Case::WrongDevice,
            Case::DirtyRing,
            Case::Overflow,
        ] {
            let mut map = Mapping {
                adapter,
                version: 0x21002048,
                ring: ctrl.0,
                dwords: 1024,
                read: ctrl.0 + 4096,
                write: ctrl.0 + 4160,
                doorbell: ctrl.0 + 4224,
                doorbell_dword: 130,
                status: ctrl.0 + 8192,
                status_vm0: 0x4_0000_3000,
            };
            let r = Resources {
                adapter,
                cpu: pages.0,
                dma: 0x2_6000_0000,
                bytes: BYTES,
                mqd_vm0: 0x3_8000_0000,
                bell_cpu: ctrl.0 + 12288,
                bell_dword: 128,
            };
            let ctx = Context {
                adapter,
                scheduler_version: map.version,
                pasid: 23,
                process_vm0: 0x4_0000_0000,
                gang_vm0: 0x4_0000_1000,
                counters_vm0: Some(0x4_0000_2000),
                status_vm0: map.status_vm0,
                vm_control: 0x5b,
            };
            let q = Queue::prepare(
                unsafe { std::slice::from_raw_parts_mut(pages.0 as *mut u8, BYTES) },
                device,
                r,
                8,
                ctx,
            )
            .unwrap();
            let start = if case == Case::Overflow {
                u64::MAX - 63
            } else {
                u64::from(u32::MAX) - 63
            };
            unsafe {
                write_volatile(
                    map.read as *mut u32,
                    (start as u32) - u32::from(case == Case::DirtyRing),
                );
                write_volatile(map.write as *mut u64, start);
                write_volatile(map.doorbell as *mut u64, start);
                write_volatile(map.status as *mut u64, 1);
                write_volatile((map.status + 64) as *mut u64, 1001);
            }
            if case == Case::WrongDevice {
                map.adapter.location += 1
            }
            if case == Case::Alias {
                map.status = pages.0
            }
            let quarantined = Arc::new(AtomicBool::new(false));
            let submitted = Arc::new(AtomicU64::new(0));
            let model = Model {
                map,
                case,
                last: AtomicU64::new(start),
                now: AtomicU64::new(0),
                submits: submitted.clone(),
                quarantine: quarantined.clone(),
            };
            let outcome = unsafe { q.activate(model, 1001) }.and_then(|active| {
                assert_eq!(active.binding().unwrap().gfx, gc);
                if matches!(case, Case::Lease | Case::QuarantinedLease | Case::HungLease) {
                    let lease = active.into_lease()?;
                    assert!(lease.upload(&[1, 2, 3], Access::Program).is_none());
                    let source = [0x43; 4096];
                    let scene = lease.upload(&source, Access::ReadOnly).unwrap();
                    assert!(lease.upload(&source, Access::ReadOnly).is_none());
                    let offset = scene.va() - (1 << 32);
                    assert!(offset as usize + source.len() <= BYTES);
                    assert_eq!(
                        unsafe {
                            std::slice::from_raw_parts(
                                (pages.0 + offset as usize) as *const u8,
                                source.len(),
                            )
                        },
                        source
                    );
                    if case == Case::QuarantinedLease {
                        lease.quarantine();
                        lease.quarantine();
                        assert!(lease.faulted());
                    }
                    drop(lease);
                    assert_eq!(submitted.load(Ordering::SeqCst), 1);
                    drop(scene);
                    Ok(())
                } else if case == Case::Drop {
                    drop(active);
                    Ok(())
                } else {
                    active.retire()
                }
            });
            let expected = match case {
                Case::Ok | Case::Lease => (Ok(()), 2, false),
                Case::QuarantinedLease => (Ok(()), 1, true),
                Case::HungLease => (Ok(()), 2, true),
                Case::NoAck | Case::Stale => (Err(Error::Readback), 1, true),
                Case::NoFence => (Err(Error::Timeout), 1, true),
                Case::Busy | Case::Fault => (Err(Error::Fault), 1, true),
                Case::HungRemove => (Err(Error::Timeout), 2, true),
                Case::Drop => (Ok(()), 1, true),
                Case::WrongDevice => (Err(Error::Device), 0, false),
                Case::Alias | Case::Overflow => (Err(Error::Mapping), 0, false),
                Case::DirtyRing => (Err(Error::Readback), 0, true),
            };
            assert_eq!(
                (
                    outcome,
                    submitted.load(Ordering::SeqCst),
                    quarantined.load(Ordering::SeqCst)
                ),
                expected,
                "{case:?}"
            );
        }
    }
}
