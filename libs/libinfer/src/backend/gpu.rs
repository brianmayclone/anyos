//! An upload is useful only for large immutable projections reused across
//! tokens. Benchmark each new shape against the selected SIMD kernel before
//! opting in. Include vector upload, synchronization and output readback.
use alloc::vec::Vec;
use core::arch::x86_64::{_mm_lfence, _rdtsc};
#[cfg(not(test))]
use libgpu::compute::{Device, Slot};
use libgpu::compute::{Format, Path};
#[cfg(test)]
use tests::{Device, Slot};

const MIN_ELEMENTS: usize = 1 << 20;
const _: () = {
    assert!(super::MAX_BATCH <= libgpu::compute::MAX_BATCH);
    assert!(super::MAX_BATCH <= u8::BITS as usize);
};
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

// All batch sizes share the same uploaded matrix. Verification and timing
// still depend on the input count because the GPU can use another shader.
struct Resident {
    shape: Shape,
    offset: usize,
    slot: Slot,
    verified: u8,
}

#[derive(Default)]
pub(super) struct Gpu {
    device: Option<Device>,
    active: Option<Path>,
    slots: Vec<Resident>,
    disabled: Vec<(Shape, u8)>,
    reference: Vec<f32>,
    resident: usize,
    unavailable: bool,
    pub(super) benchmark: bool,
    pub(super) eligible: u64,
    pub(super) completed: u64,
    pub(super) batches: u64,
    pub(super) single: u64,
    pub(super) ticks: Option<(u64, u64)>,
}

fn stamp() -> u64 {
    unsafe {
        _mm_lfence();
        let now = _rdtsc();
        _mm_lfence();
        now
    }
}

