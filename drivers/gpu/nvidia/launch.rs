//! NVCEC0 Compute B, QMD 05.00, NV C96F channel. All GPU addresses are
//! assigned by the driver. Programs are fixed at build time.
use libgpu_abi::Gemv;

pub(super) const PUSH: usize = 0;
pub(super) const QMD: usize = 256;
pub(super) const CB0: usize = 1024;
pub(super) const RELEASE: usize = 2048;
pub(super) const CODE: usize = 4096;
pub(super) const X: usize = CODE + 8192; // include one page of instruction prefetch padding
pub(super) const Y: usize = X + 131072 * 4;
pub const WORKSPACE_SIZE: usize = Y + 262144 * 4;

// Built by tests/graphics/nvidia_shader.py. sm_120, no spills, 18 registers.
pub(super) const PROGRAM: &[u8; 1408] = include_bytes!("gemv.sm120");

#[derive(Clone, Copy)]
pub struct LocalMemory {
    /// Topology-dependent backing for thread local memory. Must span all TPCs.
    pub base: u64,
    pub per_tpc: u32,
    pub tpcs: u32,
    /// Reserved 4 GiB local and shared windows in the channel VA space.
    pub local_window: u64,
    pub shared_window: u64,
}

/// All work except immutable weights uses the dedicated coherent workspace.
/// SEND_PCAS and a single non-extended GPFIFO entry restrict it to low 40 bits.
pub(crate) fn valid_range(va: u64, bytes: usize, bits: u32) -> bool {
    va != 0
        && va
            .checked_add(bytes as u64)
            .is_some_and(|end| end <= (1 << bits))
}

impl LocalMemory {
    pub(super) fn valid(&self) -> bool {
        // SM 12.0, up to 2 SM/TPC, 48 resident warps per SM. Reserve
        // 0x240 bytes per thread with a 32 KiB aligned per-TPC stride.
        self.base & 0x7fff == 0
            && self.per_tpc >= 2 * 48 * 32 * 0x240
            && self.per_tpc & 0x7fff == 0
            && (1..=256).contains(&self.tpcs)
            && valid_range(self.base, self.len(), 49)
            && self.local_window != self.shared_window
            && [self.local_window, self.shared_window]
                .into_iter()
                .all(|w| {
                    w as u32 == 0
                        && valid_range(w, 1 << 32, 49)
                        && (self.base >= w + (1 << 32) || self.base + self.len() as u64 <= w)
                })
    }

    fn len(&self) -> usize {
        self.per_tpc as usize * self.tpcs as usize
    }

    pub(crate) fn disjoint(&self, addr: u64, len: usize) -> bool {
        [
            (self.base, self.len()),
            (self.local_window, 1 << 32),
            (self.shared_window, 1 << 32),
        ]
        .into_iter()
        .all(|(base, size)| addr >= base + size as u64 || addr + len as u64 <= base)
    }
}

pub(super) struct Launch {
    pub push: [u32; 19],
    pub qmd: [u32; 96],
    pub cb: [u32; 256],
    pub entry: u64,
}

// Incrementing method packet on compute subchannel 1.
const fn method(offset: u32, length: u32) -> u32 {
    (1 << 29) | (length << 16) | (1 << 13) | (offset >> 2)
}

impl Launch {
    /// All ranges and job sizes must already have been validated by the queue.
    pub fn new(va: u64, local: LocalMemory, weights: u64, job: Gemv, seq: u32) -> Self {
        let mut launch = Self::grid(
            va,
            local,
            seq,
            (job.rows as u32).div_ceil(4),
            PROGRAM.len(),
            18,
        );
        let cb = &mut launch.cb;
        for (i, addr) in [weights, va + X as u64, va + Y as u64]
            .into_iter()
            .enumerate()
        {
            cb[224 + i * 2] = addr as u32;
            cb[225 + i * 2] = (addr >> 32) as u32;
        }
        cb[230] = job.cols as u32;
        cb[231] = job.rows as u32;
        cb[232] = job.op;
        launch
    }

    /// The two preassembled programs use 128 threads, no stack or spills,
    /// one parameter bank at offset 0x380 and a one-dimensional grid.
    pub(super) fn grid(
        va: u64,
        local: LocalMemory,
        seq: u32,
        blocks: u32,
        code_len: usize,
        registers: u32,
    ) -> Self {
        let q = va + QMD as u64;
        let cb_addr = va + CB0 as u64;
        let release = va + RELEASE as u64;
        let code = va + CODE as u64;
        let push = [
            method(0x0000, 1),
            0xcec0, // SET_OBJECT
            method(0x07b0, 2),
            (local.local_window >> 32) as u32,
            0,
            method(0x02a0, 2),
            (local.shared_window >> 32) as u32,
            0,
            method(0x0790, 2),
            (local.base >> 32) as u32,
            local.base as u32,
            method(0x02e4, 3),
            0,
            local.per_tpc,
            0xff,
            method(0x02b4, 1),
            (q >> 8) as u32, // SEND_PCAS_A
            method(0x02c0, 1),
            9, // PREFETCH_SCHEDULE
        ];
        let entry = va | (1 << 41) | ((push.len() as u64) << 42);

        // These are word indices in NVIDIA's clcec0qmd.h, NVCEC0_QMDV05_00.
        let mut d = [0; 96];
        d[4] = (63 << 16) | (2 << 23); // group 63, GRID_CTA
        d[9] = 1 | (1 << 1) | (1 << 3); // one-word release after FE_SYSMEMBAR
        d[14] = 0xa4 | (1 << 8) | (1 << 9) | (5 << 20) | (0x3f << 24); // SASS 10.4 (sm_120), invalidate
        d[15] = release as u32;
        d[16] = (release >> 32) as u32;
        d[17] = seq;
        d[19] = 1 << 16; // CWD_MEMBAR_TYPE_L1_SYSMEMBAR
        d[32] = (code >> 4) as u32;
        d[33] = (code >> 36) as u32 | ((code_len as u32 >> 8) << 21);
        d[34] = 128 | (1 << 16); // four warps per CTA
        d[35] = 1 | (registers << 8) | (1 << 17); // dimension Z, registers, barriers
        d[36] = (0x400 >> 7) | (9 << 11) | (26 << 17) | (9 << 23); // shared + SM config
        d[37] = (0x240 >> 4) << 16; // high local bytes per thread
        d[39] = blocks;
        d[40] = 1;
        d[41] = 1;
        d[42] = (cb_addr >> 6) as u32;
        d[43] = (cb_addr >> 38) as u32 | ((1024 >> 4) << 19);
        d[58] = 1 | (1 << 3); // constant buffer zero, valid + invalidate
        d[59] = (code >> 8) as u32;
        d[60] = (code >> 40) as u32;

        // CUDA sm_120 argument bank, EIATTR_PARAM_CBANK offset 0x380.
        let mut cb = [0; 256];
        cb[189] = (local.shared_window >> 32) as u32;
        cb[191] = (local.local_window >> 32) as u32;
        cb[223] = 0xfffdc0; // initial stack pointer
        Self {
            push,
            qmd: d,
            cb,
            entry,
        }
    }
}
