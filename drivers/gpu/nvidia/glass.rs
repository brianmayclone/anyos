//! Dedicated SM120 compute pass for the compositor. The fixed program consumes
//! two ARGB textures, an independent render target and three uniform vectors.
//! This channel never borrows the GEMV channel or a display framebuffer.
use super::super::native::GlassEngine;
use super::*;

const PROGRAM_GLASS: &[u8; 14464] = include_bytes!("glass.sm120");
const PIXELS: usize = libgpu_abi::glass::MAX_PIXELS;
// Four code pages plus one prefetch guard after the descriptor page.
const SCENE: usize = CODE + 5 * 4096;
const FROST: usize = SCENE + PIXELS * 4;
const TARGET: usize = FROST + PIXELS * 4;
pub(crate) const GLASS_WORKSPACE_SIZE: usize = (TARGET + PIXELS * 4).next_multiple_of(4096);
const _: () = assert!(CODE + PROGRAM_GLASS.len() + 4096 <= SCENE);

pub(crate) struct Glass(Queue);

impl Glass {
    /// Validate the live channel before advertising it. PCI detection alone
    /// cannot create a lease.
    pub(crate) fn open(adapter: Adapter, lease: Box<dyn ChannelLease>) -> Option<Self> {
        let b = lease.binding();
        if b.adapter != adapter || !b.valid_size(GLASS_WORKSPACE_SIZE) || lease.faulted() {
            return None;
        }
        // SAFETY: the isolated, idle lease covers every byte including
        // instruction prefetch padding. The provider pins it until teardown.
        unsafe {
            write_bytes(b.work.cpu as *mut u8, 0, GLASS_WORKSPACE_SIZE);
            copy_nonoverlapping(
                PROGRAM_GLASS.as_ptr(),
                (b.work.cpu + CODE) as *mut u8,
                PROGRAM_GLASS.len(),
            );
        }
        let mut device = Self(Queue {
            b,
            lease,
            busy: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            seq: AtomicU32::new(0),
        });
        // Match glass.rs without touching the kernel's FPU state. The centre
        // detects a no-op, top and bottom detect inverted or missing input.
        let mut pixels = alloc::vec::Vec::new();
        pixels.try_reserve_exact(2048).ok()?;
        pixels.resize(2048, 0xff202020);
        let (scene, frost) = pixels.split_at_mut(1024);
        scene[512..].fill(0xffdddddd);
        let params = [
            0x42000000, 0x42000000, 0x41400000, 0, 0x41800000, 0x41800000, 0x3f800000, 0,
            0x3f19999a, 0, 0, 0,
        ];
        if !device.render(32, 32, scene, frost, &params) {
            return None;
        }
        let center = frost[528] & 255;
        let upper = frost[16] & 255;
        let lower = frost[1008] & 255;
        ((120..=180).contains(&center) && lower > upper + 45).then_some(device)
    }
}

impl GlassEngine for Glass {
    fn adapter(&self) -> Adapter {
        self.0.b.adapter
    }

    fn render(
        &mut self,
        width: u32,
        height: u32,
        scene: &[u32],
        frost: &mut [u32],
        params: &[u32; 12],
    ) -> bool {
        let q = &self.0;
        let count = scene.len();
        let mut header = [0; libgpu_abi::glass::WORDS];
        header[0] = libgpu_abi::glass::VERSION;
        header[1] = q.b.adapter.pci_id;
        header[2] = q.b.adapter.location;
        header[4..].copy_from_slice(params);
        if q.lost.load(Ordering::Acquire)
            || frost.len() != count
            || !libgpu_abi::glass::Job::parse(&header, count)
                .is_some_and(|job| (job.width, job.height) == (width, height))
        {
            return false;
        }
        if q.lease.faulted() {
            return q.fail();
        }
        let base = q.b.work.cpu;
        let output = (base + TARGET) as *mut u32;
        // SAFETY: checked counts, fixed disjoint planes and exclusive access
        // via &mut self. Clear alpha so a missing store cannot pass readback.
        unsafe {
            copy_nonoverlapping(scene.as_ptr(), (base + SCENE) as *mut u32, count);
            copy_nonoverlapping(frost.as_ptr(), (base + FROST) as *mut u32, count);
            write_bytes(output, 0, count);
        }
        if !q.submit(|seq| {
            let va = q.b.work.va;
            let mut cmd = Launch::grid(
                va,
                q.b.local,
                seq,
                (count as u32).div_ceil(128),
                PROGRAM_GLASS.len(),
                40,
            );
            for (i, offset) in [SCENE, FROST, TARGET].into_iter().enumerate() {
                let ptr = va + offset as u64;
                cmd.cb[224 + i * 2] = ptr as u32;
                cmd.cb[225 + i * 2] = (ptr >> 32) as u32;
            }
            cmd.cb[230] = width;
            cmd.cb[231] = height;
            cmd.cb[232..244].copy_from_slice(params);
            cmd
        }) {
            return false;
        }
        // SAFETY: FE_SYSMEMBAR and the exact release sequence completed.
        // Never publish partial pixels to the compositor after a fault.
        let result = unsafe { core::slice::from_raw_parts(output, count) };
        if result.iter().any(|p| p >> 24 != 255) {
            return q.fail();
        }
        frost.copy_from_slice(result);
        true
    }
}
