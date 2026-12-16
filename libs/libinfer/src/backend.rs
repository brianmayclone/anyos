//! Dense decoder projections. A Q8_0 row consists of complete GGML blocks,
//! each with a little-endian binary16 scale and 32 signed coefficients.
//! Keep activations in FP32, including for quantized weights.
#[cfg(all(feature = "gpu", any(test, target_os = "none"), target_arch = "x86_64"))]
mod gpu;
#[cfg(target_arch = "x86_64")]
mod greedy;
#[cfg(target_arch = "x86_64")]
mod x86;
#[cfg(target_arch = "x86_64")]
pub(crate) use greedy::Greedy;

type F32Kernel = unsafe fn(&[f32], &[f32], &mut [f32]);
type Q8Kernel = unsafe fn(&[u8], &[f32], &mut [f32]);

pub(crate) const MAX_BATCH: usize = 8;

#[derive(Clone, Copy)]
struct Cpu {
    name: &'static str,
    f32: F32Kernel,
    q8: Q8Kernel,
    avx2_fma_f16c: bool,
    swiglu: unsafe fn(&mut [f32], &[f32]),
}

impl Cpu {
    const SCALAR: Self = Self {
        name: "CPU scalar",
        f32: scalar_f32,
        q8: scalar_q8,
        avx2_fma_f16c: false,
        swiglu: swiglu_scalar,
    };

    fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        return x86::detect();
        #[cfg(not(target_arch = "x86_64"))]
        Self::SCALAR
    }
}

pub struct Backend<'a> {
    cpu: Cpu,
    _weights: &'a [u8],
    #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
    gpu: gpu::Gpu,
}

impl Default for Backend<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Backend<'a> {
    pub fn new() -> Self {
        Self::with_weights(&[])
    }

    /// Retain the immutable mapping for the lifetime of resident projections.
    pub fn with_weights(weights: &'a [u8]) -> Self {
        Self {
            cpu: Cpu::detect(),
            _weights: weights,
            #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
            gpu: gpu::Gpu::default(),
        }
    }

    pub fn name(&self) -> &'static str {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        if let Some(name) = self.gpu.name() {
            return name;
        }
        self.cpu.name
    }

    /// Median CPU and GPU timestamp-counter ticks for the last measured
    /// projection shape, including the vector upload and GPU readback.
    pub fn projection_ticks(&self) -> Option<(u64, u64)> {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        return self.gpu.ticks;
        #[cfg(not(all(feature = "gpu", target_os = "none", target_arch = "x86_64")))]
        None
    }

    pub(crate) fn benchmark_gpu(&mut self) {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        {
            self.gpu.benchmark = true;
        }
    }

    pub(crate) fn disable_gpu(&mut self) {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        self.gpu.disable_device();
    }

    pub(crate) fn projection_counts(&self) -> (u64, u64) {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        return (self.gpu.completed, self.gpu.eligible);
        #[cfg(not(all(feature = "gpu", target_os = "none", target_arch = "x86_64")))]
        (0, 0)
    }

    pub(crate) fn gpu_calls(&self) -> (u64, u64) {
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        return (self.gpu.batches, self.gpu.single);
        #[cfg(not(all(feature = "gpu", target_os = "none", target_arch = "x86_64")))]
        (0, 0)
    }

    /// Compute `dst = weights * x`, with exactly one full row per output.
    pub fn gemv(&mut self, weights: &[f32], x: &[f32], dst: &mut [f32]) {
        self.gemv_batch(weights, x, dst, 1)
    }

    pub(crate) fn gemv_batch(&mut self, weights: &[f32], x: &[f32], dst: &mut [f32], batch: usize) {
        let (cols, rows) = dimensions(x, dst, batch);
        assert_eq!(rows.checked_mul(cols), Some(weights.len()));
        if cols == 0 || rows == 0 {
            return dst.fill(0.);
        }
        let cpu = |src: &[f32], out: &mut [f32], _: bool| {
            for (input, output) in src.chunks_exact(cols).zip(out.chunks_exact_mut(rows)) {
                // SAFETY: dispatch checks CPU and OS state. Every input and
                // output slice has the exact shape of the matrix above.
                unsafe { (self.cpu.f32)(weights, input, output) }
            }
        };
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        {
            // SAFETY: f32 has no padding. Borrow the exact initialized
            // byte range for the duration of this dispatch only.
            let bytes = unsafe {
                core::slice::from_raw_parts(
                    weights.as_ptr().cast::<u8>(),
                    core::mem::size_of_val(weights),
                )
            };
            if self.gpu.dispatch(
                self._weights,
                libgpu::compute::Format::F32,
                bytes,
                x,
                dst,
                batch,
                cpu,
            ) {
                return;
            }
        }
        cpu(x, dst, false);
    }

    /// Q8_0 projections require a whole number of 32-value blocks per row.
    pub fn gemv_q8(&mut self, weights: &[u8], x: &[f32], dst: &mut [f32]) {
        self.gemv_q8_batch(weights, x, dst, 1)
    }

    pub(crate) fn gemv_q8_batch(
        &mut self,
        weights: &[u8],
        x: &[f32],
        dst: &mut [f32],
        batch: usize,
    ) {
        let (cols, rows) = dimensions(x, dst, batch);
        assert_eq!(cols % 32, 0);
        let blocks = rows.checked_mul(cols / 32);
        assert_eq!(blocks.and_then(|n| n.checked_mul(34)), Some(weights.len()));
        if cols == 0 || rows == 0 {
            return dst.fill(0.);
        }
        let cpu = |src: &[f32], out: &mut [f32], _: bool| {
            #[cfg(target_arch = "x86_64")]
            if batch > 1 && self.cpu.avx2_fma_f16c {
                // SAFETY: this CPU backend requires AVX2, FMA and F16C.
                // Every vector has exactly cols inputs and rows outputs.
                return unsafe { x86::q8_pairs(weights, src, out, cols, rows) };
            }
            for (input, output) in src.chunks_exact(cols).zip(out.chunks_exact_mut(rows)) {
                // SAFETY: the checks above cover every complete 34-byte block.
                unsafe { (self.cpu.q8)(weights, input, output) }
            }
        };
        #[cfg(all(feature = "gpu", target_os = "none", target_arch = "x86_64"))]
        if self.gpu.dispatch(
            self._weights,
            libgpu::compute::Format::Q8_0,
            weights,
            x,
            dst,
            batch,
            cpu,
        ) {
            return;
        }
        cpu(x, dst, false);
    }
}