fn matches(got: &[f32], expected: &[f32]) -> bool {
    got.len() == expected.len()
        && got.iter().zip(expected).all(|(&g, &e)| {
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
        batch: usize,
        cpu: impl Fn(&[f32], &mut [f32], bool),
    ) -> bool {
        let (cols, rows) = super::dimensions(x, dst, batch);
        if cols.saturating_mul(rows) < MIN_ELEMENTS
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
        self.eligible += batch as u64;
        if self.unavailable {
            return false;
        }
        let shape = Shape { op, cols, rows };
        let variant = 1u8 << (batch - 1);
        if self
            .disabled
            .iter()
            .any(|&(s, mask)| s == shape && mask & variant != 0)
        {
            return false;
        }
        let index = if let Some(index) = self
            .slots
            .iter()
            .position(|m| m.shape == shape && m.offset == offset)
        {
            index
        } else {
            let bytes_needed = match op {
                Format::F32 => bytes.len(),
                Format::Q8_0 => bytes.len() / 34 * 36,
            };
            let budget = if self.benchmark {
                BENCHMARK_RESIDENT
            } else {
                MAX_RESIDENT
            };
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
            let Some(slot) = device.upload(op, cols, rows, bytes) else {
                self.disable(shape, u8::MAX);
                return false;
            };
            self.slots.push(Resident {
                shape,
                offset,
                slot,
                verified: 0,
            });
            self.slots.len() - 1
        };
        let slot = self.slots[index].slot;
        let Some(device) = self.device.as_mut() else {
            return false;
        };
        if self.slots[index].verified & variant != 0 {
            if !draw(device, slot, x, dst, batch) {
                // Invalidate a possibly lost context. The caller recomputes
                // all tokens, even if a partial readback already occurred.
                self.disable_device();
                return false;
            }
            self.record(batch);
            return true;
        }

        // Test the first use of every matrix at each batch size, including
        // all rows of every token. Compare with the actual FP32 CPU result.
        let reference = &mut self.reference;
        if reference
            .try_reserve_exact(dst.len().saturating_sub(reference.len()))
            .is_err()
        {
            self.disable(shape, variant);
            return false;
        }
        reference.resize(dst.len(), 0.);
        cpu(x, reference, true);
        if !draw(device, slot, x, dst, batch) || !matches(dst, reference) {
            self.disable(shape, variant);
            return false;
        }
        if !self
            .slots
            .iter()
            .any(|m| m.shape == shape && m.verified & variant != 0)
        {
            let mut timings = [[0u64; 3]; 2];
            for i in 0..3 {
                let t = stamp();
                // Benchmark the actual CPU path. Greedy selection may
                // skip low logits, so retain the full FP32 reference.
                cpu(x, dst, false);
                core::hint::black_box(&*dst);
                let u = stamp();
                if !draw(device, slot, x, dst, batch) {
                    self.disable(shape, variant);
                    return false;
                }
                let v = stamp();
                timings[0][i] = u.saturating_sub(t);
                timings[1][i] = v.saturating_sub(u);
                if !matches(dst, reference) {
                    self.disable(shape, variant);
                    return false;
                }
            }
            timings.iter_mut().for_each(|times| times.sort_unstable());
            let (cpu, gpu) = (timings[0][1], timings[1][1]);
            self.ticks = Some((cpu, gpu));
            if gpu == 0 || (!self.benchmark && gpu >= cpu.saturating_mul(9) / 10) {
                self.disable(shape, variant);
                return false;
            }
        }
        self.active = device.path(slot);
        self.slots[index].verified |= variant;
        self.record(batch);
        true
    }

    fn record(&mut self, batch: usize) {
        self.completed += batch as u64;
        if batch == 1 {
            self.single += 1;
        } else {
            self.batches += 1;
        }
    }

    fn disable(&mut self, shape: Shape, mask: u8) {
        self.disabled.push((shape, mask));
        for matrix in self.slots.iter_mut().filter(|m| m.shape == shape) {
            matrix.verified &= !mask;
        }
        self.active = self
            .slots
            .iter()
            .rev()
            .find(|m| m.verified != 0)
            .and_then(|m| self.device.as_ref()?.path(m.slot));
        if self.active.is_none() {
            self.slots.clear();
            self.device = None;
            self.resident = 0;
        }
    }
}

fn draw(device: &mut Device, slot: Slot, x: &[f32], dst: &mut [f32], batch: usize) -> bool {
    if batch == 1 {
        device.gemv(slot, x, dst)
    } else {
        device.gemv_batch(slot, x, dst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // Identity device isolates scheduling, validation and counters from the
    // real graphics driver. No guest syscalls in a host-side unit test.
    #[derive(Clone, Copy)]
    pub(super) struct Slot;

    #[derive(Default)]
    pub(super) struct Device {
        uploads: usize,
        corrupt_tail: bool,
        fail: bool,
    }

    impl Device {
        pub(super) fn open() -> Option<Self> {
            Some(Self::default())
        }

        pub(super) fn path(&self, _: Slot) -> Option<Path> {
            Some(Path::Fragment)
        }

        pub(super) fn upload(
            &mut self,
            _: Format,
            cols: usize,
            rows: usize,
            _: &[u8],
        ) -> Option<Slot> {
            assert_eq!((cols, rows), (1024, 1024));
            self.uploads += 1;
            Some(Slot)
        }

        pub(super) fn gemv(&mut self, _: Slot, x: &[f32], dst: &mut [f32]) -> bool {
            assert_eq!(x.len(), 1024);
            dst.copy_from_slice(x);
            !self.fail
        }

        pub(super) fn gemv_batch(&mut self, _: Slot, x: &[f32], dst: &mut [f32]) -> bool {
            assert!(x.len() > 1024);
            dst.copy_from_slice(x);
            if self.corrupt_tail {
                *dst.last_mut().unwrap() = f32::NAN;
            }
            !self.fail
        }
    }

    #[test]
    fn one_upload_validated_across_prompt_tail_and_decode() {
        let data = vec![0; 1024 * 1024 / 32 * 34];
        let mut gpu = Gpu {
            benchmark: true,
            ..Gpu::default()
        };
        let dispatch = |gpu: &mut Gpu, batch: usize| {
            let input: Vec<f32> = (0..batch * 1024).map(|i| i as f32).collect();
            let mut out = vec![0.; input.len()];
            gpu.dispatch(
                &data,
                Format::Q8_0,
                &data,
                &input,
                &mut out,
                batch,
                |x, dst, _| dst.copy_from_slice(x),
            )
        };
        for batch in [8, 8, 3, 1, 1] {
            assert!(dispatch(&mut gpu, batch));
        }
        assert_eq!(gpu.device.as_ref().unwrap().uploads, 1);
        assert_eq!((gpu.eligible, gpu.completed), (21, 21));
        assert_eq!((gpu.batches, gpu.single), (3, 2));
        // A bad value in the final token rejects the entire new variant.
        gpu.device.as_mut().unwrap().corrupt_tail = true;
        assert!(!dispatch(&mut gpu, 7));
        gpu.device.as_mut().unwrap().corrupt_tail = false;
        assert!(!dispatch(&mut gpu, 7));
        assert!(dispatch(&mut gpu, 1));
        assert_eq!((gpu.eligible, gpu.completed), (36, 22));
        gpu.device.as_mut().unwrap().fail = true;
        assert!(!dispatch(&mut gpu, 8));
        assert!(gpu.device.is_none());
        assert!(!dispatch(&mut gpu, 1));
        assert_eq!((gpu.eligible, gpu.completed), (45, 22));
    }
}
