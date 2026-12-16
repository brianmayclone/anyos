//! An upload is useful only for large immutable projections reused across
//! tokens. Benchmark each new shape against the selected SIMD kernel before
//! opting in. Include vector upload, synchronization and output readback.
use alloc::vec::Vec;
use core::arch::x86_64::{_mm_lfence, _rdtsc};
use libgpu::compute::{Device, Format, Path, Slot};

const MIN_ELEMENTS: usize = 1 << 20;
// Includes expanded Q8 block scales. Qwen2.5 0.5B uses about 483 MiB
// for all MLP weights and the output projection combined.
const MAX_RESIDENT: usize = 512 << 20;
// Only an explicit GPU test opts into this larger reservation. The device
// API has no VRAM query, so ordinary applications retain the lower limit.
const BENCHMARK_RESIDENT: usize = 2 << 30;

#[derive(Clone, Copy, PartialEq)]
struct Shape {
    op: Format,
    cols: usize,
    rows: usize,
}

#[derive(Default)]
pub(super) struct Gpu {
    device: Option<Device>,
    active: Option<Path>,
    slots: Vec<(Shape, usize, Slot)>,
    disabled: Vec<Shape>,
    resident: usize,
    unavailable: bool,
    pub(super) benchmark: bool,
    pub(super) eligible: u64,
    pub(super) completed: u64,
    pub(super) ticks: Option<(u64, u64)>,
}

fn stamp() -> u64 {
    // This module is compiled only for the x86-64 anyOS user target.
    unsafe {
        _mm_lfence();
        let now = _rdtsc();
        _mm_lfence();
        now
    }
}

fn matches(got: &[f32], expected: &[f32]) -> bool {
    got.iter().zip(expected).all(|(&g, &e)| {
        g.is_finite() && e.is_finite() && (g - e).abs() <= 0.00015 + 0.00002 * e.abs()
    })
}

impl Gpu {
    pub(super) fn disable_device(&mut self) {
        self.unavailable = true;
        self.device = None;
        self.active = None;
        self.slots.clear();
        self.resident = 0;
    }

    pub(super) fn name(&self) -> Option<&'static str> {
        Some(match self.active? {
            Path::Native => "GPU native GEMV + CPU",
            Path::Fragment => "GPU fragment GEMV + CPU",
        })
    }

    pub(super) fn dispatch(
        &mut self,
        mapping: &[u8],
        op: Format,
        bytes: &[u8],
        x: &[f32],
        dst: &mut [f32],
        cpu: impl Fn(&[f32], &mut [f32], bool),
    ) -> bool {
        if x.len().saturating_mul(dst.len()) < MIN_ELEMENTS
            || mapping.is_empty()
            || bytes.len() > mapping.len()
        {
            return false;
        }
        // Only cache addresses within the model's immutably borrowed mapping.
        // Backend::new() and temporaries remain safe even if addresses recur.
        let offset = (bytes.as_ptr() as usize).wrapping_sub(mapping.as_ptr() as usize);
        if offset > mapping.len() - bytes.len() {
            return false;
        }
        self.eligible += 1;
        if self.unavailable {
            return false;
        }
        let shape = Shape {
            op,
            cols: x.len(),
            rows: dst.len(),
        };
        if self.disabled.contains(&shape) {
            return false;
        }
        if let Some(&(_, _, slot)) = self
            .slots
            .iter()
            .find(|&&(s, p, _)| shape == s && offset == p)
        {
            if self.device.as_mut().is_some_and(|d| d.gemv(slot, x, dst)) {
                self.completed += 1;
                return true;
            }
            // A failed operation may have invalidated the entire context.
            // Recompute the caller's result in full on the CPU.
            self.disable_device();
            return false;
        }
        let bytes_needed = match op {
            Format::F32 => bytes.len(),
            Format::Q8_0 => bytes.len() / 34 * 36,
        };
        let budget = if self.benchmark { BENCHMARK_RESIDENT } else { MAX_RESIDENT };
        if bytes_needed > budget.saturating_sub(self.resident) {
            return false;
        }
        if self.device.is_none() {
            self.device = Device::open();
        }
        let Some(device) = &mut self.device else {
            self.unavailable = true;
            return false;
        };
        // A failed multi-tile upload can still own partial allocations
        // until this device is dropped. Charge the full reservation.
        self.resident += bytes_needed;
        let Some(slot) = device.upload(op, shape.cols, shape.rows, bytes) else {
            self.disable(shape);
            return false;
        };
        let mut reference = Vec::new();
        if reference.try_reserve_exact(dst.len()).is_err() {
            self.disable(shape);
            return false;
        }
        reference.resize(dst.len(), 0.);
        cpu(x, &mut reference, true);
        // First draw pays shader compilation. Check every row before reusing
        // this upload. Time only the first matrix of a given shape.
        if !device.gemv(slot, x, dst) || !matches(dst, &reference) {
            self.disable(shape);
            return false;
        }
        if !self.slots.iter().any(|&(s, _, _)| s == shape) {
            let mut timings = [[0u64; 3]; 2];
            for i in 0..3 {
                let t = stamp();
                // Benchmark the actual CPU path. Greedy selection may
                // skip low logits, so retain the full FP32 reference.
                cpu(x, dst, false);
                core::hint::black_box(&*dst);
                let u = stamp();
                if !device.gemv(slot, x, dst) {
                    self.disable(shape);
                    return false;
                }
                let v = stamp();
                timings[0][i] = u.saturating_sub(t);
                timings[1][i] = v.saturating_sub(u);
                if !matches(dst, &reference) {
                    self.disable(shape);
                    return false;
                }
            }
            timings.iter_mut().for_each(|times| times.sort_unstable());
            let (cpu, gpu) = (timings[0][1], timings[1][1]);
            self.ticks = Some((cpu, gpu));
            if gpu == 0 || (!self.benchmark && gpu >= cpu.saturating_mul(9) / 10) {
                self.disable(shape);
                return false;
            }
        }
        self.active = device.path(slot);
        self.slots.push((shape, offset, slot));
        self.completed += 1;
        true
    }

    fn disable(&mut self, shape: Shape) {
        self.disabled.push(shape);
        self.slots.retain(|&(s, _, _)| s != shape);
        self.active = self
            .slots
            .last()
            .and_then(|&(_, _, slot)| self.device.as_ref()?.path(slot));
        if self.slots.is_empty() {
            self.device = None;
            self.resident = 0;
            self.active = None;
        }
    }
}