fn dimensions(x: &[f32], dst: &[f32], batch: usize) -> (usize, usize) {
    assert!((1..=MAX_BATCH).contains(&batch));
    assert_eq!(x.len() % batch, 0);
    assert_eq!(dst.len() % batch, 0);
    (x.len() / batch, dst.len() / batch)
}

#[inline(always)]
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = (bits as u32 & 0x8000) << 16;
    let mag = bits as u32 & 0x7fff;
    let value = match mag {
        0..=0x3ff => ((mag as f32) * (1.0 / 16_777_216.0)).to_bits(),
        0x7c00.. => 0x7f80_0000 | ((mag & 0x3ff) << 13),
        _ => (mag << 13) + 0x3800_0000,
    };
    f32::from_bits(sign | value)
}

fn scalar_f32(weights: &[f32], x: &[f32], dst: &mut [f32]) {
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len())) {
        *out = row.iter().zip(x).map(|(&w, &v)| w * v).sum();
    }
}

fn scalar_q8(weights: &[u8], x: &[f32], dst: &mut [f32]) {
    for (out, row) in dst.iter_mut().zip(weights.chunks_exact(x.len() / 32 * 34)) {
        let mut sum = 0.;
        for (block, values) in row.chunks_exact(34).zip(x.chunks_exact(32)) {
            let scale = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
            let dot: f32 = block[2..]
                .iter()
                .zip(values)
                .map(|(&w, &v)| w as i8 as f32 * v)
                .sum();
            sum += dot * scale;
        }
        *out = sum;
    }
}

#[cfg(test)]
mod tests;

fn swiglu_scalar(gate: &mut [f32], up: &[f32]) {
    for (g, &u) in gate.iter_mut().zip(up) {
        *g = *g / (1. + libm::expf(-*g)) * u;
    }
}

impl Backend<'_> {
    pub(crate) fn swiglu(&self, gate: &mut [f32], up: &[f32]) {
        assert_eq!(gate.len(), up.len());
        // SAFETY: CPU features were checked at dispatch. The slices are
        // equally long and each kernel handles any incomplete vector tail.
        unsafe {
            (self.cpu.swiglu)(gate, up);
        }
    }
}
